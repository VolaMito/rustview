//! UI languages. The Turkish text in the source is the key: `t("Kaydet")` gives it in the current language from `ROWS`,
//! `t!("Silinemedi: {}", e)` fills a translated template's `{}`s in order. Turkish returns the key itself; a missing
//! translation falls back to English, then to the key. The tests check every key the source uses is in `ROWS`.
use std::fmt::{Display, Write};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Tr,
    En,
    De,
    Es,
    Fr,
}

pub const ALL: [Lang; 5] = [Lang::Tr, Lang::En, Lang::De, Lang::Es, Lang::Fr];

impl Lang {
    /// In its own language, as the language menu lists it.
    pub fn name(self) -> &'static str {
        ["Türkçe", "English", "Deutsch", "Español", "Français"][self as usize]
    }
    /// The settings file's value.
    pub fn code(self) -> &'static str {
        ["tr", "en", "de", "es", "fr"][self as usize]
    }
}

// The app's threads (mpv's events, the decoder) read one language; each test thread has its own, so a test that
// switches it never changes another's, and tests never read the Windows language.
#[cfg(not(test))]
static CURRENT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
#[cfg(not(test))]
fn load() -> u8 {
    CURRENT.load(std::sync::atomic::Ordering::Relaxed)
}
#[cfg(not(test))]
fn store(l: u8) {
    CURRENT.store(l, std::sync::atomic::Ordering::Relaxed)
}
#[cfg(test)]
thread_local!(static CURRENT: std::cell::Cell<u8> = const { std::cell::Cell::new(0) });
#[cfg(test)]
fn load() -> u8 {
    CURRENT.get()
}
#[cfg(test)]
fn store(l: u8) {
    CURRENT.set(l)
}

pub fn current() -> Lang {
    ALL[load() as usize]
}

/// The setting's choice; None follows Windows (Turkish in tests).
pub fn set(choice: Option<Lang>) {
    store(choice.unwrap_or_else(|| if cfg!(test) { Lang::Tr } else { from_langid(ui_language()) }) as u8);
}

fn ui_language() -> u16 {
    // kernel32 is linked anyway; one declaration instead of the windows crate's whole Globalization module.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    unsafe { GetUserDefaultUILanguage() }
}

/// Windows' display language (a LANGID, its low 10 bits the primary language) to ours; English for any other.
pub fn from_langid(id: u16) -> Lang {
    match id & 0x3FF {
        0x1F => Lang::Tr,
        0x07 => Lang::De,
        0x0A => Lang::Es,
        0x0C => Lang::Fr,
        _ => Lang::En,
    }
}

fn index() -> &'static std::collections::HashMap<&'static str, usize> {
    static INDEX: std::sync::OnceLock<std::collections::HashMap<&'static str, usize>> = std::sync::OnceLock::new();
    INDEX.get_or_init(|| ROWS.iter().enumerate().map(|(i, r)| (r[0], i)).collect())
}

