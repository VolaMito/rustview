# rustview

**English** · [Türkçe](README.tr.md)

<img src="assets/logo.png" width="96" align="right" alt="">

A fast, light photo viewer and editor and video player for Windows 11, written in Rust. It is meant to replace Windows Photos and the Windows video player as your default app.

![A photo open in rustview](assets/screenshot-photo.webp)

| Edit and filter photos | Trim videos without re-encoding |
| --- | --- |
| ![The filters panel with live previews](assets/screenshot-filters.webp) | ![A video with a start and an end marked on the seek bar](assets/screenshot-video.webp) |

- **Opens fast.** A 12 MP photo is on screen about 0.2 s after a double-click; with rustview waiting in the background (about 6 MB of memory), under 0.1 s.
- **Photos:** crop, straighten, rotate, resize, light and color, filters, sharpen, blur and mosaic, text and picture overlays, undo and redo. Animated GIF, WebP and PNG play; HEIC and AVIF open when Windows has their extensions from the Microsoft Store. An info panel (I) shows the camera details, and the right-click menu copies, prints, sets the wallpaper, or saves a copy without the location.
- **Video:** plays anything mpv plays, with GPU decoding, subtitles (Turkish code pages included), audio tracks, speed, frame grab, and resume where you left off. Mark a start and an end (I, O) and save that part without re-encoding.
- **Fits Windows 11:** dark and light theme, your accent color, a tray icon, optional start with Windows.
- **Languages:** English, Deutsch, Español, Français, Português (Brasil), Türkçe, Русский, 简体中文, 日本語 and 한국어; it follows the Windows display language, or pick one in Settings → Appearance.

## Install

**Setup (recommended):** download `rustview-setup-<version>.exe` from [Releases](https://github.com/VolaMito/rustview/releases) and run it. It installs for your user only, without an admin prompt, into `%LOCALAPPDATA%\Programs\rustview`, adds a Start menu entry, and starts rustview when it finishes.

**Portable:** download `rustview-<version>.zip`, unpack it anywhere, and run `rustview.exe`. Keep `libmpv-2.dll` next to it; without it photos still work and videos show a message. If you install with the setup later, the installed copy takes over the file types and autostart from the portable one.

On its first start rustview registers itself for photo and video files, starts running in the background and adds itself to startup. All three can be turned off in Settings. Windows only lets *you* choose the default app, so rustview opens the Default apps page once and shows on its home screen which file types already open with it. Installing a newer setup over an existing one keeps your settings and does none of this again.

The exe is not code-signed, so SmartScreen or an antivirus may warn. The source is here to read and build.

## Updates

Once a day at most, rustview asks GitHub for the latest release. If it is newer, it downloads the new `rustview.exe`, checks it against the release's `SHA256SUMS.txt`, and puts it in place of the old one; the new version runs from the next start (while rustview waits hidden in the background, it restarts into it at once). Nothing else is sent: no personal data, no usage statistics. The video library (`libmpv-2.dll`) is only updated by a new setup.

To turn this off: Settings → Updates → "Install updates automatically". rustview then never goes online by itself; "Check now" still checks when you ask. A copy in a folder it cannot write to (for example under Program Files) only tells you that an update exists and links to the releases page.

The checksum comes from the same release as the exe: it catches a download that was damaged or cut short, not a release someone else published with access to the GitHub account.

## Uninstall

Settings → Apps → Installed apps → rustview → Uninstall. This closes rustview (asking about unsaved edits first), removes its file type registration, its startup entry and its files, and asks whether to delete your settings too (`%APPDATA%\RustView` and `%LOCALAPPDATA%\RustView`). For a portable copy: run `rustview.exe --unregister`, then delete the folder.

## Build

Needs Rust and the MSVC build tools.

```
cargo build --release
```

For video, put `libmpv-2.dll` (from the [shinchiro mpv builds](https://github.com/shinchiro/mpv-winbuild-cmake/releases), `mpv-dev-x86_64`) in `vendor\`; the build copies it next to the exe.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). The bundled libmpv build is GPL, which is why.
