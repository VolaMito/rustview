# rustview

<img src="assets/logo.png" width="96" align="right" alt="">

A fast, light photo viewer and editor and video player for Windows 11, written in Rust. It is meant to replace Windows Photos and the Windows video player as your default app.

- **Opens fast.** A 12 MP photo is on screen about 0.2 s after a double-click; with rustview waiting in the background (about 6 MB of memory), under 0.1 s.
- **Photos:** crop, straighten, rotate, resize, light and color, filters, sharpen, blur and mosaic, text and picture overlays, undo and redo.
- **Video:** plays anything mpv plays, with GPU decoding, subtitles (Turkish code pages included), audio tracks, speed, frame grab, and resume where you left off.
- **Fits Windows 11:** dark and light theme, your accent color, a tray icon, optional start with Windows.

## Install

Download the zip from Releases, unpack it anywhere, and run `rustview.exe`. Keep `libmpv-2.dll` next to it; without it photos still work and videos show a message.

On first start rustview registers itself for photo and video files, starts running in the background and adds itself to startup. All three can be turned off in Settings. Windows only lets *you* choose the default app, so rustview opens the Default apps page once and shows which file types already open with it.

The exe is not code-signed, so SmartScreen or an antivirus may warn. The source is here to read and build.

## Build

Needs Rust and the MSVC build tools.

```
cargo build --release
```

For video, put `libmpv-2.dll` (from the [shinchiro mpv builds](https://github.com/shinchiro/mpv-winbuild-cmake/releases), `mpv-dev-x86_64`) in `vendor\`; the build copies it next to the exe.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). The bundled libmpv build is GPL, which is why.
