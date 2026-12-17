//! Updates from GitHub releases: at most once a day the latest release is asked for; a newer `rustview.exe` is
//! downloaded, checked against the release's SHA256SUMS.txt and put in place of the running one, which Windows lets
//! us rename but not overwrite. The new exe runs from the next start (a hidden, idle window restarts into it at once).
//! shortcut: libmpv-2.dll (123 MB) is never updated here; a new mpv comes with a new setup.
//! Tests and the bench never reach the network or the install folder: `get`, `start` and `check_now` refuse there.
use super::*;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::{HSTRING, PCWSTR, w};

const API: &str = "https://api.github.com/repos/VolaMito/rustview/releases/latest";
/// Where the API's asset URLs must point: this repository's release downloads, nothing else.
const DOWNLOADS: &str = "https://github.com/VolaMito/rustview/releases/download/";
const RELEASES: &str = "https://github.com/VolaMito/rustview/releases/latest";
const EXE: &str = "rustview.exe";
const SUMS: &str = "SHA256SUMS.txt";
const MAX_EXE: usize = 64 << 20;
const DAY: u64 = 86_400;

/// The "Güncellemeleri otomatik kur" setting, read by the updater thread.
static AUTO: AtomicBool = AtomicBool::new(true);
static BUSY: AtomicBool = AtomicBool::new(false);
/// A new exe is in place; this process still runs the old one.
static READY: AtomicBool = AtomicBool::new(false);
/// The window closed to restart into the new exe (`restart`).
static RESTART: AtomicBool = AtomicBool::new(false);
/// A user-asked restart ("Yeniden başlat"): the new exe comes back with a window, not hidden in the tray.
static RESTART_SHOWN: AtomicBool = AtomicBool::new(false);
/// Set by the settings button, read once by `App::logic` to close and relaunch into the waiting update.
static WANT_RESTART: AtomicBool = AtomicBool::new(false);
/// The exe as it was named at start: renaming it to `.old` must not change what is replaced or restarted.
static EXE_PATH: OnceLock<PathBuf> = OnceLock::new();
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// What the settings page shows, kept in `%APPDATA%\RustView\guncelleme.txt`.
#[derive(Clone, Default)]
pub struct State {
    /// Unix time of the last check.
    pub last: Option<u64>,
    /// A newer version that could not be installed here (the folder is not writable): the page links to it.
    pub available: bool,
    /// How the last check ended ("current", "installed", "available" or "failed"), the version it found and when,
    /// as local time: kept apart, so the page words them in the language of the moment.
    pub outcome: String,
    pub version: String,
    pub when: String,
}

impl State {
    /// The last check's result for the settings page; None before the first one.
    pub fn text(&self) -> Option<String> {
        Some(match self.outcome.as_str() {
            // Once restarted into the installed version, it is no longer waiting for the next start.
            "installed" if version(&format!("v{}", self.version)).is_some_and(|v| v > current()) => t!("Son denetim {}: {} kuruldu, bir sonraki açılışta kullanılacak.", self.when, self.version),
            "current" | "installed" => t!("Son denetim {}: güncel.", self.when),
            "available" => t!("Son denetim {}: {} çıktı; bu klasöre yazılamadığı için kendiliğinden kurulamıyor.", self.when, self.version),
            "failed" => t!("Son denetim {}: denetlenemedi, yarın yeniden denenecek.", self.when),
            // Also a file from before this format, whose third line was the Turkish sentence.
            _ => return None,
        })
    }
}

fn off() -> bool {
    cfg!(test) || bench::on()
}

pub fn set_auto(on: bool) {
    AUTO.store(on, Relaxed);
}

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

pub fn ready() -> bool {
    READY.load(Relaxed)
}

pub fn state() -> State {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(load).clone()
}

fn state_file() -> Option<PathBuf> {
    Some(settings::data_dir()?.join("guncelleme.txt"))
}

fn load() -> State {
    let text = state_file().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let mut lines = text.lines();
    let last = lines.next().and_then(|l| l.trim().parse().ok());
    let available = lines.next() == Some("1");
    let mut next = || lines.next().unwrap_or_default().to_owned();
    State { last, available, outcome: next(), version: next(), when: next() }
}

fn save(s: &State) {
    if let Some(file) = state_file() {
        let _ = file.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(file, format!("{}\n{}\n{}\n{}\n{}\n", s.last.unwrap_or(0), s.available as u8, s.outcome, s.version, s.when));
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The daily check is due: never checked, a day since the last one, or the clock went back past it.
fn due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|l| now < l || now - l >= DAY)
}

/// `vX.Y.Z` as numbers; anything else (no `v`, pre-release suffixes, overflow) is None and never installed.
fn version(tag: &str) -> Option<[u64; 3]> {
    let parts: Vec<u64> = tag.strip_prefix('v')?.split('.').map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok()).flatten()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn current() -> [u64; 3] {
    version(concat!("v", env!("CARGO_PKG_VERSION"))).unwrap_or_default()
}

/// A built exe under cargo's `target\<profile>\`: the developer's own build is never replaced or registered over.
pub fn dev(exe: &Path) -> bool {
    exe.parent().and_then(Path::parent).and_then(Path::file_name).is_some_and(|n| n == "target")
}

