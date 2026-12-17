//! Per-user file association and autostart (HKCU, no admin). Windows does not let apps make themselves the default:
//! we register, and the user confirms in Settings (`open_default_apps`); no `UserChoice` key is ever written.
//! Tests and the bench never write the registry: every function that would is a no-op there.
use super::EXTS;
use super::video::VIDEO_EXTS;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR_PROGID, AssocQueryStringW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHDeleteKeyW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PWSTR, Result, w};

/// The names one version of the app registered under.
struct Names {
    image: &'static str,
    video: &'static str,
    /// `Software\Classes\Applications\<exe>`.
    exe: &'static str,
    /// `Software\<own>\Capabilities`, and the `RegisteredApplications` value.
    own: &'static str,
    value: &'static str,
}

const NAMES: Names = Names { image: "RustView.Image", video: "RustView.Video", exe: "rustview.exe", own: "RustView", value: "rustview" };
/// What the app wrote while it was called Bakış: `unregister` removes that too.
const OLD: Names = Names { image: "Bakis.Image", video: "Bakis.Video", exe: "bakis.exe", own: "Bakis", value: "Bakis" };
const REGISTERED: &str = r"Software\RegisteredApplications";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Tests and the bench must never change the user's registry or open Windows Settings.
fn off() -> bool {
    cfg!(test) || super::bench::on()
}

fn exe() -> Result<String> {
    Ok(std::env::current_exe()?.display().to_string())
}

/// `"<exe>" "%1"`, or with `--edit` before the file.
fn command(exe: &str, edit: bool) -> String {
    format!("\"{exe}\" {}\"%1\"", if edit { "--edit " } else { "" })
}

/// The autostart command: no window, only the background process.
fn run_command(exe: &str) -> String {
    format!("\"{exe}\" --background")
}

fn set(key: &str, name: &str, value: &str) -> Result<()> {
    let data: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    let mut h = HKEY::default();
    unsafe {
        RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut h, None).ok()?;
        let result = RegSetValueExW(h, &HSTRING::from(name), None, REG_SZ, Some(&data)).ok();
        let _ = RegCloseKey(h);
        result
    }
}

fn get(key: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 2048];
    let mut bytes = size_of_val(&buf) as u32;
    let data = Some(buf.as_mut_ptr().cast());
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name), RRF_RT_REG_SZ, None, data, Some(&mut bytes)) }.ok().ok()?;
    // `bytes` counts the terminating zero.
    Some(String::from_utf16_lossy(&buf[..(bytes as usize / 2).saturating_sub(1)]))
}

/// Already gone counts as removed.
fn removed(e: WIN32_ERROR) -> Result<()> {
    if e == ERROR_FILE_NOT_FOUND { Ok(()) } else { e.ok() }
}

/// Every extension the app opens, with the ProgID it opens through.
fn types(n: &Names) -> impl Iterator<Item = (&'static str, &'static str)> {
    let (image, video) = (n.image, n.video);
    EXTS.into_iter().map(move |e| (image, e)).chain(VIDEO_EXTS.into_iter().map(move |e| (video, e)))
}

/// Everything `register` writes, as (key under HKCU, value name, data).
fn values(exe: &str) -> Vec<(String, String, String)> {
    let n = &NAMES;
    let (open, icon) = (command(exe, false), format!("\"{exe}\",0"));
    let (app, caps) = (format!(r"Software\Classes\Applications\{}", n.exe), format!(r"Software\{}\Capabilities", n.own));
    let mut v = Vec::new();
    let mut put = |key: &str, name: &str, data: &str| v.push((key.to_owned(), name.to_owned(), data.to_owned()));
    // English whatever the UI language: written once, shown by Explorer long after the language may have changed.
    for (progid, kind) in [(n.image, "Image file"), (n.video, "Video file")] {
        let key = format!(r"Software\Classes\{progid}");
        put(&key, "", kind);
        put(&format!(r"{key}\DefaultIcon"), "", &icon);
        put(&format!(r"{key}\shell\open\command"), "", &open);
    }
    // Videos only open: there is no video editing.
    put(&format!(r"Software\Classes\{}\shell\edit\command", n.image), "", &command(exe, true));
    put(&app, "FriendlyAppName", "rustview");
    put(&format!(r"{app}\shell\open\command"), "", &open);
    put(&caps, "ApplicationName", "rustview");
    put(&caps, "ApplicationIcon", &icon);
    put(&caps, "ApplicationDescription", "Fast, light photo and video viewer and photo editor");
    for (progid, ext) in types(n) {
        put(&format!(r"{app}\SupportedTypes"), &format!(".{ext}"), "");
        put(&format!(r"{caps}\FileAssociations"), &format!(".{ext}"), progid);
        put(&format!(r"Software\Classes\.{ext}\OpenWithProgids"), progid, "");
    }
    put(REGISTERED, n.value, &caps);
    v
}

