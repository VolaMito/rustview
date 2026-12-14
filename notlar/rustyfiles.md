# RustyFiles'tan alınacaklar (araştırma 2026-12-14, kaynak kodu okundu: gelenmedya/rustyfiles, MIT, GPUI)

## Windows'un önüne geçme
- Klasörlerde sessizce varsayılan olabiliyor çünkü `Folder\shell\open\command` için UserChoice koruması yok. Dosya uzantılarında (arşivler) bizimle aynısını yapıyor: ProgID + Capabilities + RegisteredApplications, varsayılanı kullanıcı seçer.
- Foto/video uzantıları için meşru tek yol: kaydol → `ms-settings:defaultapps?registeredAppUser=<ad>` → kullanıcı her uzantıyı seçer (~2 tık). UserChoice hash'i yazmak (SetUserFTA) YASAK: UCPD.sys engelliyor, antivirüs işaretliyor.
- Önerilen akış: ilk açılışta "Varsayılan yap" kartı + uygulama içinde uzantı listesi; `IApplicationAssociationRegistration::QueryCurrentDefault` ile her biri bizde olunca yeşil tik. En çok kullanılan 4–6 uzantı önce. Sonra: desteklenen tür açılıp varsayılan değilken tek seferlik hatırlatma.
- Arka planda çalışma: HKCU `...\CurrentVersion\Run` değeri `"<exe>" --background` (pencere açmaz); tepsi menüsü Aç / Ayarlar / Çıkış; son pencere kapanınca süreç kalır; ikinci başlatma mutex + adlandırılmış kanal ile devreder, `AllowSetForegroundWindow`. eframe'de: `ViewportCommand::CancelClose` + `Visible(false)`.
- Ayarlarda "Nasıl çalışsın" kartı: Yanında (hiçbir şeye dokunma) / Yerine (varsayılan + arka plan + Windows ile başlat). Ana sayfada kapatılabilir "Hızlı kurulum" kartı.
- Kaldırma: yazdığı anahtarları siler, eskiyi yedekten geri koyar.
- Tuzakları: imzasız exe'yi Defender truva atı saydı; güncelleme ayarı geri aldı; ikinci kopya açıldı.

## Tasarım dili (theme.rs)
| | Koyu | Açık |
|---|---|---|
| pencere zemini (Mica üstü) | #202020 %40 | #F3F3F3 %30 |
| içerik zemini | #141414 %45 | #FFFFFF %50 |
| kart / açılır menü | #2C2C2C | #F9F9F9 |
| kenarlık | beyaz %8 | siyah %7 |
| yazı / ikincil / üçüncül | beyaz %94 / %70 / %46 | siyah %90 / %62 / %45 |
| üzerine gelme / basılı / seçili | beyaz %6 / %10 / %8,5 | siyah %4 / %7 / %6 |
| vurgu | sistem vurgu rengi, yoksa #60CDFF | sistem, yoksa #005FB8 |
| tehlike | #FF99A4 | #C42B1C |

- Köşe 8 px, küçük 6 px; satır 30 px; başlık çubuğu 40 px (özel çizim); seçili satırda 3 px vurgu çubuğu.
- Arka plan Mica (DWM); pencere köşesi/kenarlığı DWM öznitelikleriyle; simgeler Segoe Fluent Icons (bizde de aynı).
- Ayarlar: solda 232 px gezinme (640 px altında 60 px simge şeridi), üstte arama kutusu (32 px); sayfa en çok 980 px; her ayar bir kart (1 px kenarlık, 8 px köşe, en az 64 px, 18 px simge, başlık + küçük ikincil açıklama); anahtar 40×20, 12 px topuz, açıkken vurgu rengi.
- Seçim animasyonu 450 ms kayar. Genel görünüm: Windows 11 Explorer'ın daha ferah ve koyu hâli, ince çizgi simgeler, yuvarlak paneller.
- Doğrulanmayan: yazı tipi (kodda ad yok), ipucu ve sağ tık menüsü biçimi.

## Yönetici izniyle varsayılan olma (araştırma 2026-12-14) — YAPILMAYACAK
- Grup ilkesi `DefaultAssociationsConfiguration`: belgelere göre yalnız etki alanına / Entra'ya bağlı bilgisayarda çalışır (bu PC: Windows 11 Pro, WORKGROUP → uygulanmaz), Home'da hiç yok, ancak oturum açışta devreye girer, tüm kullanıcıları etkiler, geri alması zor.
- `Dism /Import-DefaultAppAssociations`: yalnız YENİ kullanıcı profilleri.
- Microsoft: "kullanıcı sistem arayüzünde onaylamadan varsayılan programla değiştirilemez"; UCPD.sys yazmayı engeller. VLC, IrfanView, ImageGlass, 7-Zip de aynı şekilde Ayarlar sayfasına yönlendiriyor. Tek tık "Varsayılan yap" düğmesi yalnız tarayıcılara açık.
- Karar: kurulum sonunda uygulama açılır + Windows'un varsayılanlar sayfası rustview satırında açılır + uygulamadaki yeşil tikli liste. Yönetici izni gerekmez.