// ---------------------------------------------------------------- what the network says

/// What the updater needs from GitHub's release JSON.
#[derive(Debug, PartialEq)]
struct Release {
    tag: String,
    exe: String,
    sums: String,
}

/// A JSON value as far as the updater looks: numbers, true, false and null are all `Other`.
enum J {
    S(String),
    A(Vec<J>),
    O(Vec<(String, J)>),
    Other,
}

/// A small strict JSON reader: nesting is capped (no stack overflow on hostile input), any error is None.
struct Reader<'a> {
    s: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        let hit = self.s.get(self.i) == Some(&c);
        self.i += hit as usize;
        hit
    }

    fn value(&mut self, depth: u32) -> Option<J> {
        if depth > 32 {
            return None;
        }
        self.ws();
        match *self.s.get(self.i)? {
            b'"' => self.string().map(J::S),
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                if !self.eat(b']') {
                    loop {
                        items.push(self.value(depth + 1)?);
                        if self.eat(b']') {
                            break;
                        }
                        self.eat(b',').then_some(())?;
                    }
                }
                Some(J::A(items))
            }
            b'{' => {
                self.i += 1;
                let mut fields = Vec::new();
                if !self.eat(b'}') {
                    loop {
                        self.ws();
                        (self.s.get(self.i) == Some(&b'"')).then_some(())?;
                        let key = self.string()?;
                        self.eat(b':').then_some(())?;
                        fields.push((key, self.value(depth + 1)?));
                        if self.eat(b'}') {
                            break;
                        }
                        self.eat(b',').then_some(())?;
                    }
                }
                Some(J::O(fields))
            }
            _ => {
                let start = self.i;
                while self.s.get(self.i).is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c)) {
                    self.i += 1;
                }
                (self.i > start).then_some(J::Other)
            }
        }
    }

    /// At the opening quote; escapes decoded, a raw control character refused.
    fn string(&mut self) -> Option<String> {
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            let ch = match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let hex = self.s.get(self.i..self.i + 4).filter(|h| h.iter().all(u8::is_ascii_hexdigit))?;
                            self.i += 4;
                            // Surrogate halves become U+FFFD: nothing the updater uses has them.
                            char::from_u32(u32::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?).unwrap_or('\u{FFFD}')
                        }
                        _ => return None,
                    }
                }
                c if c < 0x20 => return None,
                c => {
                    out.push(c);
                    continue;
                }
            };
            out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
        }
    }
}

/// `tag_name` and the `browser_download_url`s of the assets named exactly `rustview.exe` and `SHA256SUMS.txt`.
fn release(json: &str) -> Option<Release> {
    fn field<'a>(o: &'a [(String, J)], key: &str) -> Option<&'a J> {
        o.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    let J::O(top) = (Reader { s: json.as_bytes(), i: 0 }).value(0)? else { return None };
    let (Some(J::S(tag)), Some(J::A(assets))) = (field(&top, "tag_name"), field(&top, "assets")) else { return None };
    let url = |name: &str| {
        assets.iter().find_map(|a| match a {
            J::O(a) if matches!(field(a, "name"), Some(J::S(n)) if n == name) => match field(a, "browser_download_url") {
                Some(J::S(u)) => Some(u.clone()),
                _ => None,
            },
            _ => None,
        })
    };
    Some(Release { tag: tag.clone(), exe: url(EXE)?, sums: url(SUMS)? })
}

/// The SHA-256 a sums file (`<64 hex>  <name>` lines, as `sha256sum` and yayinla.ps1 write) gives for `name`;
/// None when missing, malformed or listed twice with different sums.
fn sum_for(text: &str, name: &str) -> Option<[u8; 32]> {
    let mut found = None;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(hex), Some(file), None) = (parts.next(), parts.next(), parts.next()) else { continue };
        if file.strip_prefix('*').unwrap_or(file) != name {
            continue;
        }
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut sum = [0u8; 32];
        for (i, b) in sum.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
        }
        if found.is_some_and(|f| f != sum) {
            return None;
        }
        found = Some(sum);
    }
    found
}

/// The host of an `https://` URL made only of plain characters: any other scheme, a user name, a port, a backslash
/// or uppercase (ways to disguise a host) gives None.
fn https_host(url: &str) -> Option<&str> {
    if !url.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let host = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let plain = host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
    (plain && !host.is_empty()).then_some(host)
}

/// Where a download may end up after GitHub's redirects: GitHub itself or its asset storage, over https.
fn landed_ok(url: &str) -> bool {
    https_host(url).is_some_and(|h| h == "github.com" || h == "api.github.com" || h.ends_with(".githubusercontent.com"))
}

fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.is_ok().then_some(out)
}

// ---------------------------------------------------------------- the network

/// The only way to the network: refused in tests and the bench.
fn get(url: &str, cap: usize) -> Result<(u32, Vec<u8>), String> {
    if off() {
        return Err("no network in tests or the bench".into());
    }
    fetch(url, cap)
}

