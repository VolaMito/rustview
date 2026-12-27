# rustview

[English](README.md) · **Türkçe**

<img src="assets/logo.png" width="96" align="right" alt="">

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