pub fn register() -> Result<()> {
    if off() {
        return Ok(());
    }
    let (_, result) = write_all(&values(&exe()?), set);
    if let Err(e) = &result {
        super::log(&format!("register: {e}"));
    }
    // What was written still counts: Explorer hears of it.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    result
}

/// Writes every value, past any that fails (one value another program locked must not cost all the rest). Whether
/// any was written, and the first failure, with its key.
fn write_all(values: &[(String, String, String)], mut set: impl FnMut(&str, &str, &str) -> Result<()>) -> (bool, Result<()>) {
    let (mut wrote, mut first) = (false, Ok(()));
    for (key, name, data) in values {
        match set(key, name, data) {
            Ok(()) => wrote = true,
            Err(e) if first.is_ok() => first = Err(windows::core::Error::new(e.code(), format!(r"{key}\{name}: {}", e.message()))),
            Err(_) => {}
        }
    }
    (wrote, first)
}

/// The values `register` writes that `read` does not show as written already.
fn differing(exe: &str, read: impl Fn(&str, &str) -> Option<String>) -> Vec<(String, String, String)> {
    values(exe).into_iter().filter(|(key, name, data)| read(key, name).is_none_or(|v| !v.eq_ignore_ascii_case(data))).collect()
}

/// Removes what `register` wrote, and what the app wrote under its old name. The `.ext\OpenWithProgids` keys stay:
/// other apps' values live there too.
pub fn unregister() -> Result<()> {
    if off() {
        return Ok(());
    }
    unsafe {
        for n in [&NAMES, &OLD] {
            let keys = [n.image, n.video].map(|p| format!(r"Software\Classes\{p}"));
            let more = [format!(r"Software\Classes\Applications\{}", n.exe), format!(r"Software\{}\Capabilities", n.own)];
            for key in keys.iter().chain(&more) {
                removed(SHDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(key)))?;
            }
            // Only if nothing else was put there: deleting a key that has subkeys fails.
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(format!(r"Software\{}", n.own)));
            removed(RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(REGISTERED), &HSTRING::from(n.value)))?;
            for (progid, ext) in types(n) {
                let key = HSTRING::from(format!(r"Software\Classes\.{ext}\OpenWithProgids"));
                removed(RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &HSTRING::from(progid)))?;
            }
        }
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}

/// None: not registered. Some(false): registered, but for a rustview.exe somewhere else.
pub fn registered() -> Option<bool> {
    // Also keeps the settings page snapshot the same on every machine.
    if off() {
        return None;
    }
    get(REGISTERED, NAMES.value)?;
    Some(get(&format!(r"Software\Classes\{}\shell\open\command", NAMES.image), "")?.eq_ignore_ascii_case(&command(&exe().ok()?, false)))
}

/// Whether Windows opens `.ext` (without the dot) with this app now, the user's own choice included.
pub fn is_default(ext: &str) -> bool {
    if off() {
        return false;
    }
    let Some((progid, _)) = types(&NAMES).find(|(_, e)| *e == ext) else { return false };
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    let r = unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_PROGID, &HSTRING::from(format!(".{ext}")), None, Some(PWSTR(buf.as_mut_ptr())), &mut len) };
    r.is_ok() && String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]).eq_ignore_ascii_case(progid)
}

/// Starts with Windows: the Run value holds this exe's `--background` command.
pub fn autostart() -> bool {
    !off() && exe().is_ok_and(|exe| get(RUN, NAMES.value).is_some_and(|v| v.eq_ignore_ascii_case(&run_command(&exe))))
}

pub fn set_autostart(on: bool) -> Result<()> {
    if off() {
        return Ok(());
    }
    if on {
        set(RUN, NAMES.value, &run_command(&exe()?))
    } else {
        removed(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), &HSTRING::from(NAMES.value)) })
    }
}

/// Another copy of rustview.exe registered last: this one takes its place, for the file types and for autostart, when
/// that copy is gone or this is the installed one (the setup takes over from a portable copy). Only what is there
/// already is rewritten; a developer build never does this.
pub fn heal() {
    let Ok(exe) = exe() else { return };
    let path = std::path::Path::new(&exe);
    if off() || super::update::dev(path) {
        return;
    }
    // Where installer\rustview.iss installs (DefaultDirName).
    let installed = std::env::var_os("LOCALAPPDATA")
        .is_some_and(|d| path.parent().is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(std::path::Path::new(&d).join(r"Programs\rustview"))));
    let open = get(REGISTERED, NAMES.value).and_then(|_| get(&format!(r"Software\Classes\{}\shell\open\command", NAMES.image), ""));
    let (files, run) = stale(open.as_deref(), get(RUN, NAMES.value).as_deref(), &exe, installed, |p| p.exists());
    if files || outdated(open.as_deref(), &exe, get) {
        // Only what differs, and Explorer told only when something was written: a value that keeps failing must not
        // refresh every icon at every start.
        let (wrote, result) = write_all(&differing(&exe, get), set);
        if let Err(e) = &result {
            super::log(&format!("heal: {e}"));
        }
        if wrote {
            unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        }
    }
    if run {
        let _ = set_autostart(true);
    }
}