/// One HTTPS GET through WinHTTP (Windows' certificate checks, the system proxy, no cookies or personal headers):
/// the status and at most `cap` bytes. Redirects are followed by WinHTTP (never https to http), and where they led
/// must be GitHub's.
fn fetch(url: &str, cap: usize) -> Result<(u32, Vec<u8>), String> {
    use windows::Win32::Networking::WinHttp::*;
    /// Closes a WinHTTP handle when dropped.
    struct H(*mut core::ffi::c_void);
    impl Drop for H {
        fn drop(&mut self) {
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    let made = |h: *mut core::ffi::c_void, what: &str| if h.is_null() { Err(format!("{what}: {}", windows::core::Error::from_thread())) } else { Ok(H(h)) };
    let failed = |what: &'static str| move |e: windows::core::Error| format!("{what}: {e}");
    let host = https_host(url).ok_or("not a plain https URL")?;
    let path = &url["https://".len() + host.len()..];
    let agent = HSTRING::from(concat!("rustview/", env!("CARGO_PKG_VERSION")));
    unsafe {
        let session = made(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0), "open")?;
        // A stalled connection or download must not leave the check stuck on "Denetleniyor…" forever (30 s each stage).
        let _ = WinHttpSetTimeouts(session.0, 30_000, 30_000, 30_000, 30_000);
        let connection = made(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0), "connect")?;
        let path = HSTRING::from(if path.is_empty() { "/" } else { path });
        let request = made(WinHttpOpenRequest(connection.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE), "request")?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(failed("send"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(failed("receive"))?;
        let mut buf = [0u16; 2048];
        let mut len = size_of_val(&buf) as u32;
        WinHttpQueryOption(request.0, WINHTTP_OPTION_URL, Some(buf.as_mut_ptr().cast()), &mut len).map_err(failed("url"))?;
        let landed = String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]);
        if !landed_ok(&landed) {
            return Err(format!("redirected off GitHub: {landed}"));
        }
        let (mut status, mut size) = (0u32, 4u32);
        let flags = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request.0, flags, PCWSTR::null(), Some((&raw mut status).cast()), &mut size, std::ptr::null_mut()).map_err(failed("status"))?;
        let (mut body, mut chunk) = (Vec::new(), vec![0u8; 64 << 10]);
        loop {
            let mut n = 0;
            WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut n).map_err(failed("read"))?;
            if n == 0 {
                return Ok((status, body));
            }
            if body.len() + n as usize > cap {
                return Err(format!("{url}: larger than {cap} bytes"));
            }
            body.extend_from_slice(&chunk[..n as usize]);
        }
    }
}

// ---------------------------------------------------------------- one check

#[derive(Debug, PartialEq)]
enum Outcome {
    Current,
    /// The new exe is in place.
    Installed(String),
    /// Newer, but this folder is not ours to write (or it is a developer build).
    Available(String),
}

type Get<'a> = &'a dyn Fn(&str, usize) -> Result<(u32, Vec<u8>), String>;

/// Asks for the latest release and, if it is newer than `have`, replaces `exe` with its verified `rustview.exe`.
/// Nothing is left behind on failure: the temporary file goes, `exe` stays as it was. Should a failed swap ever leave
/// no `exe`, the verified `.new` is never deleted: it is the only rustview.exe there is, and the next run puts it back.
fn run(get: Get, exe: &Path, have: [u64; 3]) -> Result<Outcome, String> {
    let new = exe.with_extension("new");
    let gone = || !exe.exists();
    // Only a swap that failed half way leaves a `.new` and no exe, and that `.new` was verified: it goes back in
    // place first, before the network (offline it would never come back), then the update goes on as usual.
    if gone() && new.exists() {
        std::fs::rename(&new, exe).map_err(|e| format!("put .new in place: {e}"))?;
    }
    let (status, body) = get(API, 1 << 20)?;
    // No release published yet.
    if status == 404 {
        return Ok(Outcome::Current);
    }
    if status != 200 {
        return Err(format!("API: HTTP {status}"));
    }
    let r = release(&String::from_utf8_lossy(&body)).ok_or("API: unreadable release")?;
    if version(&r.tag).is_none_or(|v| v <= have) {
        return Ok(Outcome::Current);
    }
    // The tag is plain digits by now, so these URLs are fully pinned to this repository.
    if r.exe != format!("{DOWNLOADS}{}/{EXE}", r.tag) || r.sums != format!("{DOWNLOADS}{}/{SUMS}", r.tag) {
        return Err(format!("{}: unexpected asset URLs", r.tag));
    }
    if !gone() {
        let _ = std::fs::remove_file(&new);
    }
    // Downloaded as `.part` and renamed to `.new` only once verified and on disk, so a `.new` is always verified.
    let part = exe.with_extension("part");
    let _ = std::fs::remove_file(&part);
    // Exclusive, next to the exe: nobody else writes or reads it until it is verified and renamed.
    let file = if dev(exe) { None } else { std::fs::OpenOptions::new().write(true).create_new(true).share_mode(0).open(&part).ok() };
    let Some(file) = file else { return Ok(Outcome::Available(r.tag)) };
    let downloaded = download(get, &r, file).and_then(|()| std::fs::rename(&part, &new).map_err(|e| format!("rename .part: {e}")));
    let _ = std::fs::remove_file(&part);
    let result = downloaded.and_then(|()| swap(exe, &new));
    if result.is_err() && !gone() {
        let _ = std::fs::remove_file(&new);
    }
    result.map(|()| Outcome::Installed(r.tag))
}

