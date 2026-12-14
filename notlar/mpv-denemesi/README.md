# mpv-spike: libmpv render API inside eframe 0.38 (glow)
Build (from this dir, PowerShell): `cmd /c '"C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>nul && cargo build --release'`
Then copy `dl\libmpv\libmpv-2.dll` next to `target\release\mpv-spike.exe` (the exe loads it at run time from its own folder; no .lib needed).
Test media: `mpv-spike.exe encode media\test1080.mp4 1920x1080 30 --log out\encode.txt` (libmpv encodes lavfi testsrc2 + sine with libx264/aac).
Play + startup timing: `mpv-spike.exe play <file> --log out\x.txt` (exits 300 ms after the first frame is on screen).
Full measurements: add `--full` (screenshots to the log's folder, CPU/paused/seek/minimize/hide tests). Other flags: `--late` (mpv init after the window),
`--prewarm-cuda`, `--skip-hidden`, `--mpvlog <path>`, `--opt key=value` (repeatable, overrides the option list in src/main.rs).
`bench.ps1 [-N 5]` runs the startup variants; `$env:SPIKE_CONFIGS='early;late'` selects some.
The window is always off-screen, without taskbar button or focus; mpv is muted with ao=null; every run ends by itself (60 s hard timeout).
FFI: src/mpv.rs. GL/egui integration: `Video::new` / `Video::render` and `App::ui` in src/main.rs.