/// Registered to this `exe` (the stored open command), but some value `register` writes is missing or different, as
/// after an update that opens new types: written again. Not registered stays so.
fn outdated(open: Option<&str>, exe: &str, read: impl Fn(&str, &str) -> Option<String>) -> bool {
    open.is_some_and(|o| o.eq_ignore_ascii_case(&command(exe, false))) && !differing(exe, read).is_empty()
}

/// Whether the stored open command (None: not registered) and Run value (None: no autostart) point elsewhere than
/// `exe`, and `exe` may take them: it is the `installed` copy or theirs no longer `exists`. A copy run once from
/// Downloads or a zip must not take the registration of one that is still there.
fn stale(open: Option<&str>, run: Option<&str>, exe: &str, installed: bool, exists: impl Fn(&std::path::Path) -> bool) -> (bool, bool) {
    // `"C:\…\rustview.exe" …`; anything else is not what we write, so it is rewritten.
    let gone = |cmd: &str| installed || cmd.strip_prefix('"').and_then(|c| c.split('"').next()).is_none_or(|p| !exists(std::path::Path::new(p)));
    // Paths in any letter case are the same file on Windows: `c:\users\…` and `C:\Users\…` must not rewrite each other.
    let other = |cmd: &str, ours: String| !cmd.eq_ignore_ascii_case(&ours);
    (open.is_some_and(|o| other(o, command(exe, false)) && gone(o)), run.is_some_and(|r| other(r, run_command(exe)) && gone(r)))
}