/// The sums first, then the exe, whose SHA-256 must match before a byte of it is written.
fn download(get: Get, r: &Release, mut file: std::fs::File) -> Result<(), String> {
    let (status, sums) = get(&r.sums, 64 << 10)?;
    if status != 200 {
        return Err(format!("{SUMS}: HTTP {status}"));
    }
    let want = sum_for(&String::from_utf8_lossy(&sums), EXE).ok_or("no usable rustview.exe line in SHA256SUMS.txt")?;
    let (status, bytes) = get(&r.exe, MAX_EXE)?;
    if status != 200 {
        return Err(format!("{EXE}: HTTP {status}"));
    }
    if sha256(&bytes) != Some(want) || !bytes.starts_with(b"MZ") {
        return Err(format!("{EXE} of {}: checksum mismatch", r.tag));
    }
    file.write_all(&bytes).and_then(|()| file.sync_all()).map_err(|e| format!("write: {e}"))
}

/// The running exe becomes `.old` (deleted at the next start) and the verified file takes its name.
fn swap(exe: &Path, new: &Path) -> Result<(), String> {
    let old = exe.with_extension("old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("rename to .old: {e}"))?;
    std::fs::rename(new, exe).or_else(|e| {
        // The folder must not stay without a rustview.exe: a copy of the running one if it cannot get its name back.
        let _ = std::fs::rename(&old, exe).or_else(|_| std::fs::copy(&old, exe).map(drop));
        Err(format!("rename .new: {e}"))
    })
}

/// One check, written to the state file; failures go to the log and are tried again the next day.
fn check(ctx: &egui::Context) {
    // One at a time, and none once a new exe waits for the next start.
    if READY.load(Relaxed) || BUSY.swap(true, Relaxed) {
        return;
    }
    ctx.request_repaint();
    let exe = EXE_PATH.get_or_init(|| std::env::current_exe().unwrap_or_default());
    let outcome = run(&get, exe, current());
    let (result, tag) = match &outcome {
        Ok(Outcome::Current) => ("current", ""),
        Ok(Outcome::Installed(tag)) => ("installed", &tag[1..]),
        Ok(Outcome::Available(tag)) => ("available", &tag[1..]),
        Err(e) => {
            log(&format!("update: {e}"));
            ("failed", "")
        }
    };
    let time = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let when = format!("{}.{:02}.{} {:02}:{:02}", time.wDay, time.wMonth, time.wYear, time.wHour, time.wMinute);
    let s = State { last: Some(now()), available: result == "available", outcome: result.to_owned(), version: tag.to_owned(), when };
    save(&s);
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
    READY.store(matches!(outcome, Ok(Outcome::Installed(_))), Relaxed);
    BUSY.store(false, Relaxed);
    ctx.request_repaint();
}

/// Sleeps until `secs` (Unix time) on a timer set to that wall-clock time: unlike `thread::sleep`, time the PC spends
/// asleep counts, so a laptop that sleeps every night still checks daily.
fn wait_until(secs: u64) {
    use windows::Win32::System::Threading::*;
    // Positive: an absolute FILETIME, 100 ns steps since 1601.
    let due = ((secs + 11_644_473_600) * 10_000_000) as i64;
    unsafe {
        match CreateWaitableTimerW(None, true, PCWSTR::null()) {
            Ok(timer) => {
                if SetWaitableTimer(timer, &due, 0, None, None, false).is_ok() {
                    WaitForSingleObject(timer, INFINITE);
                } else {
                    std::thread::sleep(Duration::from_secs(DAY));
                }
                let _ = windows::Win32::Foundation::CloseHandle(timer);
            }
            Err(_) => std::thread::sleep(Duration::from_secs(DAY)),
        }
    }
}

/// The updater of the process that owns the pipe: 30 s after start, then at most once a day. False where it never runs.
pub fn start(ctx: &egui::Context) -> bool {
    if off() {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let exe = EXE_PATH.get_or_init(|| exe).clone();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        // After the start's own work, and after the version that restarted into this one has exited.
        std::thread::sleep(Duration::from_secs(30));
        // Left by the update this version came from, or by a try that died half way.
        for ext in ["old", "new", "part"] {
            let _ = std::fs::remove_file(exe.with_extension(ext));
        }
        loop {
            if AUTO.load(Relaxed) && due(state().last, now()) {
                check(&ctx);
            }
            let (last, now) = (state().last, now());
            wait_until(if due(last, now) { now } else { last.unwrap_or(now) } + DAY);
        }
    });
    true
}

/// "Şimdi denetle": one check on its own thread, even with automatic updates off.
pub fn check_now(ctx: &egui::Context) -> bool {
    if off() {
        return false;
    }
    let ctx = ctx.clone();
    std::thread::spawn(move || check(&ctx));
    true
}

