# rustview

**[English](#rustview)** · **[Türkçe](#türkçe)**

<img src="assets/logo.png" width="96" align="right" alt="">

A fast, light photo viewer and editor and video player for Windows 11, written in Rust. It is meant to replace Windows Photos and the Windows video player as your default app. Free and open source: no ads, no usage statistics.

**[Download the latest version](https://github.com/VolaMito/rustview/releases/latest)**

![A photo open in rustview](assets/screenshot-photo.webp)

| Edit and filter photos | Trim videos without re-encoding |
| --- | --- |
| ![The filters panel with live previews](assets/screenshot-filters.webp) | ![A video with a start and an end marked on the seek bar](assets/screenshot-video.webp) |

- **Opens fast.** A 12 MP photo is on screen about 0.2 s after a double-click; with rustview waiting in the background (about 6 MB of memory), under 0.1 s.
- **Photos:** crop, straighten, rotate, resize, light and color, filters, sharpen, blur and mosaic, text and picture overlays, undo and redo. Animated GIF, WebP and PNG play; HEIC and AVIF open when Windows has their extensions from the Microsoft Store. An info panel (I) shows the camera details, and the right-click menu copies, prints, sets the wallpaper, or saves a copy without the location.
- **Video:** plays anything mpv plays, with GPU decoding, subtitles (Turkish code pages included), audio tracks, speed, frame grab, and resume where you left off. Mark a start and an end (I, O) and save that part without re-encoding. It starts at the keyframe before, so it can be a few seconds longer.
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

## Bugs and ideas

If something does not work or is missing, [open an issue](https://github.com/VolaMito/rustview/issues/new), in English or Turkish. Corrections to the translations are welcome too. Your Windows version, the rustview version (Settings → Updates) and what you did are enough.

## Build

Needs Rust and the MSVC build tools.

```
cargo build --release
```

For video, put `libmpv-2.dll` (from the [shinchiro mpv builds](https://github.com/shinchiro/mpv-winbuild-cmake/releases), `mpv-dev-x86_64`) in `vendor\`; the build copies it next to the exe.

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). The bundled libmpv build is GPL, which is why.

---

# Türkçe

**[English](#rustview)** · **[Türkçe](#türkçe)**

Windows 11 için hızlı ve hafif bir fotoğraf görüntüleyici, düzenleyici ve video oynatıcı. Rust ile yazıldı. Windows Fotoğraflar'ın ve Windows'un video oynatıcısının yerine varsayılan uygulaman olsun diye yapıldı. Ücretsiz ve açık kaynak; reklam yok, kullanım verisi toplamaz.

**[Son sürümü indir](https://github.com/VolaMito/rustview/releases/latest)**

![rustview'de açık bir fotoğraf](assets/screenshot-photo-tr.webp)

| Fotoğraf düzenleme ve filtreler | Videoyu yeniden kodlamadan kesme |
| --- | --- |
| ![Önizlemeli filtre ekranı](assets/screenshot-filters-tr.webp) | ![Başlangıcı ve bitişi işaretlenmiş bir video](assets/screenshot-video-tr.webp) |

- **Hızlı açılır.** 12 MP bir fotoğraf çift tıkladıktan yaklaşık 0,2 saniye sonra ekrandadır. rustview arka planda beklerken (yaklaşık 6 MB bellek) bu süre 0,1 saniyenin altına iner.
- **Fotoğraf:** kırpma, düzleştirme, döndürme, boyutlandırma, ışık ve renk, filtreler, keskinlik, bulanıklaştırma ve mozaik, yazı ve resim ekleme, geri alma ve yineleme. Hareketli GIF, WebP ve PNG oynar. HEIC ve AVIF, Windows'ta Microsoft Store'daki uzantıları kuruluysa açılır. Bilgi paneli (I) kamera bilgilerini gösterir. Sağ tık menüsünden kopyalayabilir, yazdırabilir, duvar kâğıdı yapabilir ya da konum bilgisi olmadan kopya kaydedebilirsin.
- **Video:** mpv'nin oynattığı her şeyi oynatır: ekran kartıyla çözme, altyazı (Türkçe karakterli eski altyazılar dahil), ses parçaları, hız, kare kaydetme ve kaldığın yerden devam etme. Başlangıcı ve bitişi işaretle (I, O), o bölümü yeniden kodlamadan kaydet. Kesit önceki anahtar kareden başladığı için birkaç saniye uzun olabilir.
- **Windows 11'e uyar:** koyu ve açık tema, kendi vurgu rengin, bildirim alanı simgesi, isteğe bağlı olarak Windows ile başlama.
- **Diller:** Türkçe, English, Deutsch, Español, Français, Português (Brasil), Русский, 简体中文, 日本語 ve 한국어. Windows'un görüntü dilini izler, istersen Ayarlar → Görünüm'den seçersin.

## Kurulum

**Kurulum dosyası (önerilen):** [Sürümler](https://github.com/VolaMito/rustview/releases) sayfasından `rustview-setup-<sürüm>.exe` dosyasını indirip çalıştır. Yönetici izni istemez, yalnızca senin kullanıcın için `%LOCALAPPDATA%\Programs\rustview` klasörüne kurulur, Başlat menüsüne eklenir ve bitince rustview'i açar.

**Taşınabilir:** `rustview-<sürüm>.zip` dosyasını indir, istediğin yere çıkar ve `rustview.exe` dosyasını çalıştır. `libmpv-2.dll` yanında kalsın; o olmadan fotoğraflar çalışır, videolar açılmaz. Sonradan kurulum dosyasıyla kurarsan dosya türlerini ve Windows ile başlamayı kurulu kopya devralır.

rustview ilk açılışta kendini fotoğraf ve video dosyaları için kaydeder, arka planda çalışmaya başlar ve başlangıca eklenir. Üçü de Ayarlar'dan kapatılabilir. Windows varsayılan uygulamayı yalnızca *senin* seçmene izin verir; bu yüzden rustview bir kez Varsayılan uygulamalar sayfasını açar ve hangi türlerin rustview ile açıldığını ana sayfasında gösterir. Var olanın üzerine yeni sürüm kurmak ayarlarını korur ve bunları yeniden yapmaz.

**Windows neden uyarı veriyor?** Exe dijital olarak imzalı değil, bu yüzden SmartScreen ya da antivirüs uyarabilir. Kaynak kodu burada; okuyabilir ve kendin derleyebilirsin.

## Güncellemeler

rustview günde en çok bir kez GitHub'daki son sürüme bakar. Daha yenisi varsa `rustview.exe` dosyasını indirir, sürümdeki `SHA256SUMS.txt` ile doğrular ve eskisinin yerine koyar. Yeni sürüm bir sonraki açılışta kullanılır; rustview arka planda gizli bekliyorsa hemen yeni sürümle yeniden başlar. Başka hiçbir şey gönderilmez: kişisel veri de kullanım istatistiği de yok. Video kitaplığı (`libmpv-2.dll`) yalnızca yeni kurulum dosyasıyla güncellenir.

Kapatmak için: Ayarlar → Güncellemeler → "Güncellemeleri otomatik kur". Kapalıyken rustview kendiliğinden internete bağlanmaz, yalnızca "Şimdi denetle"ye bastığında bakar. Yazılamayan bir klasördeki kopya (örneğin Program Files) güncelleme olduğunu söyler ve sürümler sayfasına yönlendirir.

Doğrulama özeti exe ile aynı sürümden gelir: bozulmuş ya da yarım kalmış bir indirmeyi yakalar, GitHub hesabını ele geçiren birinin yayınladığı sürümü değil.

## Kaldırma

Ayarlar → Uygulamalar → Yüklü uygulamalar → rustview → Kaldır. rustview'i kapatır (kaydedilmemiş düzenleme varsa önce sorar), dosya türü kaydını, başlangıç kaydını ve dosyalarını siler, ayarlarının da silinip silinmeyeceğini sorar (`%APPDATA%\RustView` ve `%LOCALAPPDATA%\RustView`). Taşınabilir kopya için `rustview.exe --unregister` komutunu çalıştır, sonra klasörü sil.

## Hata ve öneriler

Bir şey çalışmıyorsa ya da eksik geliyorsa [yeni bir konu aç](https://github.com/VolaMito/rustview/issues/new), Türkçe yazabilirsin. Windows sürümünü, rustview sürümünü (Ayarlar → Güncellemeler) ve ne yaptığında olduğunu eklemen yeterli.

## Derleme

Rust ve MSVC derleme araçları gerekir.

```
cargo build --release
```

Video için `libmpv-2.dll` dosyasını ([shinchiro mpv derlemeleri](https://github.com/shinchiro/mpv-winbuild-cmake/releases), `mpv-dev-x86_64`) `vendor\` klasörüne koy; derleme onu exe'nin yanına kopyalar.

## Lisans

GPL-3.0 veya sonrası, bkz. [LICENSE](LICENSE). Birlikte gelen libmpv derlemesi GPL olduğu için.