/// Windows' own default-apps page for rustview, where the user makes it the default.
pub fn open_default_apps() {
    if off() {
        return;
    }
    unsafe { ShellExecuteW(None, w!("open"), w!("ms-settings:defaultapps?registeredAppUser=rustview"), None, None, SW_SHOWNORMAL) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_only_new_names_for_every_type() {
        let exe = r"C:\Program Files\rustview\rustview.exe";
        let v = values(exe);
        let find = |key: &str, name: &str| v.iter().find(|(k, n, _)| k == key && n == name).map(|(_, _, d)| d.as_str());
        assert!(v.iter().all(|(k, n, d)| !format!("{k}{n}{d}").contains("Bakis") && !k.contains("UserChoice")));
        assert_eq!(find(r"Software\Classes\RustView.Image\shell\open\command", ""), Some(r#""C:\Program Files\rustview\rustview.exe" "%1""#));
        assert_eq!(find(r"Software\Classes\RustView.Image\shell\edit\command", ""), Some(r#""C:\Program Files\rustview\rustview.exe" --edit "%1""#));
        assert_eq!(find(r"Software\Classes\RustView.Video\DefaultIcon", ""), Some(r#""C:\Program Files\rustview\rustview.exe",0"#));
        assert_eq!(find(REGISTERED, "rustview"), Some(r"Software\RustView\Capabilities"));
        for ext in EXTS.iter().chain(&VIDEO_EXTS) {
            let progid = find(r"Software\RustView\Capabilities\FileAssociations", &format!(".{ext}")).expect(ext);
            assert_eq!(progid, if EXTS.contains(ext) { "RustView.Image" } else { "RustView.Video" });
            assert!(find(&format!(r"Software\Classes\.{ext}\OpenWithProgids"), progid).is_some());
        }
        assert!(["jfif", "heic", "heif", "hif", "avif"].iter().all(|e| EXTS.contains(e)));
    }

    #[test]
    fn old_names_are_what_bakis_wrote() {
        let old: Vec<_> = types(&OLD).collect();
        assert!(old.contains(&("Bakis.Image", "jpg")) && old.contains(&("Bakis.Video", "mp4")));
        assert_eq!((OLD.exe, OLD.own, OLD.value), ("bakis.exe", "Bakis", "Bakis"));
    }

    #[test]
    fn autostart_runs_hidden() {
        assert_eq!(run_command(r"C:\a b\rustview.exe"), r#""C:\a b\rustview.exe" --background"#);
    }

    #[test]
    fn a_copy_elsewhere_is_rewritten_only_where_registered() {
        let (portable, installed) = (r"D:\Araçlar\rustview\rustview.exe", r"C:\Users\a\AppData\Local\Programs\rustview\rustview.exe");
        let (open, run) = (command(portable, false), run_command(portable));
        let portable_gone = |p: &std::path::Path| p != std::path::Path::new(portable);
        let stray = r"C:\Users\a\Downloads\rustview.exe";
        // A stray copy takes over only from one that is gone.
        assert_eq!(stale(Some(&open), Some(&run), stray, false, portable_gone), (true, true));
        assert_eq!(stale(Some(&open), Some(&run), stray, false, |_| true), (false, false), "the other copy still exists");
        // The installed copy takes over from a portable one that is still there (README's promise).
        assert_eq!(stale(Some(&open), Some(&run), installed, true, |_| true), (true, true));
        assert_eq!(stale(Some(&open), Some(&run), portable, false, portable_gone), (false, false));
        assert_eq!(stale(None, None, installed, true, portable_gone), (false, false), "turned off stays off");
        assert_eq!(stale(Some(&command(installed, false)), Some(&run), installed, true, |_| true), (false, true));
        assert_eq!(stale(Some("rustview.exe %1"), None, stray, false, |_| true), (true, false), "not ours: rewritten");
        heal();
    }

    #[test]
    fn new_types_are_added_to_an_existing_registration() {
        let exe = r"C:\Users\a\AppData\Local\Programs\rustview\rustview.exe";
        let open = command(exe, false);
        let all = values(exe);
        let has = |skip: &str| {
            let v: Vec<_> = all.iter().filter(|(k, n, _)| !k.contains(skip) && !n.contains(skip)).cloned().collect();
            move |k: &str, n: &str| v.iter().find(|(vk, vn, _)| vk == k && vn == n).map(|(_, _, d)| d.clone())
        };
        assert!(!outdated(Some(&open), exe, has("nothing skipped")), "all there");
        assert!(outdated(Some(&open), exe, has(".heic")), "the update's new type is missing");
        assert!(!outdated(None, exe, has(".heic")), "turned off stays off");
        assert!(!outdated(Some(&command(r"D:\other\rustview.exe", false)), exe, has(".heic")), "another copy's: `stale` decides");
    }

    #[test]
    fn a_failed_value_does_not_stop_the_rest() {
        use windows::Win32::Foundation::E_ACCESSDENIED;
        let all = values(r"C:\a\rustview.exe");
        let mut written = 0;
        let (wrote, r) = write_all(&all, |key, name, _| {
            written += 1;
            if key.contains("FileAssociations") || name == "FriendlyAppName" { Err(E_ACCESSDENIED.into()) } else { Ok(()) }
        });
        assert_eq!((written, wrote), (all.len(), true), "every value tried");
        let e = r.unwrap_err();
        assert!(e.code() == E_ACCESSDENIED && e.message().contains("FriendlyAppName"), "the first failure: {}", e.message());
        assert_eq!(write_all(&all, |_, _, _| Ok(())).0, true);
    }

    #[test]
    fn a_value_that_keeps_failing_is_not_announced_at_every_start() {
        use windows::Win32::Foundation::E_ACCESSDENIED;
        let exe = r"C:\a\rustview.exe";
        // Everything written but one value another program holds.
        let stored: Vec<_> = values(exe).into_iter().filter(|(_, n, _)| n != "FriendlyAppName").collect();
        let read = |k: &str, n: &str| stored.iter().find(|(sk, sn, _)| sk == k && sn == n).map(|(_, _, d)| d.clone());
        let todo = differing(exe, read);
        assert_eq!(todo.len(), 1, "only what differs is written again");
        let (wrote, r) = write_all(&todo, |_, _, _| Err(E_ACCESSDENIED.into()));
        assert!(!wrote && r.is_err(), "nothing written: Explorer is not told");
        assert!(write_all(&todo, |_, _, _| Ok(())).0);
    }

    #[test]
    fn letter_case_of_the_path_is_the_same_file() {
        let (exe, lower) = (r"C:\Users\a\AppData\Local\Programs\rustview\rustview.exe", r"c:\users\a\appdata\local\programs\rustview\rustview.exe");
        let (open, run) = (command(lower, false), run_command(lower));
        assert_eq!(stale(Some(&open), Some(&run), exe, true, |_| true), (false, false));
        let stored: Vec<_> = values(lower);
        let read = |k: &str, n: &str| stored.iter().find(|(sk, sn, _)| sk == k && sn == n).map(|(_, _, d)| d.clone());
        assert!(!outdated(Some(&open), exe, read), "not rewritten on every start");
    }

    #[test]
    fn tests_never_touch_the_registry() {
        // Each would write or open something for real outside tests.
        assert!(register().is_ok() && unregister().is_ok() && set_autostart(true).is_ok());
        assert!(registered().is_none() && !autostart() && !is_default("jpg"));
    }
}