/// The window closes for this (`App::logic`); `restart` then starts the new exe. `shown`: come back with a window.
pub fn restart_later(shown: bool) {
    RESTART.store(true, Relaxed);
    RESTART_SHOWN.fetch_or(shown, Relaxed);
}

/// The close for `restart_later` was cancelled (unsaved edits): a later exit must not relaunch.
pub fn disarm() {
    RESTART.store(false, Relaxed);
    RESTART_SHOWN.store(false, Relaxed);
}

/// The user clicked "Yeniden başlat" on the settings page.
pub fn request_restart() {
    WANT_RESTART.store(true, Relaxed);
}

/// True once after the button was clicked; consumed so a cancelled close (unsaved edits) does not loop.
pub fn wants_restart() -> bool {
    WANT_RESTART.swap(false, Relaxed)
}

/// After the window closed for `restart_later`: the new exe starts and waits for this process's pipe. A user-asked
/// restart comes back visible; an automatic one (the window was closed to the tray) stays hidden in the background.
pub fn restart() {
    if RESTART.load(Relaxed)
        && let Some(exe) = EXE_PATH.get()
    {
        let mut cmd = std::process::Command::new(exe);
        if !RESTART_SHOWN.load(Relaxed) {
            cmd.arg("--background");
        }
        let _ = cmd.arg("--updated").spawn();
    }
}

/// The releases page in the browser, for an update this folder cannot take.
pub fn open_releases() {
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    if !off() {
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(RELEASES), None, None, SW_SHOWNORMAL) };
    }
}