/// `key` (the Turkish text) in the current language. No allocation: a hash lookup, nothing at all in Turkish.
pub fn t(key: &'static str) -> &'static str {
    let l = load() as usize;
    if l == 0 {
        return key;
    }
    let Some(row) = index().get(key).map(|&i| &ROWS[i]) else { return key };
    [row[l], row[1]].into_iter().find(|s| !s.is_empty()).unwrap_or(key)
}

/// Marks a key in a constant table, translated with `t` where it is shown; the scan test checks it like `t`'s.
pub const fn k(key: &'static str) -> &'static str {
    key
}

/// The template with its `{}`s replaced by `args` in order.
pub fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    for (i, part) in template.split("{}").enumerate() {
        if let Some(arg) = i.checked_sub(1).and_then(|i| args.get(i)) {
            let _ = write!(out, "{arg}");
        }
        out.push_str(part);
    }
    out
}

/// `t!("Kaydet")`, or `t!("Silinemedi: {}", e)`: the translated template filled in.
macro_rules! t {
    ($key:literal) => {
        $crate::lang::t($key)
    };
    ($key:literal, $($arg:expr),+ $(,)?) => {
        $crate::lang::fill($crate::lang::t($key), &[$(&$arg as &dyn std::fmt::Display),+])
    };
}

/// What goes before and after a percentage: Turkish writes %58, German and French 58 %, English and Spanish 58%.
pub fn percent() -> (&'static str, &'static str) {
    match current() {
        Lang::Tr => ("%", ""),
        Lang::De | Lang::Fr => ("", "\u{a0}%"),
        Lang::En | Lang::Es => ("", "%"),
    }
}

/// Status messages that report a failure (the toast shows them in the danger color).
const FAILED: [&str; 13] = [
    "Yazdırılamadı",
    "Kesit kaydedilemedi: {}",
    "Duvar kâğıdı ayarlanamadı: {}",
    "\"{}\" açılamadı: {}",
    "Açılamadı: {}",
    "Kaydedilemedi: {}",
    "Kayıt yapılamadı: {}",
    "Silinemedi: {}",
    "Yapılamadı: {}",
    "Ayarlar kaydedilemedi: {}",
    "Video açılamadı: {}",
    "Kare kaydedilemedi: {}",
    "Segoe UI yazı tipi bulunamadı",
];

/// Whether `text` is one of the failure messages in the current language: it starts with the template's text before
/// the first `{}` and has the rest of its parts in order.
pub fn failed(text: &str) -> bool {
    FAILED.iter().any(|key| {
        let mut parts = t(key).split("{}");
        let Some(rest) = text.strip_prefix(parts.next().unwrap_or("")) else { return false };
        parts.try_fold(rest, |rest, part| rest.find(part).map(|at| &rest[at + part.len()..])).is_some()
    })
}

/// Turkish, English, German, Spanish, French. French puts a no-break space (U+00A0) before : ? ! and inside « ».
#[rustfmt::skip]
const ROWS: &[[&str; 5]] = &[
    // main.rs: crop ratios, errors, dialogs, the bars
    ["Serbest", "Free", "Frei", "Libre", "Libre"],
    ["Orijinal", "Original", "Original", "Original", "Original"],
    ["Kare", "Square", "Quadrat", "Cuadrado", "Carré"],
    ["çözücü hata verdi", "decoder error", "Decoderfehler", "error del descodificador", "erreur du décodeur"],
    ["bu dosya türü desteklenmiyor", "this file type isn't supported", "dieser Dateityp wird nicht unterstützt", "este tipo de archivo no es compatible", "ce type de fichier n’est pas pris en charge"],
    ["fotoğraf açılamayacak kadar büyük", "the photo is too large to open", "das Foto ist zu groß zum Öffnen", "la foto es demasiado grande para abrirla", "la photo est trop grande pour être ouverte"],
    ["dosya bozuk ya da eksik", "the file is damaged or incomplete", "die Datei ist beschädigt oder unvollständig", "el archivo está dañado o incompleto", "le fichier est endommagé ou incomplet"],
    ["Windows'a Microsoft Store'dan \"HEIF Image Extensions\" ve \"HEVC Video Extensions\" kurulmalı", "Windows needs the \"HEIF Image Extensions\" and \"HEVC Video Extensions\" from the Microsoft Store", "Windows braucht die „HEIF Image Extensions“ und „HEVC Video Extensions“ aus dem Microsoft Store", "Windows necesita las extensiones \"HEIF Image Extensions\" y \"HEVC Video Extensions\" de Microsoft Store", "Windows a besoin des extensions «\u{a0}HEIF Image Extensions\u{a0}» et «\u{a0}HEVC Video Extensions\u{a0}» du Microsoft Store"],
    ["Windows'a Microsoft Store'dan \"AV1 Video Extension\" kurulmalı", "Windows needs the \"AV1 Video Extension\" from the Microsoft Store", "Windows braucht die „AV1 Video Extension“ aus dem Microsoft Store", "Windows necesita la extensión \"AV1 Video Extension\" de Microsoft Store", "Windows a besoin de l’extension «\u{a0}AV1 Video Extension\u{a0}» du Microsoft Store"],
    ["dosya bozuk olabilir ya da Windows'ta \"HEVC Video Extensions\" eksik", "the file may be damaged, or Windows is missing the \"HEVC Video Extensions\"", "die Datei ist vielleicht beschädigt, oder Windows fehlen die „HEVC Video Extensions“", "puede que el archivo esté dañado o que a Windows le falten las \"HEVC Video Extensions\"", "le fichier est peut-être endommagé, ou Windows n’a pas les «\u{a0}HEVC Video Extensions\u{a0}»"],
    ["dosya bozuk olabilir ya da Windows'ta \"AV1 Video Extension\" eksik", "the file may be damaged, or Windows is missing the \"AV1 Video Extension\"", "die Datei ist vielleicht beschädigt, oder Windows fehlt die „AV1 Video Extension“", "puede que el archivo esté dañado o que a Windows le falte la \"AV1 Video Extension\"", "le fichier est peut-être endommagé, ou Windows n’a pas l’extension «\u{a0}AV1 Video Extension\u{a0}»"],
    ["\"{}\" açılamadı: {}", "\"{}\" couldn't be opened: {}", "„{}“ konnte nicht geöffnet werden: {}", "No se pudo abrir \"{}\": {}", "Impossible d’ouvrir « {} »\u{a0}: {}"],
    ["Resim ve video", "Images and videos", "Bilder und Videos", "Imágenes y vídeos", "Images et vidéos"],
    ["Resim", "Image", "Bild", "Imagen", "Image"],
    ["Video", "Video", "Video", "Vídeo", "Vidéo"],
    ["Kopya olarak kaydet", "Save a copy", "Kopie speichern", "Guardar una copia", "Enregistrer une copie"],
    ["Vazgeç", "Don't save", "Nicht speichern", "No guardar", "Ne pas enregistrer"],
    ["İptal", "Cancel", "Abbrechen", "Cancelar", "Annuler"],
    ["\"{}\" üzerindeki düzenlemeler kaydedilmedi. Vazgeçersen kaybolurlar.", "Your edits to \"{}\" haven't been saved. They will be lost if you don't save them.", "Die Änderungen an „{}“ wurden nicht gespeichert. Ohne Speichern gehen sie verloren.", "Los cambios en \"{}\" no se han guardado. Si no los guardas, se perderán.", "Les modifications de « {} » n’ont pas été enregistrées. Elles seront perdues si vous ne les enregistrez pas."],
    ["Kaydedilmemiş değişiklik", "Unsaved changes", "Nicht gespeicherte Änderungen", "Cambios sin guardar", "Modifications non enregistrées"],
    ["{}-düzenli", "{}-edited", "{}-bearbeitet", "{}-editado", "{}-modifié"],
    ["Kaydet", "Save", "Speichern", "Guardar", "Enregistrer"],
    ["\"{}\" dosyasının üzerine yazılsın mı? Önceki hâli geri getirilemez.", "Overwrite \"{}\"? The previous version can't be restored.", "„{}“ überschreiben? Die vorherige Version kann nicht wiederhergestellt werden.", "¿Quieres sobrescribir \"{}\"? La versión anterior no se podrá recuperar.", "Remplacer « {} »\u{a0}? La version précédente ne pourra pas être restaurée."],
    ["Evet", "Yes", "Ja", "Sí", "Oui"],
    ["Hayır", "No", "Nein", "No", "Non"],
    ["Kaydedildi: {}", "Saved: {}", "Gespeichert: {}", "Guardado: {}", "Enregistré\u{a0}: {}"],
    [".{} türü desteklenmiyor", ".{} files aren't supported", ".{}-Dateien werden nicht unterstützt", "Los archivos .{} no son compatibles", "Les fichiers .{} ne sont pas pris en charge"],
    ["Kaydedilemedi: {}", "Couldn't save: {}", "Speichern fehlgeschlagen: {}", "No se pudo guardar: {}", "Impossible d’enregistrer\u{a0}: {}"],
    ["Panoya kopyalandı", "Copied to clipboard", "In die Zwischenablage kopiert", "Copiado al portapapeles", "Copié dans le Presse-papiers"],
    ["\nBu hareketli bir resim: kaydedince yalnız ilk kare kalır.", "\nThis is an animated image: saving keeps only the first frame.", "\nDies ist ein animiertes Bild: Beim Speichern bleibt nur das erste Bild erhalten.", "\nEs una imagen animada: al guardar solo se conserva el primer fotograma.", "\nC’est une image animée\u{a0}: l’enregistrement ne conserve que la première image."],
    ["{} kare", "{} frames", "{} Bilder", "{} fotogramas", "{}\u{a0}images"],
    ["\nKaydedilmemiş değişiklikler de kaybolur.","\nUnsaved changes will be lost too.", "\nNicht gespeicherte Änderungen gehen ebenfalls verloren.", "\nLos cambios sin guardar también se perderán.", "\nLes modifications non enregistrées seront aussi perdues."],
    ["Sil", "Delete", "Löschen", "Eliminar", "Supprimer"],
    ["\"{}\" Geri Dönüşüm Kutusu'na taşınsın mı?{}", "Move \"{}\" to the Recycle Bin?{}", "„{}“ in den Papierkorb verschieben?{}", "¿Quieres mover \"{}\" a la Papelera de reciclaje?{}", "Déplacer « {} » vers la Corbeille\u{a0}?{}"],
    ["Silinemedi: {}", "Couldn't delete: {}", "Löschen fehlgeschlagen: {}", "No se pudo eliminar: {}", "Impossible de supprimer\u{a0}: {}"],
    ["Geri Dönüşüm Kutusu'na taşındı: {}", "Moved to the Recycle Bin: {}", "In den Papierkorb verschoben: {}", "Movido a la Papelera de reciclaje: {}", "Déplacé vers la Corbeille\u{a0}: {}"],
    ["Düzenlemeden çık (E)", "Stop editing (E)", "Bearbeitung beenden (E)", "Salir de la edición (E)", "Quitter la modification (E)"],
    ["Düzenle", "Edit", "Bearbeiten", "Editar", "Modifier"],
    ["Düzenle (E)", "Edit (E)", "Bearbeiten (E)", "Editar (E)", "Modifier (E)"],
    ["Aç (Ctrl+O)", "Open (Ctrl+O)", "Öffnen (Strg+O)", "Abrir (Ctrl+O)", "Ouvrir (Ctrl+O)"],
    ["Sağa döndür", "Rotate right", "Rechts drehen", "Girar a la der.", "Pivoter à droite"],
    ["Geri Dönüşüm Kutusu'na taşı (Delete)", "Move to the Recycle Bin (Delete)", "In den Papierkorb verschieben (Entf)", "Mover a la Papelera de reciclaje (Supr)", "Déplacer vers la Corbeille (Suppr)"],
    ["Geri al (Ctrl+Z)", "Undo (Ctrl+Z)", "Rückgängig (Strg+Z)", "Deshacer (Ctrl+Z)", "Annuler (Ctrl+Z)"],
    ["Yinele (Ctrl+Y)", "Redo (Ctrl+Y)", "Wiederholen (Strg+Y)", "Rehacer (Ctrl+Y)", "Rétablir (Ctrl+Y)"],
    ["Kaydet (üzerine yaz)", "Save (overwrite)", "Speichern (überschreiben)", "Guardar (sobrescribir)", "Enregistrer (remplacer)"],
    ["Değişiklik yok", "No changes", "Keine Änderungen", "No hay cambios", "Aucune modification"],
    ["Farklı kaydet…", "Save as…", "Speichern unter…", "Guardar como…", "Enregistrer sous…"],
    ["Konumsuz kopya kaydet…", "Save a copy without location…", "Kopie ohne Standort speichern…", "Guardar copia sin ubicación…", "Enregistrer une copie sans localisation…"],
    ["{}-konumsuz", "{}-no-location", "{}-ohne-Standort", "{}-sin-ubicación", "{}-sans-localisation"],
    ["Yazdır", "Print", "Drucken", "Imprimir", "Imprimer"],
    ["Ctrl+P", "Ctrl+P", "Strg+P", "Ctrl+P", "Ctrl+P"],
    ["Önce kaydet: kaydedilmemiş düzenlemeler yazdırılmaz", "Save first: unsaved edits aren't printed", "Zuerst speichern: Ungespeicherte Änderungen werden nicht gedruckt", "Guarda primero: los cambios sin guardar no se imprimen", "Enregistrez d’abord\u{a0}: les modifications non enregistrées ne sont pas imprimées"],
    ["Yazdırılamadı", "Couldn't print", "Drucken fehlgeschlagen", "No se pudo imprimir", "Impossible d’imprimer"],
    ["Panoya kopyala", "Copy to clipboard", "In Zwischenablage kopieren", "Copiar al portapapeles", "Copier dans le Presse-papiers"],
    ["Ctrl+S", "Ctrl+S", "Strg+S", "Ctrl+S", "Ctrl+S"],
    ["Ctrl+C", "Ctrl+C", "Strg+C", "Ctrl+C", "Ctrl+C"],
    ["Tam ekran (F11)", "Full screen (F11)", "Vollbild (F11)", "Pantalla completa (F11)", "Plein écran (F11)"],
    ["Ayarlar", "Settings", "Einstellungen", "Configuración", "Paramètres"],
    ["Sığdır (F)", "Fit to window (F)", "An Fenster anpassen (F)", "Ajustar a la ventana (F)", "Ajuster à la fenêtre (F)"],
    ["Yakınlaştır", "Zoom in", "Vergrößern", "Acercar", "Zoom avant"],
    ["Uzaklaştır", "Zoom out", "Verkleinern", "Alejar", "Zoom arrière"],
    ["{} GB", "{} GB", "{} GB", "{} GB", "{}\u{a0}Go"],
    ["{} MB", "{} MB", "{} MB", "{} MB", "{}\u{a0}Mo"],
    ["{} KB", "{} KB", "{} KB", "{} KB", "{}\u{a0}Ko"],
    ["Önceki", "Previous", "Zurück", "Anterior", "Précédent"],
    ["Sonraki", "Next", "Weiter", "Siguiente", "Suivant"],
    ["Güncelleme hazır, bir sonraki açılışta kullanılacak", "Update ready, used from the next start", "Update bereit, wird beim nächsten Start verwendet", "Actualización lista; se usará en el próximo inicio", "Mise à jour prête, utilisée au prochain démarrage"],
    ["rustview {} sürümüne güncellendi.", "Updated to rustview {}.", "Auf rustview {} aktualisiert.", "Actualizado a rustview {}.", "Mis à jour vers rustview {}."],
    ["Geri (Esc)", "Back (Esc)", "Zurück (Esc)", "Atrás (Esc)", "Retour (Échap)"],
    // settings.rs
    ["Çalışma şekli", "Background", "Hintergrund", "Segundo plano", "Arrière-plan"],
    ["Görünüm", "Appearance", "Darstellung", "Apariencia", "Apparence"],
    ["Dosyalar", "Files", "Dateien", "Archivos", "Fichiers"],
    ["Performans", "Performance", "Leistung", "Rendimiento", "Performances"],
    ["Entegrasyon", "Integration", "Integration", "Integración", "Intégration"],
    ["Güncellemeler", "Updates", "Updates", "Actualizaciones", "Mises à jour"],
    ["Ayarlarda ara", "Search settings", "Einstellung suchen", "Buscar una configuración", "Rechercher un paramètre"],
    ["Aramayı temizle", "Clear search", "Suche löschen", "Borrar búsqueda", "Effacer la recherche"],
    ["Yapılamadı: {}", "Failed: {}", "Fehlgeschlagen: {}", "Error: {}", "Échec\u{a0}: {}"],
    ["Pencereyi kapatınca rustview gizlenip bekler, çift tıklanan fotoğraf ve video anında açılır. Beklerken yaklaşık 6 MB bellek kullanır, işlemci kullanmaz. Kapalıyken pencereyi kapatmak uygulamadan çıkar.", "Closing the window hides rustview and keeps it waiting, so double-clicked photos and videos open instantly. While waiting it uses about 6 MB of memory and no CPU. When off, closing the window exits the app.", "Beim Schließen des Fensters wird rustview ausgeblendet und wartet, sodass doppelt geklickte Fotos und Videos sofort öffnen. Im Wartezustand belegt es etwa 6 MB Arbeitsspeicher und keine CPU-Zeit. Wenn deaktiviert, beendet das Schließen des Fensters die App.", "Al cerrar la ventana, rustview se oculta y queda a la espera, así que las fotos y los vídeos se abren al instante con doble clic. En espera usa unos 6 MB de memoria y nada de CPU. Si está desactivado, cerrar la ventana cierra la aplicación.", "La fermeture de la fenêtre masque rustview, qui reste en attente\u{a0}: les photos et vidéos s’ouvrent alors instantanément d’un double-clic. En attente, il utilise environ 6\u{a0}Mo de mémoire et aucun processeur. Désactivé, la fermeture de la fenêtre quitte l’application."],
    ["Arka planda çalış", "Run in the background", "Im Hintergrund ausführen", "Ejecutar en segundo plano", "Exécuter en arrière-plan"],
    ["Oturum açılınca rustview pencere açmadan arka planda başlar, ilk dosya da anında açılır.", "rustview starts in the background without a window when you sign in, so even the first file opens instantly.", "rustview startet bei der Anmeldung ohne Fenster im Hintergrund, sodass auch die erste Datei sofort öffnet.", "rustview se inicia en segundo plano sin ventana al iniciar sesión, así que incluso el primer archivo se abre al instante.", "rustview démarre en arrière-plan sans fenêtre à l’ouverture de session, pour que même le premier fichier s’ouvre instantanément."],
    ["Windows ile başlat", "Start with Windows", "Mit Windows starten", "Iniciar con Windows", "Démarrer avec Windows"],
    ["Windows ile başlayacak.", "rustview will start with Windows.", "rustview wird mit Windows gestartet.", "rustview se iniciará con Windows.", "rustview démarrera avec Windows."],
    ["Windows ile başlamayacak.", "rustview won't start with Windows.", "rustview wird nicht mit Windows gestartet.", "rustview no se iniciará con Windows.", "rustview ne démarrera plus avec Windows."],
    ["Saatin yanındaki simgeden rustview açılır, ayarlara gidilir ya da tamamen kapatılır.", "The icon next to the clock opens rustview or its settings, or exits it completely.", "Über das Symbol neben der Uhr lässt sich rustview öffnen, konfigurieren oder ganz beenden.", "El icono junto al reloj abre rustview o su configuración, o lo cierra por completo.", "L’icône près de l’horloge ouvre rustview ou ses paramètres, ou le quitte complètement."],
    ["Bildirim alanı simgesi", "Notification area icon", "Symbol im Infobereich", "Icono del área de notificación", "Icône de la zone de notification"],
    ["Sistem", "System", "System", "Sistema", "Système"],
    ["Koyu", "Dark", "Dunkel", "Oscuro", "Sombre"],
    ["Açık", "Light", "Hell", "Claro", "Clair"],
    ["Sistem, Windows'un uygulama rengini izler.", "System follows the Windows app mode.", "System folgt dem App-Modus von Windows.", "Sistema sigue el modo de aplicación de Windows.", "Système suit le mode d’application de Windows."],
    ["Tema", "Theme", "Design", "Tema", "Thème"],
    ["Fotoğraf ve videonun arkasındaki alan temadan bağımsız olarak siyah olur.", "The area behind photos and videos is black, whatever the theme.", "Der Bereich hinter Fotos und Videos ist unabhängig vom Design schwarz.", "El área detrás de las fotos y los vídeos es negra, sea cual sea el tema.", "La zone derrière les photos et vidéos est noire, quel que soit le thème."],
    ["Siyah arka plan", "Black background", "Schwarzer Hintergrund", "Fondo negro", "Fond noir"],
    ["Kapalıyken tekerlek önceki ya da sonraki fotoğrafa geçer, Ctrl + tekerlek yakınlaştırır.", "When off, the wheel goes to the previous or next photo and Ctrl\u{a0}+\u{a0}wheel zooms.", "Wenn deaktiviert, wechselt das Mausrad zum vorherigen oder nächsten Foto, Strg\u{a0}+\u{a0}Mausrad zoomt.", "Si está desactivado, la rueda pasa a la foto anterior o siguiente y Ctrl\u{a0}+\u{a0}rueda hace zoom.", "Désactivé, la molette passe à la photo précédente ou suivante, et Ctrl\u{a0}+\u{a0}molette zoome."],
    ["Fare tekerleği yakınlaştırır", "Mouse wheel zooms", "Mausrad zoomt", "La rueda hace zoom", "La molette zoome"],
    ["rustview bir sonraki açılışta aynı boyutta, aynı yerde ve tam boy açıksa yine tam boy açılır.", "rustview opens at the same size and place next time, and maximized if it was.", "rustview öffnet beim nächsten Start in derselben Größe und Position, maximiert, falls es maximiert war.", "rustview se abre la próxima vez con el mismo tamaño y en el mismo lugar, y maximizado si lo estaba.", "rustview s’ouvre la prochaine fois à la même taille et au même endroit, et agrandi s’il l’était."],
    ["Pencerenin boyutunu ve yerini hatırla", "Remember window size and position", "Fenstergröße und -position merken", "Recordar el tamaño y la posición de la ventana", "Mémoriser la taille et la position de la fenêtre"],
    ["Dosya yine de Geri Dönüşüm Kutusu'na taşınır. Kaydedilmemiş düzenleme varsa her zaman sorulur.", "Files still go to the Recycle Bin. With unsaved edits rustview always asks.", "Dateien landen trotzdem im Papierkorb. Bei nicht gespeicherten Änderungen wird immer gefragt.", "Los archivos van igualmente a la Papelera de reciclaje. Si hay cambios sin guardar, siempre se pregunta.", "Les fichiers vont quand même dans la Corbeille. En cas de modifications non enregistrées, la question est toujours posée."],
    ["Silmeden önce sor", "Ask before deleting", "Vor dem Löschen fragen", "Preguntar antes de eliminar", "Demander avant de supprimer"],
    ["JPEG olarak kaydederken kullanılır. Yüksek değer daha iyi görüntü ama daha büyük dosya demek.", "Used when saving as JPEG. Higher means a better picture but a larger file.", "Wird beim Speichern als JPEG verwendet. Ein höherer Wert ergibt ein besseres Bild, aber eine größere Datei.", "Se usa al guardar como JPEG. Un valor más alto da mejor imagen, pero un archivo más grande.", "Utilisée pour l’enregistrement en JPEG. Une valeur plus élevée donne une meilleure image, mais un fichier plus lourd."],
    ["JPEG kalitesi", "JPEG quality", "JPEG-Qualität", "Calidad JPEG", "Qualité JPEG"],
    ["Sonraki ve önceki fotoğraf arka planda hazırlanır, oklarla geçiş beklemeden olur. Biraz daha bellek kullanır.", "The next and previous photos are prepared in the background, so the arrow keys switch without waiting. Uses a little more memory.", "Das nächste und das vorherige Foto werden im Hintergrund vorbereitet, sodass die Pfeiltasten ohne Wartezeit wechseln. Benötigt etwas mehr Arbeitsspeicher.", "Las fotos siguiente y anterior se preparan en segundo plano, así que las flechas cambian de foto sin esperas. Usa algo más de memoria.", "Les photos suivante et précédente sont préparées en arrière-plan\u{a0}: les flèches changent de photo sans attente. Utilise un peu plus de mémoire."],
    ["Komşu fotoğrafları önceden yükle", "Preload neighboring photos", "Benachbarte Fotos vorladen", "Precargar las fotos vecinas", "Précharger les photos voisines"],
    ["Videoyu ekran kartı çözer, işlemci boşta kalır. Kapalıyken video biraz daha hızlı açılır ama işlemciyi daha çok kullanır.", "The graphics card decodes videos and the CPU stays idle. When off, videos open a little faster but use more CPU.", "Die Grafikkarte dekodiert Videos, der Prozessor bleibt frei. Wenn deaktiviert, öffnen Videos etwas schneller, belasten aber den Prozessor stärker.", "La tarjeta gráfica descodifica el vídeo y el procesador queda libre. Si está desactivado, los vídeos se abren algo más rápido, pero usan más el procesador.", "La carte graphique décode la vidéo et le processeur reste libre. Désactivé, les vidéos s’ouvrent un peu plus vite mais sollicitent davantage le processeur."],
    ["GPU hızlandırma", "GPU acceleration", "GPU-Beschleunigung", "Aceleración por GPU", "Accélération GPU"],
    ["5 dakikadan uzun bir video yeniden açıldığında bırakıldığı yerden başlar.", "A video longer than 5 minutes starts where you left off when you open it again.", "Ein Video über 5 Minuten wird beim erneuten Öffnen an der zuletzt gesehenen Stelle fortgesetzt.", "Un vídeo de más de 5 minutos se reanuda donde lo dejaste al volver a abrirlo.", "Une vidéo de plus de 5\u{a0}minutes reprend là où vous l’avez laissée quand vous la rouvrez."],
    ["Kaldığı yerden devam et", "Resume where you left off", "An letzter Stelle fortsetzen", "Reanudar donde lo dejaste", "Reprendre là où vous en étiez"],
    ["Videonun içindeki ya da yanındaki altyazı kendiliğinden açılır. Oynatırken altyazı düğmesinden değiştirilebilir.", "Subtitles inside or next to the video turn on by themselves. Change them with the subtitles button while playing.", "Untertitel im Video oder daneben werden automatisch eingeblendet. Beim Abspielen über die Untertitel-Schaltfläche änderbar.", "Los subtítulos dentro del vídeo o junto a él se activan solos. Puedes cambiarlos con el botón de subtítulos durante la reproducción.", "Les sous-titres intégrés à la vidéo ou placés à côté s’affichent automatiquement. Le bouton Sous-titres permet de les changer pendant la lecture."],
    ["Altyazıları göster", "Show subtitles", "Untertitel anzeigen", "Mostrar subtítulos", "Afficher les sous-titres"],
    ["rustview açıkken çift tıklanan fotoğraf yeni pencere yerine açık pencerede gösterilir.", "While rustview is open, a double-clicked photo shows in its window instead of a new one.", "Ist rustview geöffnet, erscheint ein doppelt geklicktes Foto in dessen Fenster statt in einem neuen.", "Con rustview abierto, la foto en la que hagas doble clic se muestra en su ventana en lugar de en una nueva.", "Quand rustview est ouvert, une photo ouverte d’un double-clic s’affiche dans sa fenêtre au lieu d’une nouvelle."],
    ["Tek pencere", "Single window", "Einzelnes Fenster", "Una sola ventana", "Fenêtre unique"],
    ["rustview, Windows'un \"Birlikte aç\" listesinde ve varsayılan uygulamalar sayfasında yer almaz.", "rustview isn't in Windows' \"Open with\" list or on the Default apps page.", "rustview erscheint weder in der Windows-Liste „Öffnen mit“ noch auf der Seite „Standard-Apps“.", "rustview no aparece en la lista \"Abrir con\" de Windows ni en la página de aplicaciones predeterminadas.", "rustview n’apparaît ni dans la liste « Ouvrir avec » de Windows ni dans la page Applications par défaut."],
    ["rustview fotoğraf ve video türleri için Windows'a kayıtlı. Kapatınca kayıt silinir.", "rustview is registered with Windows for photo and video types. Turning this off removes the registration.", "rustview ist in Windows für Foto- und Videotypen registriert. Beim Ausschalten wird die Registrierung entfernt.", "rustview está registrado en Windows para los tipos de foto y vídeo. Al desactivarlo se elimina el registro.", "rustview est inscrit auprès de Windows pour les types photo et vidéo. Le désactiver supprime l’inscription."],
    ["Kayıt başka bir konumdaki rustview.exe'yi gösteriyor. Bu kopya için yeniden aç.", "The registration points to a rustview.exe in another location. Turn it on again for this copy.", "Die Registrierung verweist auf eine rustview.exe an einem anderen Ort. Für diese Kopie erneut einschalten.", "El registro apunta a un rustview.exe en otra ubicación. Vuelve a activarlo para esta copia.", "L’inscription pointe vers un rustview.exe situé ailleurs. Réactivez-la pour cette copie."],
    ["Varsayılan uygulama kaydı", "Default app registration", "Registrierung als Standard-App", "Registro como aplicación predeterminada", "Inscription comme application par défaut"],
    ["Kaydedildi.", "Registered.", "Registriert.", "Registrado.", "Inscrit."],
    ["Kayıt kaldırıldı.", "Registration removed.", "Registrierung entfernt.", "Registro eliminado.", "Inscription supprimée."],
    ["Windows uygulamaların kendini varsayılan yapmasına izin vermez: açılan Windows Ayarları'nda her türe tıklayıp rustview'i seç.", "Windows doesn't let apps make themselves the default: in the Windows Settings that open, click each type and choose rustview.", "Windows erlaubt Apps nicht, sich selbst als Standard festzulegen: In den geöffneten Windows-Einstellungen jeden Typ anklicken und rustview auswählen.", "Windows no permite que las aplicaciones se establezcan como predeterminadas: en la Configuración de Windows que se abre, haz clic en cada tipo y elige rustview.", "Windows ne permet pas aux applications de se définir par défaut\u{a0}: dans les Paramètres Windows qui s’ouvrent, cliquez sur chaque type et choisissez rustview."],
    ["Varsayılan uygulama yap", "Make it the default app", "Als Standard-App festlegen", "Establecer como predeterminada", "Définir par défaut"],
    ["Windows Ayarları", "Windows Settings", "Windows-Einstellungen", "Configuración de Windows", "Paramètres Windows"],
    ["Ana sayfada hangi türlerin rustview ile açıldığını gösterir; hepsi rustview'deyken kendiliğinden gizlenir.", "Shows on the home screen which types open with rustview; hides itself once they all do.", "Zeigt auf der Startseite, welche Typen mit rustview öffnen, und verschwindet, sobald es alle tun.", "Muestra en la pantalla de inicio qué tipos se abren con rustview; se oculta sola cuando lo hacen todos.", "Indique sur l’écran d’accueil quels types s’ouvrent avec rustview, et se masque quand c’est le cas de tous."],
    ["Hızlı kurulum kartı", "Quick setup card", "Karte „Schnelleinrichtung“", "Tarjeta de configuración rápida", "Carte de configuration rapide"],
    ["Günde en çok bir kez GitHub'daki son sürüme bakılır. Yenisi indirilir, doğrulanır ve bir sonraki açılışta kullanılır. Kapalıyken rustview kendiliğinden internete bağlanmaz.", "At most once a day rustview checks GitHub for the latest version. A newer one is downloaded, verified and used from the next start. When off, rustview never goes online by itself.", "Höchstens einmal täglich wird auf GitHub nach der neuesten Version gesucht. Eine neuere wird heruntergeladen, geprüft und beim nächsten Start verwendet. Wenn deaktiviert, geht rustview nie von selbst online.", "Como mucho una vez al día se busca la última versión en GitHub. Si hay una más nueva, se descarga, se verifica y se usa en el próximo inicio. Si está desactivado, rustview nunca se conecta a internet por sí solo.", "Au plus une fois par jour, rustview recherche la dernière version sur GitHub. Une version plus récente est téléchargée, vérifiée et utilisée au prochain démarrage. Désactivé, rustview ne se connecte jamais seul à Internet."],
    ["Güncellemeleri otomatik kur", "Install updates automatically", "Updates automatisch installieren", "Instalar actualizaciones automáticamente", "Installer les mises à jour automatiquement"],
    ["Denetleniyor…", "Checking…", "Wird geprüft…", "Comprobando…", "Vérification…"],
    ["Yeniden başlat", "Restart", "Neu starten", "Reiniciar", "Redémarrer"],
    ["Henüz denetlenmedi.", "Not checked yet.", "Noch nicht geprüft.", "Aún no se ha comprobado.", "Pas encore vérifié."],
    ["Sürüm {}", "Version {}", "Version {}", "Versión {}", "Version {}"],
    ["Şimdi denetle", "Check now", "Jetzt prüfen", "Comprobar ahora", "Vérifier maintenant"],
    ["Sürümler sayfası", "Releases page", "Versionsseite", "Página de versiones", "Page des versions"],
    ["\"{}\" için sonuçlar", "Results for \"{}\"", "Ergebnisse für „{}“", "Resultados de \"{}\"", "Résultats pour « {} »"],
    ["Eşleşen ayar yok. Başka bir sözcük dene.", "No matching settings. Try another word.", "Keine passenden Einstellungen. Anderen Begriff versuchen.", "Ninguna configuración coincide. Prueba con otra palabra.", "Aucun paramètre correspondant. Essayez un autre mot."],
    ["Ayarlar kaydedilemedi: {}", "Couldn't save settings: {}", "Einstellungen konnten nicht gespeichert werden: {}", "No se pudo guardar la configuración: {}", "Impossible d’enregistrer les paramètres\u{a0}: {}"],
    ["Dil / Language", "Language", "Sprache / Language", "Idioma / Language", "Langue / Language"],
    ["Sistem, Windows'un görüntü dilini izler.", "System follows the Windows display language.", "System folgt der Anzeigesprache von Windows.", "Sistema sigue el idioma para mostrar de Windows.", "Système suit la langue d’affichage de Windows."],
    // home.rs
    ["Fotoğraf ve video görüntüleyici", "Photo and video viewer", "Foto- und Videobetrachter", "Visor de fotos y vídeos", "Visionneuse de photos et de vidéos"],
    ["Aç", "Open", "Öffnen", "Abrir", "Ouvrir"],
    ["Fotoğraf ya da video aç (Ctrl+O)", "Open a photo or video (Ctrl+O)", "Foto oder Video öffnen (Strg+O)", "Abrir una foto o un vídeo (Ctrl+O)", "Ouvrir une photo ou une vidéo (Ctrl+O)"],
    ["Son açılanlar", "Recent", "Zuletzt geöffnet", "Recientes", "Récents"],
    ["Temizle", "Clear", "Leeren", "Borrar", "Effacer"],
    ["Listeyi sil (dosyalara dokunulmaz)", "Clear the list (the files stay)", "Liste leeren (die Dateien bleiben)", "Borrar la lista (los archivos no se tocan)", "Effacer la liste (les fichiers restent)"],
    ["Fotoğrafı ya da videoyu bu pencereye sürükleyip bırakarak da açabilirsin.", "You can also open a photo or video by dragging it onto this window.", "Fotos und Videos lassen sich auch öffnen, indem sie in dieses Fenster gezogen werden.", "También puedes abrir una foto o un vídeo arrastrándolo a esta ventana.", "Vous pouvez aussi ouvrir une photo ou une vidéo en la faisant glisser dans cette fenêtre."],
    ["Kayıt yapılamadı: {}", "Couldn't register: {}", "Registrierung fehlgeschlagen: {}", "No se pudo registrar: {}", "Échec de l’inscription\u{a0}: {}"],
    ["Hızlı kurulum", "Quick setup", "Schnelleinrichtung", "Configuración rápida", "Configuration rapide"],
    ["Kartı kapat (Ayarlar'dan yeniden açılır)", "Close the card (Settings bring it back)", "Karte schließen (in den Einstellungen wieder einblendbar)", "Cerrar la tarjeta (se recupera en Configuración)", "Fermer la carte (réactivable dans Paramètres)"],
    ["rustview'i fotoğraf ve videoların varsayılan uygulaması yap. Yeşil olanlar zaten rustview ile açılıyor.", "Make rustview the default app for photos and videos. The green ones already open with rustview.", "rustview als Standard-App für Fotos und Videos festlegen. Die grünen öffnen bereits mit rustview.", "Haz que rustview sea la aplicación predeterminada para fotos y vídeos. Los tipos en verde ya se abren con rustview.", "Faites de rustview l’application par défaut pour les photos et vidéos. Les types en vert s’ouvrent déjà avec rustview."],
    ["Varsayılan yap", "Make default", "Als Standard festlegen", "Establecer como predeterminada", "Définir par défaut"],
    ["Açılan sayfada her türe tıklayıp rustview'i seç.", "On the page that opens, click each type and choose rustview.", "Auf der geöffneten Seite jeden Typ anklicken und rustview auswählen.", "En la página que se abre, haz clic en cada tipo y elige rustview.", "Sur la page qui s’ouvre, cliquez sur chaque type et choisissez rustview."],
    ["İlk açılış: Windows varsayılan uygulamayı yalnızca senin seçmene izin verdiği için o sayfa kendiliğinden açıldı.", "First start: Windows only lets you choose the default app yourself, so that page opened by itself.", "Erster Start: Windows lässt die Standard-App nur von Hand festlegen, daher wurde diese Seite automatisch geöffnet.", "Primer inicio: Windows solo te deja elegir a ti la aplicación predeterminada, por eso esa página se abrió sola.", "Premier démarrage\u{a0}: Windows vous laisse seul choisir l’application par défaut, c’est pourquoi cette page s’est ouverte automatiquement."],
    // tools.rs and edit.rs: the edit panel
    ["Kırp", "Crop", "Zuschneiden", "Recortar", "Rogner"],
    ["İyileştir", "Adjust", "Anpassen", "Ajustar", "Ajuster"],
    ["Filtreler", "Filters", "Filter", "Filtros", "Filtres"],
    ["Bulanık", "Blur", "Unschärfe", "Desenfoque", "Flou"],
    ["Ekle", "Add", "Einfügen", "Agregar", "Ajouter"],
    ["Yoğunluk", "Intensity", "Intensität", "Intensidad", "Intensité"],
    ["Uygula", "Apply", "Anwenden", "Aplicar", "Appliquer"],
    ["Önce fotoğrafın üzerinde sürükleyerek bir alan seç", "First select an area by dragging on the photo", "Zuerst auf dem Foto einen Bereich aufziehen", "Primero arrastra sobre la foto para seleccionar un área", "Sélectionnez d’abord une zone en faisant glisser sur la photo"],
    ["Işık", "Light", "Licht", "Luz", "Lumière"],
    ["Parlaklık", "Brightness", "Helligkeit", "Brillo", "Luminosité"],
    ["Pozlama", "Exposure", "Belichtung", "Exposición", "Exposition"],
    ["Karşıtlık", "Contrast", "Kontrast", "Contraste", "Contraste"],
    ["Parlak alanlar", "Highlights", "Lichter", "Luces", "Hautes lumières"],
    ["Gölgeler", "Shadows", "Tiefen", "Sombras", "Ombres"],
    ["Vinyet", "Vignette", "Vignette", "Viñeta", "Vignette"],
    ["Renk", "Color", "Farbe", "Color", "Couleur"],
    ["Doygunluk", "Saturation", "Sättigung", "Saturación", "Saturation"],
    ["Sıcaklık", "Warmth", "Wärme", "Calidez", "Chaleur"],
    ["Ton", "Tint", "Tönung", "Matiz", "Teinte"],
    ["Ayrıntı", "Detail", "Details", "Detalle", "Détail"],
    ["Keskinlik", "Sharpness", "Schärfe", "Nitidez", "Netteté"],
    ["Çift tıklamak sürgüyü sıfırlar.", "Double-click a slider to reset it.", "Doppelklick setzt einen Regler zurück.", "Haz doble clic en un control deslizante para restablecerlo.", "Double-cliquez sur un curseur pour le réinitialiser."],
    ["Sıfırla", "Reset", "Zurücksetzen", "Restablecer", "Réinitialiser"],
    ["Bulanıklaştır", "Blur", "Weichzeichnen", "Desenfocar", "Flouter"],
    ["Alan seçersen yalnızca orası, seçmezsen fotoğrafın tümü bulanıklaşır.", "With an area selected only that part is blurred, otherwise the whole photo.", "Mit einer Auswahl wird nur dieser Bereich weichgezeichnet, sonst das ganze Foto.", "Si seleccionas un área, solo se desenfoca esa parte; si no, toda la foto.", "Avec une zone sélectionnée, seule celle-ci est floutée, sinon toute la photo."],
    ["Güç", "Strength", "Stärke", "Intensidad", "Intensité"],
    ["Seçimi bulanıklaştır", "Blur selection", "Auswahl weichzeichnen", "Desenfocar la selección", "Flouter la sélection"],
    ["Tümünü bulanıklaştır", "Blur whole photo", "Ganzes Foto weichzeichnen", "Desenfocar toda la foto", "Flouter toute la photo"],
    ["Mozaik", "Mosaic", "Mosaik", "Mosaico", "Mosaïque"],
    ["Plaka ya da yüz gibi seçili alanı karelere böler.", "Splits the selected area, such as a license plate or a face, into squares.", "Zerlegt den ausgewählten Bereich, etwa ein Kennzeichen oder ein Gesicht, in Quadrate.", "Divide en cuadrados el área seleccionada, como una matrícula o una cara.", "Divise la zone sélectionnée, comme une plaque ou un visage, en carrés."],
    ["Kare boyu", "Block size", "Blockgröße", "Tamaño del bloque", "Taille des blocs"],
    ["Seçimi mozaikle", "Pixelate selection", "Auswahl verpixeln", "Pixelar la selección", "Pixéliser la sélection"],
    ["Yazı", "Text", "Text", "Texto", "Texte"],
    ["Önce eklenecek yeri seç. Yazının boyu seçtiğin alanın yüksekliği kadar olur ve eklemeden önce fotoğrafta görünür.", "First select where it goes. The text is as tall as the selection and shows on the photo before you add it.", "Zuerst die Stelle auswählen. Der Text wird so hoch wie die Auswahl und erscheint schon vor dem Einfügen auf dem Foto.", "Primero selecciona dónde va. El texto mide lo mismo que el alto de la selección y se ve en la foto antes de agregarlo.", "Sélectionnez d’abord l’emplacement. Le texte prend la hauteur de la sélection et s’affiche sur la photo avant d’être ajouté."],
    ["Yazı rengi", "Text color", "Textfarbe", "Color del texto", "Couleur du texte"],
    ["Yazıyı ekle", "Add text", "Text einfügen", "Agregar texto", "Ajouter le texte"],
    ["Segoe UI yazı tipi bulunamadı", "Couldn't find the Segoe UI font", "Schriftart Segoe UI nicht gefunden", "No se encontró la fuente Segoe UI", "Police Segoe UI introuvable"],
    ["Seçili alana sığacak biçimde, oranı bozulmadan eklenir.", "Added to fit the selection, keeping its proportions.", "Wird passend zur Auswahl eingefügt, ohne verzerrt zu werden.", "Se agrega ajustada a la selección, sin deformarse.", "Ajoutée à la taille de la sélection, sans déformation."],
    ["Resim ekle", "Add image", "Bild einfügen", "Agregar imagen", "Ajouter une image"],
    ["Açılamadı: {}", "Couldn't open: {}", "Öffnen fehlgeschlagen: {}", "No se pudo abrir: {}", "Impossible d’ouvrir\u{a0}: {}"],
    ["Canlı", "Vivid", "Lebhaft", "Vívido", "Éclatant"],
    ["Sıcak", "Warm", "Warm", "Cálido", "Chaud"],
    ["Soğuk", "Cool", "Kühl", "Frío", "Froid"],
    ["Siyah Beyaz", "Black & white", "Schwarzweiß", "Blanco y negro", "Noir et blanc"],
    ["Sepya", "Sepia", "Sepia", "Sepia", "Sépia"],
    ["Soluk", "Faded", "Verblasst", "Desvaído", "Délavé"],
    ["Dramatik", "Dramatic", "Dramatisch", "Dramático", "Dramatique"],
    ["Mat", "Matte", "Matt", "Mate", "Mat"],
    ["Altın", "Golden", "Golden", "Dorado", "Doré"],
    ["Kırp ve düzleştir", "Crop and straighten", "Zuschneiden und begradigen", "Recortar y enderezar", "Rogner et redresser"],
    ["Köşelerden ya da kenarlardan sürükleyerek kırp. Sağ tuşla sürüklemek fotoğrafı kaydırır, Esc seçimi bırakır.", "Drag the corners or edges to crop. Dragging with the right button moves the photo, Esc clears the selection.", "Zum Zuschneiden Ecken oder Kanten ziehen. Ziehen mit der rechten Maustaste verschiebt das Foto, Esc hebt die Auswahl auf.", "Arrastra las esquinas o los bordes para recortar. Arrastrar con el botón derecho mueve la foto y Esc quita la selección.", "Faites glisser les coins ou les bords pour rogner. Glisser avec le bouton droit déplace la photo, Échap annule la sélection."],
    ["Düzleştir", "Straighten", "Begradigen", "Enderezar", "Redresser"],
    ["En boy oranı", "Aspect ratio", "Seitenverhältnis", "Relación de aspecto", "Proportions"],
    ["Döndür ve çevir", "Rotate and flip", "Drehen und spiegeln", "Girar y voltear", "Pivoter et retourner"],
    ["Sola döndür", "Rotate left", "Links drehen", "Girar a la izq.", "Pivoter à gauche"],
    ["Yatay çevir", "Flip horizontal", "Horiz. spiegeln", "Voltear horiz.", "Retourner horiz."],
    ["Dikey çevir", "Flip vertical", "Vert. spiegeln", "Voltear vert.", "Retourner vert."],
    ["Yeniden boyutlandır", "Resize", "Größe ändern", "Cambiar tamaño", "Redimensionner"],
    ["Yüzde", "Percent", "Prozent", "Porcentaje", "Pourcentage"],
    ["En boy oranını koru", "Keep aspect ratio", "Seitenverhältnis beibehalten", "Mantener la relación de aspecto", "Conserver les proportions"],
    ["Oranı koru", "Keep ratio", "Proportional", "Proporción", "Proportions"],
    ["Boyutlandır", "Resize", "Größe ändern", "Cambiar tamaño", "Redimensionner"],
    // menu.rs: the info panel and the right-click menu
    ["Bilgi (I)", "Info (I)", "Info (I)", "Información (I)", "Informations (I)"],
    ["Bilgi", "Info", "Info", "Información", "Informations"],
    ["Dosya", "File", "Datei", "Archivo", "Fichier"],
    ["Ad", "Name", "Name", "Nombre", "Nom"],
    ["Klasör", "Folder", "Ordner", "Carpeta", "Dossier"],
    ["Dosya boyutu", "File size", "Dateigröße", "Tamaño del archivo", "Taille du fichier"],
    ["Ölçüler", "Dimensions", "Abmessungen", "Dimensiones", "Dimensions"],
    ["Değiştirilme tarihi", "Date modified", "Änderungsdatum", "Fecha de modificación", "Date de modification"],
    ["Bu dosyada kamera bilgisi yok.", "This file has no camera information.", "Diese Datei enthält keine Kamerainformationen.", "Este archivo no tiene información de la cámara.", "Ce fichier ne contient aucune information d’appareil photo."],
    ["Bu dosya türünün kamera bilgisi okunamıyor.", "Camera information can't be read from this file type.", "Kamerainformationen können bei diesem Dateityp nicht gelesen werden.", "No se puede leer la información de la cámara de este tipo de archivo.", "Les informations d’appareil photo de ce type de fichier ne peuvent pas être lues."],
    ["Patladı", "Fired", "Ausgelöst", "Disparado", "Déclenché"],
    ["Patlamadı", "Did not fire", "Nicht ausgelöst", "No disparado", "Non déclenché"],
    ["Çekim tarihi", "Date taken", "Aufnahmedatum", "Fecha de captura", "Date de prise de vue"],
    ["Kamera", "Camera", "Kamera", "Cámara", "Appareil photo"],
    ["Objektif", "Lens", "Objektiv", "Objetivo", "Objectif"],
    ["Pozlama süresi", "Exposure time", "Belichtungszeit", "Tiempo de exposición", "Temps d’exposition"],
    ["Diyafram", "Aperture", "Blende", "Apertura", "Ouverture"],
    ["Odak uzaklığı", "Focal length", "Brennweite", "Distancia focal", "Focale"],
    ["Flaş", "Flash", "Blitz", "Flash", "Flash"],
    ["Çekildiği yer", "Location", "Aufnahmeort", "Ubicación", "Lieu de prise de vue"],
    ["Enlem, boylam", "Latitude, longitude", "Breite, Länge", "Latitud, longitud", "Latitude, longitude"],
    ["Kopyala", "Copy", "Kopieren", "Copiar", "Copier"],
    ["Yolu kopyala", "Copy path", "Pfad kopieren", "Copiar ruta", "Copier le chemin d’accès"],
    ["Klasörde göster", "Show in folder", "Im Ordner anzeigen", "Mostrar en la carpeta", "Afficher dans le dossier"],
    ["Duvar kâğıdı yap", "Set as desktop background", "Als Desktophintergrund festlegen", "Establecer como fondo de escritorio", "Définir comme arrière-plan du Bureau"],
    ["Duvar kâğıdı ayarlandı", "Desktop background set", "Desktophintergrund festgelegt", "Fondo de escritorio establecido", "Arrière-plan du Bureau défini"],
    ["Duvar kâğıdı ayarlanamadı: {}", "Couldn't set the desktop background: {}", "Desktophintergrund konnte nicht festgelegt werden: {}", "No se pudo establecer el fondo de escritorio: {}", "Impossible de définir l’arrière-plan du Bureau\u{a0}: {}"],
    ["bu boyut çok büyük","this size is too large", "diese Größe ist zu groß", "este tamaño es demasiado grande", "cette taille est trop grande"],
    // video.rs
    ["dosya bulunamadı, bozuk ya da okunamıyor", "the file is missing, damaged or unreadable", "die Datei fehlt, ist beschädigt oder nicht lesbar", "el archivo no existe, está dañado o no se puede leer", "le fichier est introuvable, endommagé ou illisible"],
    ["dosyada oynatılacak görüntü ya da ses yok", "the file has no picture or sound to play", "die Datei enthält kein abspielbares Bild oder Audio", "el archivo no tiene imagen ni sonido que reproducir", "le fichier ne contient ni image ni son à lire"],
    ["bu dosya biçimi tanınmadı", "this file format wasn't recognized", "dieses Dateiformat wurde nicht erkannt", "no se reconoce este formato de archivo", "ce format de fichier n’est pas reconnu"],
    ["Video açılamadı: {}", "Couldn't open the video: {}", "Video konnte nicht geöffnet werden: {}", "No se pudo abrir el vídeo: {}", "Impossible d’ouvrir la vidéo\u{a0}: {}"],
    ["Kare kaydedilemedi: {}", "Couldn't save the frame: {}", "Bild konnte nicht gespeichert werden: {}", "No se pudo guardar el fotograma: {}", "Impossible d’enregistrer l’image\u{a0}: {}"],
    ["Parça {}", "Track {}", "Spur {}", "Pista {}", "Piste {}"],
    ["Duraklat (Boşluk)", "Pause (Space)", "Pause (Leertaste)", "Pausar (Espacio)", "Pause (Espace)"],
    ["Oynat (Boşluk)", "Play (Space)", "Wiedergabe (Leertaste)", "Reproducir (Espacio)", "Lecture (Espace)"],
    ["Kaldığın yerden devam ediliyor: {}", "Resuming at {}", "Fortsetzen bei {}", "Reanudando en {}", "Reprise à {}"],
    ["Kalan süreyi göster", "Show time remaining", "Restzeit anzeigen", "Mostrar tiempo restante", "Afficher le temps restant"],
    ["Toplam süreyi göster", "Show total length", "Gesamtdauer anzeigen", "Mostrar duración total", "Afficher la durée totale"],
    ["Klasörde başka fotoğraf ya da video yok", "No other photos or videos in this folder", "Keine weiteren Fotos oder Videos in diesem Ordner", "No hay más fotos ni vídeos en esta carpeta", "Aucune autre photo ou vidéo dans ce dossier"],
    ["10 sn geri (J)", "Back 10 s (J)", "10 Sek. zurück (J)", "Retroceder 10 s (J)", "Reculer de 10\u{a0}s (J)"],
    ["Önceki dosya (PageUp)", "Previous file (Page Up)", "Vorherige Datei (Bild auf)", "Archivo anterior (RePág)", "Fichier précédent (Pg préc)"],
    ["30 sn ileri (L)", "Forward 30 s (L)", "30 Sek. vor (L)", "Avanzar 30 s (L)", "Avancer de 30\u{a0}s (L)"],
    ["Sonraki dosya (PageDown)", "Next file (Page Down)", "Nächste Datei (Bild ab)", "Archivo siguiente (AvPág)", "Fichier suivant (Pg suiv)"],
    ["Tekrarı kapat", "Turn off repeat", "Wiederholung aus", "Desactivar repetición", "Désactiver la répétition"],
    ["Tekrarla", "Repeat", "Wiederholen", "Repetir", "Répéter"],
    ["Diğer", "More", "Mehr", "Más", "Plus"],
    ["Kareyi kaydet", "Save frame", "Bild speichern", "Guardar fotograma", "Enregistrer l’image"],
    ["Videoyu döndür", "Rotate video", "Video drehen", "Girar vídeo", "Faire pivoter la vidéo"],
    ["Delete", "Delete", "Entf", "Supr", "Suppr"],
    ["Tam ekrandan çık (F)", "Exit full screen (F)", "Vollbild beenden (F)", "Salir de pantalla completa (F)", "Quitter le plein écran (F)"],
    ["Tam ekran (F)", "Full screen (F)", "Vollbild (F)", "Pantalla completa (F)", "Plein écran (F)"],
    ["Oynatma hızı ([ ve ])", "Playback speed ([ and ])", "Wiedergabegeschwindigkeit ([ und ])", "Velocidad de reproducción ([ y ])", "Vitesse de lecture ([ et ])"],
    ["Altyazı", "Subtitles", "Untertitel", "Subtítulos", "Sous-titres"],
    ["Ses parçası", "Audio track", "Audiospur", "Pista de audio", "Piste audio"],
    ["Kapalı", "Off", "Aus", "Desactivados", "Désactivés"],
    ["Dosyadan ekle…", "Add from file…", "Aus Datei hinzufügen…", "Agregar desde archivo…", "Ajouter depuis un fichier…"],
    ["Konum", "Position", "Position", "Posición", "Position"],
    ["Sesi aç (M)", "Unmute (M)", "Ton ein (M)", "Activar sonido (M)", "Activer le son (M)"],
    ["Sesi kapat (M)", "Mute (M)", "Stummschalten (M)", "Silenciar (M)", "Couper le son (M)"],
    ["Ses düzeyi", "Volume", "Lautstärke", "Volumen", "Volume"],
    ["Bu video açılamadı", "Couldn't open this video", "Dieses Video konnte nicht geöffnet werden", "No se pudo abrir este vídeo", "Impossible d’ouvrir cette vidéo"],
    ["{}. Oklarla başka bir dosyaya geçebilir ya da yenisini açabilirsin.", "{}. Use the arrow keys to go to another file, or open a new one.", "{}. Mit den Pfeiltasten zu einer anderen Datei wechseln oder eine neue öffnen.", "{}. Usa las flechas para ir a otro archivo o abre uno nuevo.", "{}. Utilisez les flèches pour passer à un autre fichier ou ouvrez-en un nouveau."],
    ["Video oynatılamıyor: libmpv-2.dll yüklenemedi. Fotoğraflar çalışmaya devam eder.", "Videos can't play: libmpv-2.dll couldn't be loaded. Photos still work.", "Videos können nicht abgespielt werden: libmpv-2.dll konnte nicht geladen werden. Fotos funktionieren weiterhin.", "No se pueden reproducir vídeos: no se pudo cargar libmpv-2.dll. Las fotos siguen funcionando.", "Impossible de lire les vidéos\u{a0}: libmpv-2.dll n’a pas pu être chargée. Les photos fonctionnent toujours."],
    ["video karesi", "video frame", "Videobild", "fotograma de vídeo", "image vidéo"],
    ["Kare kaydedildi: {}", "Frame saved: {}", "Bild gespeichert: {}", "Fotograma guardado: {}", "Image enregistrée\u{a0}: {}"],
    ["OpenGL yok", "No OpenGL", "Kein OpenGL", "No hay OpenGL", "OpenGL indisponible"],
    // video.rs: the lossless cut
    ["Başlangıcı işaretle", "Mark start", "Anfang markieren", "Marcar inicio", "Marquer le début"],
    ["Bitişi işaretle", "Mark end", "Ende markieren", "Marcar el final", "Marquer la fin"],
    ["Kesiti kaydet", "Save clip", "Ausschnitt speichern", "Guardar fragmento", "Enregistrer l’extrait"],
    ["Kesiti iptal et", "Cancel saving clip", "Speichern abbrechen", "Cancelar guardado", "Annuler l’enregistrement"],
    ["İşaretleri temizle", "Clear marks", "Markierungen entfernen", "Borrar marcas", "Effacer les marques"],
    ["Başlangıç: {}", "Start: {}", "Anfang: {}", "Inicio: {}", "Début\u{a0}: {}"],
    ["Bitiş: {}", "End: {}", "Ende: {}", "Fin: {}", "Fin\u{a0}: {}"],
    ["Önce başlangıcı ve bitişi işaretle (I, O)", "Mark the start and end first (I, O)", "Zuerst Anfang und Ende markieren (I, O)", "Marca primero el inicio y el final (I, O)", "Marquez d’abord le début et la fin (I, O)"],
    ["Kesit hazırlanıyor… %{}", "Preparing clip… {}%", "Ausschnitt wird vorbereitet… {}\u{a0}%", "Preparando fragmento… {}%", "Préparation de l’extrait… {}\u{a0}%"],
    ["Kesit yazılıyor…", "Writing clip…", "Ausschnitt wird geschrieben…", "Escribiendo fragmento…", "Écriture de l’extrait…"],
    ["Kesit kaydedildi: {}. Yeniden kodlanmadığı için önceki anahtar kareden başlar, birkaç saniye uzun olabilir.", "Clip saved: {}. As it isn't re-encoded, it starts at the previous keyframe and may be a few seconds longer.", "Ausschnitt gespeichert: {}. Da er nicht neu kodiert wird, beginnt er beim vorherigen Schlüsselbild und kann einige Sekunden länger sein.", "Fragmento guardado: {}. Como no se vuelve a codificar, empieza en el fotograma clave anterior y puede durar unos segundos más.", "Extrait enregistré\u{a0}: {}. Comme il n’est pas réencodé, il commence à l’image clé précédente et peut durer quelques secondes de plus."],
    ["Kesit kaydedilemedi: {}", "Couldn't save the clip: {}", "Ausschnitt konnte nicht gespeichert werden: {}", "No se pudo guardar el fragmento: {}", "Impossible d’enregistrer l’extrait\u{a0}: {}"],
    ["Kesit iptal edildi", "Clip cancelled", "Speichern des Ausschnitts abgebrochen", "Guardado del fragmento cancelado", "Enregistrement de l’extrait annulé"],
    ["video okunamadı", "the video couldn't be read", "das Video konnte nicht gelesen werden", "no se pudo leer el vídeo", "la vidéo n’a pas pu être lue"],
    ["diskte yeterli yer yok ({} gerekli)", "not enough disk space ({} needed)", "nicht genug Speicherplatz ({} benötigt)", "no hay suficiente espacio en disco (se necesitan {})", "espace disque insuffisant ({} nécessaires)"],
    ["yazılan dosya eksik", "the written file is incomplete", "die geschriebene Datei ist unvollständig", "el archivo escrito está incompleto", "le fichier écrit est incomplet"],
    // tray.rs
    ["Çıkış", "Exit", "Beenden", "Salir", "Quitter"],
    // update.rs: the last check, as the settings page shows it
    ["Son denetim {}: güncel.", "Last checked {}: up to date.", "Zuletzt geprüft {}: aktuell.", "Última comprobación {}: actualizado.", "Dernière vérification {}\u{a0}: à jour."],
    ["Son denetim {}: {} kuruldu, bir sonraki açılışta kullanılacak.", "Last checked {}: {} installed, used from the next start.", "Zuletzt geprüft {}: {} installiert, wird beim nächsten Start verwendet.", "Última comprobación {}: {} instalada; se usará en el próximo inicio.", "Dernière vérification {}\u{a0}: version {} installée, utilisée au prochain démarrage."],
    ["Son denetim {}: {} çıktı; bu klasöre yazılamadığı için kendiliğinden kurulamıyor.", "Last checked {}: {} is out, but can't install itself because this folder isn't writable.", "Zuletzt geprüft {}: {} ist erschienen, kann sich aber nicht selbst installieren, da dieser Ordner schreibgeschützt ist.", "Última comprobación {}: ya está disponible la {}, pero no puede instalarse sola porque no se puede escribir en esta carpeta.", "Dernière vérification {}\u{a0}: la version {} est disponible, mais ne peut pas s’installer seule car ce dossier est protégé en écriture."],
    ["Son denetim {}: denetlenemedi, yarın yeniden denenecek.", "Last checked {}: the check failed, will try again tomorrow.", "Zuletzt geprüft {}: Prüfung fehlgeschlagen, morgen erneuter Versuch.", "Última comprobación {}: no se pudo comprobar; se volverá a intentar mañana.", "Dernière vérification {}\u{a0}: échec, nouvel essai demain."],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_is_complete_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for row in ROWS {
            assert!(seen.insert(row[0]), "duplicate key {:?}", row[0]);
            for (l, cell) in row.iter().enumerate() {
                assert!(!cell.trim().is_empty(), "{:?} has no {:?} text", row[0], ALL[l]);
                assert_eq!(cell.matches("{}").count(), row[0].matches("{}").count(), "{:?} in {:?}: placeholders", row[0], ALL[l]);
                // Only `{}` placeholders: a named one would be shown as is.
                assert_eq!(cell.matches('{').count(), cell.matches("{}").count(), "{cell:?}");
            }
        }
    }

    #[test]
    fn lookup_falls_back_and_fills() {
        set(Some(Lang::De));
        assert_eq!(t("Kaydet"), "Speichern");
        assert_eq!(t("not a key"), "not a key");
        assert_eq!(t!("Silinemedi: {}", "x"), "Löschen fehlgeschlagen: x");
        assert_eq!(percent(), ("", "\u{a0}%"));
        set(Some(Lang::Tr));
        assert_eq!(t("Kaydet"), "Kaydet");
        assert_eq!(t!("\"{}\" açılamadı: {}", "a.jpg", "dosya bozuk"), "\"a.jpg\" açılamadı: dosya bozuk");
        assert_eq!(fill("{} / {}", &[&1]), "1 / ");
        set(None);
        assert_eq!(current(), Lang::Tr, "tests never follow Windows");
    }

    #[test]
    fn system_language_maps() {
        // tr-TR, de-DE, de-AT, es-ES, es-MX, fr-FR, fr-CA, en-US, en-GB, ja-JP, pt-BR.
        let cases = [(0x041F, Lang::Tr), (0x0407, Lang::De), (0x0C07, Lang::De), (0x0C0A, Lang::Es), (0x080A, Lang::Es), (0x040C, Lang::Fr), (0x0C0C, Lang::Fr)];
        for (id, want) in cases.into_iter().chain([(0x0409, Lang::En), (0x0809, Lang::En), (0x0411, Lang::En), (0x0416, Lang::En)]) {
            assert_eq!(from_langid(id), want, "{id:#06x}");
        }
        assert!(ALL.iter().enumerate().all(|(i, l)| *l as usize == i));
    }

    #[test]
    fn failures_are_told_apart_in_every_language() {
        for l in ALL {
            set(Some(l));
            assert!(failed(&t!("Kaydedilemedi: {}", "Erişim engellendi")) && failed(&t!("\"{}\" açılamadı: {}", "a b.jpg", "x")), "{l:?}");
            assert!(failed(t("Segoe UI yazı tipi bulunamadı")) && failed(&t!("Video açılamadı: {}", "x")), "{l:?}");
            for ok in [t("Panoya kopyalandı").to_owned(), t!("Kaydedildi: {}", "C:\\a.png"), t!("Kare kaydedildi: {}", "a.png"), t("Güncelleme hazır, bir sonraki açılışta kullanılacak").to_owned()] {
                assert!(!failed(&ok), "{l:?}: {ok}");
            }
        }
        set(None);
    }

    #[test]
    fn the_ui_font_has_every_letter() {
        use ab_glyph::Font;
        let Ok(bytes) = std::fs::read(crate::theme::font_file("SegUIVar.ttf")) else { return };
        let font = ab_glyph::FontRef::try_from_slice(&bytes).unwrap();
        for c in ROWS.iter().flatten().flat_map(|s| s.chars()).filter(|c| *c != '\n') {
            assert!(font.glyph_id(c).0 != 0, "{c:?} U+{:04X}", c as u32);
        }
    }

    /// String literals of a Rust source, each with the code before it; comments skipped, char literals and
    /// lifetimes told apart, escapes decoded.
    fn literals(src: &str) -> Vec<(String, String)> {
        let c: Vec<char> = src.chars().collect();
        let (mut out, mut code, mut i) = (Vec::new(), String::new(), 0);
        let ident = |i: usize| i.checked_sub(1).and_then(|p| c.get(p)).is_some_and(|p| p.is_alphanumeric() || *p == '_');
        // The last few characters are all `is_key` looks at.
        let tail = |code: &str| code[code.char_indices().rev().nth(15).map_or(0, |(i, _)| i)..].to_owned();
        while i < c.len() {
            match c[i] {
                '/' if c.get(i + 1) == Some(&'/') => {
                    while i < c.len() && c[i] != '\n' {
                        i += 1;
                    }
                }
                '\'' if c.get(i + 1) == Some(&'\\') => {
                    i += 3;
                    while c[i] != '\'' {
                        i += 1;
                    }
                    i += 1;
                }
                '\'' if c.get(i + 2) == Some(&'\'') => i += 3,
                'r' if matches!(c.get(i + 1), Some('"' | '#')) && !ident(i) => {
                    let hashes = c[i + 1..].iter().take_while(|h| **h == '#').count();
                    let start = i + 2 + hashes;
                    let end = (start..).find(|&j| c[j] == '"' && c[j + 1..].iter().take(hashes).all(|h| *h == '#')).unwrap();
                    out.push((c[start..end].iter().collect(), tail(&code)));
                    code.push('"');
                    i = end + 1 + hashes;
                }
                '"' => {
                    let mut s = String::new();
                    i += 1;
                    while c[i] != '"' {
                        if c[i] == '\\' {
                            i += 1;
                            match c[i] {
                                'n' => s.push('\n'),
                                't' => s.push('\t'),
                                '0' => s.push('\0'),
                                'u' => {
                                    let end = (i..).find(|&j| c[j] == '}').unwrap();
                                    let hex: String = c[i + 2..end].iter().collect();
                                    s.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
                                    i = end;
                                }
                                '\n' => {
                                    while c[i + 1].is_whitespace() {
                                        i += 1;
                                    }
                                }
                                other => s.push(other),
                            }
                        } else {
                            s.push(c[i]);
                        }
                        i += 1;
                    }
                    i += 1;
                    out.push((s, tail(&code)));
                    code.push('"');
                }
                ch => {
                    code.push(ch);
                    i += 1;
                }
            }
        }
        out
    }

    /// The literal is the first argument of `t(`, `t!(` or `k(` (also as `lang::t(`).
    fn is_key(before: &str) -> bool {
        let Some(head) = before.trim_end().strip_suffix('(') else { return false };
        let head = head.strip_suffix('!').unwrap_or(head);
        let name_start = head.len().saturating_sub(1);
        (head.ends_with('t') || head.ends_with('k')) && !head[..name_start].ends_with(|p: char| p.is_alphanumeric() || p == '_')
    }

    /// Every Turkish text in `src\` outside this file, comments and tests goes through `t`/`t!`/`k`, and every key
    /// used that way is in `ROWS` (and every row is used).
    #[test]
    fn every_ui_text_is_translated() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut keys, mut leftovers) = (std::collections::HashSet::new(), Vec::new());
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            // This file holds the translations; snapshots.rs is a test module.
            if !name.ends_with(".rs") || name == "lang.rs" || name == "snapshots.rs" {
                continue;
            }
            let src = std::fs::read_to_string(entry.path()).unwrap().replace("\r\n", "\n");
            let code = src.split("\n#[cfg(test)]\nmod tests").next().unwrap();
            for (value, before) in literals(code) {
                if is_key(&before) {
                    keys.insert(value);
                } else if value.contains(['ç', 'ğ', 'ı', 'İ', 'ö', 'ş', 'ü', 'Ç', 'Ğ', 'Ö', 'Ş', 'Ü']) {
                    leftovers.push(format!("{name}: {value:?}"));
                }
            }
        }
        assert!(leftovers.is_empty(), "Turkish text not going through t(): {leftovers:#?}");
        let rows: std::collections::HashSet<String> = ROWS.iter().map(|r| r[0].to_owned()).collect();
        let mut missing: Vec<_> = keys.difference(&rows).collect();
        let mut unused: Vec<_> = rows.difference(&keys).collect();
        (missing.sort(), unused.sort());
        assert!(missing.is_empty(), "keys without a row: {missing:#?}");
        assert!(unused.is_empty(), "rows no code uses: {unused:#?}");
    }

    #[test]
    fn the_scanner_reads_rust() {
        let src = "let a = t(\"Aç\"); // \"yorum ı\"\nlet b = '\"'; let c: &'static str = r#\"ham \"ş\"\"#; x.split(\"{}\"); y(\"İ\\\"\\u{e9}\");";
        let found: Vec<_> = literals(src).into_iter().map(|(v, b)| (v, is_key(&b))).collect();
        let want = [("Aç", true), ("ham \"ş\"", false), ("{}", false), ("İ\"é", false)].map(|(v, k)| (v.to_owned(), k));
        assert_eq!(found, want);
    }
}