#[cfg(test)]
pub fn pretend(s: State) {
    // So a snapshot of the installed state shows the "Yeniden başlat" button, which `ready()` gates.
    READY.store(s.outcome == "installed", Relaxed);
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Trimmed from a real `releases/latest` answer: nested objects, URLs everywhere, a body that mentions the keys.
    const SAMPLE: &str = r#"{
  "url": "https://api.github.com/repos/VolaMito/rustview/releases/1234",
  "html_url": "https://github.com/VolaMito/rustview/releases/tag/v0.2.0",
  "id": 1234, "author": { "login": "VolaMito", "id": 1, "site_admin": false, "url": "https://api.github.com/users/VolaMito" },
  "tag_name": "v0.2.0", "target_commitish": "main", "name": "rustview 0.2.0", "draft": false, "prerelease": false,
  "created_at": "2026-12-15T09:00:00Z",
  "assets": [
    { "url": "https://api.github.com/repos/VolaMito/rustview/releases/assets/1", "id": 1, "name": "rustview-0.2.0.zip",
      "label": null, "uploader": { "login": "VolaMito" }, "content_type": "application/zip", "size": 33554432,
      "browser_download_url": "https://github.com/VolaMito/rustview/releases/download/v0.2.0/rustview-0.2.0.zip" },
    { "url": "https://api.github.com/repos/VolaMito/rustview/releases/assets/2", "id": 2, "name": "rustview.exe",
      "label": "", "size": 9437184, "digest": "sha256:00",
      "browser_download_url": "https://github.com/VolaMito/rustview/releases/download/v0.2.0/rustview.exe" },
    { "url": "https://api.github.com/repos/VolaMito/rustview/releases/assets/3", "id": 3, "name": "SHA256SUMS.txt",
      "browser_download_url": "https://github.com/VolaMito/rustview/releases/download/v0.2.0/SHA256SUMS.txt" }
  ],
  "tarball_url": "https://api.github.com/repos/VolaMito/rustview/tarball/v0.2.0",
  "body": "Düzeltmeler \"name\": \"rustview.exe\", \"browser_download_url\": \"https://evil.example/x\" \u00e7\ud83d\ude00\n- [x] tamam",
  "reactions": { "+1": 3, "total_count": 3 }, "mentions_count": -1.5e3
}"#;

    fn url(tag: &str, name: &str) -> String {
        format!("{DOWNLOADS}{tag}/{name}")
    }

    #[test]
    fn reads_the_release_and_ignores_the_rest() {
        let r = release(SAMPLE).expect("sample parses");
        assert_eq!(r, Release { tag: "v0.2.0".into(), exe: url("v0.2.0", EXE), sums: url("v0.2.0", SUMS) });
    }

    #[test]
    fn hostile_json_is_refused_without_panicking() {
        let one = |assets: &str| format!(r#"{{"tag_name":"v1.0.0","assets":[{assets}]}}"#);
        let exe = r#"{"name":"rustview.exe","browser_download_url":"https://github.com/x"}"#;
        let sums = r#"{"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/y"}"#;
        assert!(release(&one(&format!("{exe},{sums}"))).is_some());
        for bad in [
            String::new(),
            "[]".into(),
            r#"{"assets":[]}"#.into(),
            r#"{"tag_name":1,"assets":[]}"#.into(),
            one(exe),
            one(&format!(r#"{exe},{{"name":"SHA256SUMS.txt.asc","browser_download_url":"https://github.com/y"}}"#)),
            one(&format!(r#"{{"name":"RustView.exe","browser_download_url":"https://github.com/x"}},{sums}"#)),
            one(&format!(r#"{{"name":"rustview.exe","browser_download_url":7}},{sums}"#)),
            one(&format!("{exe},{sums}")).replace("]}", "]"),
            one(&format!("{exe},{sums}")).replace("v1.0.0", "v1\\q"),
            one(&format!("{exe},{sums}")).replace("v1.0.0", "v1\n"),
            "[".repeat(100_000),
            format!(r#"{{"tag_name":"{}"#, "a".repeat(2 << 20)),
        ] {
            assert!(release(&bad).is_none(), "{}", &bad[..bad.len().min(80)]);
        }
        // A huge but well-formed string is fine; deep nesting stops at the cap.
        let long = format!(r#"{{"body":"{}","tag_name":"v1.0.0","assets":[{exe},{sums}]}}"#, "ş".repeat(1 << 20));
        assert_eq!(release(&long).unwrap().tag, "v1.0.0");
        assert!(release(&format!(r#"{{"x":{}1{}, "tag_name":"v1.0.0","assets":[{exe},{sums}]}}"#, "[".repeat(40), "]".repeat(40))).is_none());
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(version("v0.10.2"), Some([0, 10, 2]));
        assert!(version("v0.10.0") > version("v0.9.9") && version("v1.0.0") > version("v0.99.99"));
        for bad in ["0.1.0", "v1.2", "v1.2.3.4", "v1.2.3-beta", "v1..3", " v1.2.3", "v+1.2.3", "v99999999999999999999.0.0", "V1.2.3", ""] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert_eq!(Some(current()), version(concat!("v", env!("CARGO_PKG_VERSION"))));
    }

    #[test]
    fn daily_check_is_due_only_after_a_day() {
        let now = 1_800_000_000;
        assert!(due(None, now));
        assert!(!due(Some(now - 3600), now) && !due(Some(now), now));
        assert!(due(Some(now - DAY), now) && due(Some(now - 10 * DAY), now));
        assert!(due(Some(now + 60), now), "the clock went back");
    }

    #[test]
    fn sums_file_lines() {
        let sum = "AB".repeat(32);
        let text = format!("{}  rustview-0.2.0.zip\r\n{sum}  rustview.exe\r\n{}  rustview-setup-0.2.0.exe\r\n", "0".repeat(64), "1".repeat(64));
        assert_eq!(sum_for(&text, EXE), Some([0xAB; 32]));
        assert_eq!(sum_for(&format!("{sum} *rustview.exe\n"), EXE), Some([0xAB; 32]));
        assert_eq!(sum_for(&format!("{sum}  rustview.exe.bak\n"), EXE), None);
        assert_eq!(sum_for(&format!("{sum}  rustview.exe\n{}  rustview.exe\n", "cd".repeat(32)), EXE), None, "two different sums");
        assert_eq!(sum_for(&format!("{sum}  rustview.exe\n{sum}  rustview.exe\n"), EXE), Some([0xAB; 32]));
        assert_eq!(sum_for(&format!("{}  rustview.exe\n", &sum[1..]), EXE), None);
        assert_eq!(sum_for(&format!("{}+a  rustview.exe\n", &sum[2..]), EXE), None);
        assert_eq!(sum_for(&format!("{sum}  rustview.exe extra\n"), EXE), None);
        assert_eq!(sum_for("", EXE), None);
    }

    #[test]
    fn only_github_over_https() {
        assert_eq!(https_host("https://github.com/VolaMito/rustview"), Some("github.com"));
        assert!(landed_ok("https://release-assets.githubusercontent.com/github-production-release-asset/1?sig=a%2Fb&x=1"));
        assert!(landed_ok("https://objects.githubusercontent.com/x") && landed_ok(API));
        for bad in [
            "http://github.com/x",
            "https://github.com.evil.example/x",
            "https://evil.example/github.com/x",
            "https://github.com@evil.example/x",
            "https://evil.example\\@github.com/x",
            "https://github.com:8443/x",
            "https://GITHUB.com/x",
            "https://githubusercontent.com.evil.example/x",
            "https://evilgithubusercontent.com/x",
            "https://github.com/a b",
            "ftp://github.com/x",
            "https:///x",
        ] {
            assert!(!landed_ok(bad), "{bad}");
        }
    }

    #[test]
    fn last_check_is_worded_when_shown() {
        let s = |outcome: &str| State { outcome: outcome.into(), version: "0.2.0".into(), when: "14.12.2026 10:30".into(), ..Default::default() };
        let text = "Son denetim 14.12.2026 10:30: 0.2.0 çıktı; bu klasöre yazılamadığı için kendiliğinden kurulamıyor.";
        assert_eq!(s("available").text().as_deref(), Some(text));
        crate::lang::set(Some(crate::lang::Lang::En));
        assert_eq!(s("current").text().as_deref(), Some("Last checked 14.12.2026 10:30: up to date."));
        crate::lang::set(None);
        // Installed and waiting, until this process is that version (or newer).
        let mut installed = State { version: "99.0.0".into(), ..s("installed") };
        assert_eq!(installed.text().as_deref(), Some("Son denetim 14.12.2026 10:30: 99.0.0 kuruldu, bir sonraki açılışta kullanılacak."));
        installed.version = env!("CARGO_PKG_VERSION").into();
        assert_eq!(installed.text().as_deref(), Some("Son denetim 14.12.2026 10:30: güncel."));
        // The file before this format kept the Turkish sentence in that line.
        assert_eq!(s("Son denetim 13.12.2026 09:00: güncel.").text(), None);
        assert_eq!(State::default().text(), None);
    }

    #[test]
    fn sha256_of_abc() {
        let hex: String = sha256(b"abc").unwrap().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn tests_and_bench_never_update() {
        let ctx = egui::Context::default();
        assert!(!start(&ctx) && !check_now(&ctx));
        assert!(get(API, 1).is_err());
        assert!(EXE_PATH.get().is_none() && !ready());
    }

    /// A fake network: answers from a list and remembers what was asked.
    struct Net {
        answers: Vec<(String, u32, Vec<u8>)>,
        asked: RefCell<Vec<String>>,
    }

    impl Net {
        fn release(tag: &str, exe: &[u8], sums: String) -> Self {
            let json = SAMPLE.replace("v0.2.0", tag);
            let answers = vec![(API.into(), 200, json.into_bytes()), (url(tag, SUMS), 200, sums.into_bytes()), (url(tag, EXE), 200, exe.to_vec())];
            Net { answers, asked: RefCell::new(Vec::new()) }
        }
        fn get(&self, u: &str, cap: usize) -> Result<(u32, Vec<u8>), String> {
            self.asked.borrow_mut().push(u.to_owned());
            let (_, status, body) = self.answers.iter().find(|(a, _, _)| a == u).ok_or(format!("unknown {u}"))?;
            if body.len() > cap { Err("too big".into()) } else { Ok((*status, body.clone())) }
        }
    }

    fn sums_of(exe: &[u8]) -> String {
        let hex: String = sha256(exe).unwrap().iter().map(|b| format!("{b:02x}")).collect();
        format!("{}  rustview-0.2.0.zip\r\n{hex}  rustview.exe\r\n", "0".repeat(64))
    }

    /// A fresh install folder under %TEMP% with an "installed" rustview.exe.
    fn install(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustview-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(EXE), b"MZ old").unwrap();
        dir.join(EXE)
    }

    fn files(exe: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(exe.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn newer_release_replaces_the_exe() {
        let exe = install("apply");
        let net = Net::release("v0.2.0", b"MZ new", sums_of(b"MZ new"));
        assert_eq!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]), Ok(Outcome::Installed("v0.2.0".into())));
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ new");
        assert_eq!(std::fs::read(exe.with_extension("old")).unwrap(), b"MZ old");
        assert_eq!(files(&exe), ["rustview.exe", "rustview.old"]);
        assert_eq!(*net.asked.borrow(), [API.to_owned(), url("v0.2.0", SUMS), url("v0.2.0", EXE)], "sums before the exe");
        // A second update the next day replaces the first one's leftover .old.
        let net = Net::release("v0.3.0", b"MZ newer", sums_of(b"MZ newer"));
        assert_eq!(run(&|u, c| net.get(u, c), &exe, [0, 2, 0]), Ok(Outcome::Installed("v0.3.0".into())));
        assert_eq!((std::fs::read(&exe).unwrap(), std::fs::read(exe.with_extension("old")).unwrap()), (b"MZ newer".to_vec(), b"MZ new".to_vec()));
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn nothing_changes_unless_newer_and_verified() {
        let exe = install("refuse");
        let unchanged = |exe: &Path| std::fs::read(exe).unwrap() == b"MZ old" && files(exe) == ["rustview.exe"];
        // No release yet, the same version, a malformed tag: up to date, and no download.
        let mut net = Net::release("v0.2.0", b"MZ new", sums_of(b"MZ new"));
        net.answers[0].1 = 404;
        assert_eq!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]), Ok(Outcome::Current));
        let net = Net::release("v0.2.0", b"MZ new", sums_of(b"MZ new"));
        assert_eq!(run(&|u, c| net.get(u, c), &exe, [0, 2, 0]), Ok(Outcome::Current));
        assert_eq!(run(&|u, c| net.get(u, c), &exe, [1, 0, 0]), Ok(Outcome::Current), "never back to an older one");
        let net = Net::release("v0.2.0-rc1", b"MZ new", sums_of(b"MZ new"));
        assert_eq!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]), Ok(Outcome::Current));
        assert_eq!(net.asked.borrow().len(), 1);
        assert!(unchanged(&exe));
        // Server errors.
        let mut net = Net::release("v0.2.0", b"MZ new", sums_of(b"MZ new"));
        net.answers[0].1 = 403;
        assert!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]).is_err());
        net.answers[0].1 = 200;
        net.answers[1].1 = 500;
        assert!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]).is_err() && unchanged(&exe));
        // Wrong checksum, a checksum for something that is not an exe, no line for the exe.
        let net = Net::release("v0.2.0", b"MZ evil", sums_of(b"MZ new"));
        assert!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]).is_err() && unchanged(&exe));
        let net = Net::release("v0.2.0", b"<html>", sums_of(b"<html>"));
        assert!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]).is_err() && unchanged(&exe));
        let net = Net::release("v0.2.0", b"MZ new", sums_of(b"MZ new").replace("rustview.exe", "other.exe"));
        assert!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]).is_err() && unchanged(&exe));
        // Asset URLs pointing anywhere but this repository's downloads are never asked for.
        for evil in ["https://evil.example/rustview.exe", "https://github.com/someone/else/releases/download/v0.2.0/rustview.exe", "http://github.com/VolaMito/rustview/releases/download/v0.2.0/rustview.exe"] {
            let mut net = Net::release("v0.2.0", b"MZ new", sums_of(b"MZ new"));
            net.answers[0].2 = String::from_utf8(net.answers[0].2.clone()).unwrap().replace(&url("v0.2.0", EXE), evil).into_bytes();
            net.answers.push((evil.into(), 200, b"MZ new".to_vec()));
            assert!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]).is_err());
            assert_eq!(net.asked.borrow().len(), 1, "{evil}");
        }
        // Too big for the cap.
        let big = [b"MZ".as_slice(), &vec![0; MAX_EXE]].concat();
        let net = Net::release("v0.2.0", &big, sums_of(&big));
        assert!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]).is_err() && unchanged(&exe));
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn unwritable_folder_or_busy_old_leaves_the_exe() {
        let exe = install("locked");
        // `.part` that cannot be made (here a folder in its way, as a read-only install would refuse it): only reported.
        std::fs::create_dir(exe.with_extension("part")).unwrap();
        let net = Net::release("v0.2.0", b"MZ new", sums_of(b"MZ new"));
        assert_eq!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]), Ok(Outcome::Available("v0.2.0".into())));
        assert_eq!(net.asked.borrow().len(), 1, "nothing downloaded");
        std::fs::remove_dir(exe.with_extension("part")).unwrap();
        // An `.old` still running (held open without delete sharing): the swap fails and is undone.
        std::fs::write(exe.with_extension("old"), b"MZ older").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(exe.with_extension("old")).unwrap();
        assert!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ old");
        assert_eq!(files(&exe), ["rustview.exe", "rustview.old"]);
        drop(held);
        assert!(dev(Path::new(r"C:\kod\rustview\target\release\rustview.exe")) && !dev(&exe));
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn missing_exe_is_put_back_never_lost() {
        // As a swap whose rollback also failed would leave it: no rustview.exe, only the verified `.new`.
        let exe = install("gone");
        std::fs::rename(&exe, exe.with_extension("new")).unwrap();
        // Offline it still goes back.
        assert!(run(&|_, _| Err("offline".into()), &exe, [0, 1, 0]).is_err());
        assert_eq!((std::fs::read(&exe).unwrap(), files(&exe)), (b"MZ old".to_vec(), vec!["rustview.exe".to_owned()]));
        std::fs::rename(&exe, exe.with_extension("new")).unwrap();
        let net = Net::release("v0.2.0", b"MZ new", sums_of(b"MZ new"));
        assert_eq!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]), Ok(Outcome::Installed("v0.2.0".into())));
        assert_eq!((std::fs::read(&exe).unwrap(), std::fs::read(exe.with_extension("old")).unwrap()), (b"MZ new".to_vec(), b"MZ old".to_vec()));
        assert_eq!(files(&exe), ["rustview.exe", "rustview.old"]);
        // No `.new` either: the download is kept once the swap cannot take the exe's place, and the next check puts it there.
        std::fs::remove_file(&exe).unwrap();
        assert!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]).is_err());
        assert_eq!(std::fs::read(exe.with_extension("new")).unwrap(), b"MZ new");
        assert_eq!(run(&|u, c| net.get(u, c), &exe, [0, 1, 0]), Ok(Outcome::Installed("v0.2.0".into())));
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ new");
        // No exe and a download that fails its check: nothing is left that a later run would put in place.
        std::fs::remove_file(&exe).unwrap();
        let _ = std::fs::remove_file(exe.with_extension("old"));
        let evil = Net::release("v0.3.0", b"MZ evil", sums_of(b"MZ other"));
        assert!(run(&|u, c| evil.get(u, c), &exe, [0, 2, 0]).is_err());
        assert!(files(&exe).is_empty(), "{:?}", files(&exe));
        let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    }

    #[test]
    fn cancelled_restart_is_disarmed() {
        restart_later(true);
        assert!(RESTART.load(Relaxed) && RESTART_SHOWN.load(Relaxed));
        disarm();
        assert!(!RESTART.load(Relaxed) && !RESTART_SHOWN.load(Relaxed));
    }

    /// The one real request: `cargo test --release -- --ignored real_api` (the repository has no release yet: 404).
    #[test]
    #[ignore]
    fn real_api_answers() {
        let (status, body) = fetch(API, 1 << 20).expect("TLS and the request work");
        println!("HTTP {status}, {} bytes", body.len());
        assert!(status == 404 || status == 200 && release(&String::from_utf8_lossy(&body)).is_some());
    }
}
