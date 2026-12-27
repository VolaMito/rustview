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
    Pt,
    Ru,
    Zh,
    Ja,
    Ko,
}

pub const ALL: [Lang; 10] = [Lang::Tr, Lang::En, Lang::De, Lang::Es, Lang::Fr, Lang::Pt, Lang::Ru, Lang::Zh, Lang::Ja, Lang::Ko];

impl Lang {
    /// In its own language, as the language menu lists it.
    pub fn name(self) -> &'static str {
        ["Türkçe", "English", "Deutsch", "Español", "Français", "Português (Brasil)", "Русский", "简体中文", "日本語", "한국어"][self as usize]
    }
    /// The settings file's value.
    pub fn code(self) -> &'static str {
        ["tr", "en", "de", "es", "fr", "pt", "ru", "zh", "ja", "ko"][self as usize]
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

/// Windows' display language (a LANGID, its low 10 bits the primary language) to ours; English for any
/// other, and for Traditional Chinese (Taiwan, Hong Kong, Macao), which is not the Chinese here.
pub fn from_langid(id: u16) -> Lang {
    match id & 0x3FF {
        0x1F => Lang::Tr,
        0x07 => Lang::De,
        0x0A => Lang::Es,
        0x0C => Lang::Fr,
        0x16 => Lang::Pt,
        0x19 => Lang::Ru,
        0x04 if matches!(id, 0x0804 | 0x1004) => Lang::Zh,
        0x11 => Lang::Ja,
        0x12 => Lang::Ko,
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

/// What goes before and after a percentage: Turkish writes %58, German, French and Russian 58 %, the others 58%.
pub fn percent() -> (&'static str, &'static str) {
    match current() {
        Lang::Tr => ("%", ""),
        Lang::De | Lang::Fr | Lang::Ru => ("", "\u{a0}%"),
        _ => ("", "%"),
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

/// Turkish, English, German, Spanish, French, Brazilian Portuguese, Russian, Simplified Chinese, Japanese, Korean (`ALL`'s
/// order). The `{}`s are filled in order, so every language keeps the order of the key. French puts a no-break space (U+00A0) before : ? ! and inside « ».
#[rustfmt::skip]
const ROWS: &[[&str; 10]] = &[
    // main.rs: crop ratios, errors, dialogs, the bars
    ["Serbest", "Free", "Frei", "Libre", "Libre", "Livre", "Свободно", "自由", "自由", "자유"],
    ["Orijinal", "Original", "Original", "Original", "Original", "Original", "Исходное", "原始", "元の比率", "원본"],
    ["Kare", "Square", "Quadrat", "Cuadrado", "Carré", "Quadrado", "Квадрат", "正方形", "正方形", "정사각형"],
    ["çözücü hata verdi", "decoder error", "Decoderfehler", "error del descodificador", "erreur du décodeur", "erro do decodificador", "ошибка декодера", "解码器出错", "デコーダーのエラー", "디코더 오류"],
    ["bu dosya türü desteklenmiyor", "this file type isn't supported", "dieser Dateityp wird nicht unterstützt", "este tipo de archivo no es compatible", "ce type de fichier n’est pas pris en charge", "este tipo de arquivo não é compatível", "этот тип файлов не поддерживается", "不支持此文件类型", "このファイル形式には対応していません", "지원되지 않는 파일 형식입니다"],
    ["fotoğraf açılamayacak kadar büyük", "the photo is too large to open", "das Foto ist zu groß zum Öffnen", "la foto es demasiado grande para abrirla", "la photo est trop grande pour être ouverte", "a foto é grande demais para abrir", "фото слишком большое, его не открыть", "照片太大，无法打开", "写真が大きすぎて開けません", "사진이 너무 커서 열 수 없습니다"],
    ["dosya bozuk ya da eksik", "the file is damaged or incomplete", "die Datei ist beschädigt oder unvollständig", "el archivo está dañado o incompleto", "le fichier est endommagé ou incomplet", "o arquivo está danificado ou incompleto", "файл повреждён или неполон", "文件已损坏或不完整", "ファイルが破損しているか不完全です", "파일이 손상되었거나 불완전합니다"],
    ["Windows'a Microsoft Store'dan \"HEIF Image Extensions\" ve \"HEVC Video Extensions\" kurulmalı", "Windows needs the \"HEIF Image Extensions\" and \"HEVC Video Extensions\" from the Microsoft Store", "Windows braucht die „HEIF Image Extensions“ und „HEVC Video Extensions“ aus dem Microsoft Store", "Windows necesita las extensiones \"HEIF Image Extensions\" y \"HEVC Video Extensions\" de Microsoft Store", "Windows a besoin des extensions «\u{a0}HEIF Image Extensions\u{a0}» et «\u{a0}HEVC Video Extensions\u{a0}» du Microsoft Store", "O Windows precisa das extensões \"HEIF Image Extensions\" e \"HEVC Video Extensions\" da Microsoft Store", "Windows нужны расширения «HEIF Image Extensions» и «HEVC Video Extensions» из Microsoft Store", "Windows 需要从 Microsoft Store 安装“HEIF Image Extensions”和“HEVC Video Extensions”", "Microsoft Store の「HEIF Image Extensions」と「HEVC Video Extensions」を Windows にインストールする必要があります", "Microsoft Store에서 \"HEIF Image Extensions\"와 \"HEVC Video Extensions\"를 Windows에 설치해야 합니다"],
    ["Windows'a Microsoft Store'dan \"AV1 Video Extension\" kurulmalı", "Windows needs the \"AV1 Video Extension\" from the Microsoft Store", "Windows braucht die „AV1 Video Extension“ aus dem Microsoft Store", "Windows necesita la extensión \"AV1 Video Extension\" de Microsoft Store", "Windows a besoin de l’extension «\u{a0}AV1 Video Extension\u{a0}» du Microsoft Store", "O Windows precisa da extensão \"AV1 Video Extension\" da Microsoft Store", "Windows нужно расширение «AV1 Video Extension» из Microsoft Store", "Windows 需要从 Microsoft Store 安装“AV1 Video Extension”", "Microsoft Store の「AV1 Video Extension」を Windows にインストールする必要があります", "Microsoft Store에서 \"AV1 Video Extension\"을 Windows에 설치해야 합니다"],
    ["dosya bozuk olabilir ya da Windows'ta \"HEVC Video Extensions\" eksik", "the file may be damaged, or Windows is missing the \"HEVC Video Extensions\"", "die Datei ist vielleicht beschädigt, oder Windows fehlen die „HEVC Video Extensions“", "puede que el archivo esté dañado o que a Windows le falten las \"HEVC Video Extensions\"", "le fichier est peut-être endommagé, ou Windows n’a pas les «\u{a0}HEVC Video Extensions\u{a0}»", "o arquivo pode estar danificado ou o Windows não tem as \"HEVC Video Extensions\"", "возможно, файл повреждён или в Windows нет «HEVC Video Extensions»", "文件可能已损坏，或者 Windows 缺少“HEVC Video Extensions”", "ファイルが破損しているか、Windows に「HEVC Video Extensions」がありません", "파일이 손상되었거나 Windows에 \"HEVC Video Extensions\"가 없습니다"],
    ["dosya bozuk olabilir ya da Windows'ta \"AV1 Video Extension\" eksik", "the file may be damaged, or Windows is missing the \"AV1 Video Extension\"", "die Datei ist vielleicht beschädigt, oder Windows fehlt die „AV1 Video Extension“", "puede que el archivo esté dañado o que a Windows le falte la \"AV1 Video Extension\"", "le fichier est peut-être endommagé, ou Windows n’a pas l’extension «\u{a0}AV1 Video Extension\u{a0}»", "o arquivo pode estar danificado ou o Windows não tem a \"AV1 Video Extension\"", "возможно, файл повреждён или в Windows нет «AV1 Video Extension»", "文件可能已损坏，或者 Windows 缺少“AV1 Video Extension”", "ファイルが破損しているか、Windows に「AV1 Video Extension」がありません", "파일이 손상되었거나 Windows에 \"AV1 Video Extension\"이 없습니다"],
    ["\"{}\" açılamadı: {}", "\"{}\" couldn't be opened: {}", "„{}“ konnte nicht geöffnet werden: {}", "No se pudo abrir \"{}\": {}", "Impossible d’ouvrir « {} »\u{a0}: {}", "Não foi possível abrir \"{}\": {}", "Не удалось открыть «{}»: {}", "无法打开“{}”：{}", "「{}」を開けませんでした: {}", "\"{}\" 파일을 열 수 없습니다: {}"],
    ["Resim ve video", "Images and videos", "Bilder und Videos", "Imágenes y vídeos", "Images et vidéos", "Imagens e vídeos", "Изображения и видео", "图片和视频", "画像と動画", "이미지 및 동영상"],
    ["Resim", "Image", "Bild", "Imagen", "Image", "Imagem", "Изображение", "图片", "画像", "이미지"],
    ["Video", "Video", "Video", "Vídeo", "Vidéo", "Vídeo", "Видео", "视频", "動画", "동영상"],
    ["Kopya olarak kaydet", "Save a copy", "Kopie speichern", "Guardar una copia", "Enregistrer une copie", "Salvar uma cópia", "Сохранить копию", "另存副本", "コピーを保存", "복사본 저장"],
    ["Vazgeç", "Don't save", "Nicht speichern", "No guardar", "Ne pas enregistrer", "Não salvar", "Не сохранять", "不保存", "保存しない", "저장 안 함"],
    ["İptal", "Cancel", "Abbrechen", "Cancelar", "Annuler", "Cancelar", "Отмена", "取消", "キャンセル", "취소"],
    ["\"{}\" üzerindeki düzenlemeler kaydedilmedi. Vazgeçersen kaybolurlar.", "Your edits to \"{}\" haven't been saved. They will be lost if you don't save them.", "Die Änderungen an „{}“ wurden nicht gespeichert. Ohne Speichern gehen sie verloren.", "Los cambios en \"{}\" no se han guardado. Si no los guardas, se perderán.", "Les modifications de « {} » n’ont pas été enregistrées. Elles seront perdues si vous ne les enregistrez pas.", "As edições em \"{}\" não foram salvas. Elas serão perdidas se você não salvar.", "Изменения в «{}» не сохранены. Если не сохранить, они будут потеряны.", "对“{}”的编辑尚未保存。如果不保存，这些更改将会丢失。", "「{}」の編集内容は保存されていません。保存しないと失われます。", "\"{}\"의 편집 내용이 저장되지 않았습니다. 저장하지 않으면 사라집니다."],
    ["Kaydedilmemiş değişiklik", "Unsaved changes", "Nicht gespeicherte Änderungen", "Cambios sin guardar", "Modifications non enregistrées", "Alterações não salvas", "Несохранённые изменения", "未保存的更改", "未保存の変更", "저장되지 않은 변경 내용"],
    ["{}-düzenli", "{}-edited", "{}-bearbeitet", "{}-editado", "{}-modifié", "{}-editado", "{}-изменено", "{}-已编辑", "{}-編集済み", "{}-편집됨"],
    ["Kaydet", "Save", "Speichern", "Guardar", "Enregistrer", "Salvar", "Сохранить", "保存", "保存", "저장"],
    ["\"{}\" dosyasının üzerine yazılsın mı? Önceki hâli geri getirilemez.", "Overwrite \"{}\"? The previous version can't be restored.", "„{}“ überschreiben? Die vorherige Version kann nicht wiederhergestellt werden.", "¿Quieres sobrescribir \"{}\"? La versión anterior no se podrá recuperar.", "Remplacer « {} »\u{a0}? La version précédente ne pourra pas être restaurée.", "Substituir \"{}\"? A versão anterior não poderá ser recuperada.", "Перезаписать «{}»? Прежнюю версию нельзя будет восстановить.", "要覆盖“{}”吗？之前的版本将无法恢复。", "「{}」を上書きしますか？以前のバージョンには戻せません。", "\"{}\" 파일을 덮어쓸까요? 이전 버전은 복구할 수 없습니다."],
    ["Evet", "Yes", "Ja", "Sí", "Oui", "Sim", "Да", "是", "はい", "예"],
    ["Hayır", "No", "Nein", "No", "Non", "Não", "Нет", "否", "いいえ", "아니요"],
    ["Kaydedildi: {}", "Saved: {}", "Gespeichert: {}", "Guardado: {}", "Enregistré\u{a0}: {}", "Salvo: {}", "Сохранено: {}", "已保存：{}", "保存しました: {}", "저장됨: {}"],
    [".{} türü desteklenmiyor", ".{} files aren't supported", ".{}-Dateien werden nicht unterstützt", "Los archivos .{} no son compatibles", "Les fichiers .{} ne sont pas pris en charge", "Arquivos .{} não são compatíveis", "Файлы .{} не поддерживаются", "不支持 .{} 文件", ".{} ファイルには対応していません", ".{} 파일은 지원되지 않습니다"],
    ["Kaydedilemedi: {}", "Couldn't save: {}", "Speichern fehlgeschlagen: {}", "No se pudo guardar: {}", "Impossible d’enregistrer\u{a0}: {}", "Não foi possível salvar: {}", "Не удалось сохранить: {}", "无法保存：{}", "保存できませんでした: {}", "저장할 수 없습니다: {}"],
    ["Panoya kopyalandı", "Copied to clipboard", "In die Zwischenablage kopiert", "Copiado al portapapeles", "Copié dans le Presse-papiers", "Copiado para a área de transferência", "Скопировано в буфер обмена", "已复制到剪贴板", "クリップボードにコピーしました", "클립보드에 복사됨"],
    ["\nBu hareketli bir resim: kaydedince yalnız ilk kare kalır.", "\nThis is an animated image: saving keeps only the first frame.", "\nDies ist ein animiertes Bild: Beim Speichern bleibt nur das erste Bild erhalten.", "\nEs una imagen animada: al guardar solo se conserva el primer fotograma.", "\nC’est une image animée\u{a0}: l’enregistrement ne conserve que la première image.", "\nEsta é uma imagem animada: ao salvar, só o primeiro quadro é mantido.", "\nЭто анимированное изображение: при сохранении останется только первый кадр.", "\n这是动态图片：保存后只会保留第一帧。", "\nこれはアニメーション画像です。保存すると最初のフレームだけが残ります。", "\n움직이는 이미지입니다. 저장하면 첫 프레임만 남습니다."],
    ["{} kare", "{} frames", "{} Bilder", "{} fotogramas", "{}\u{a0}images", "{} quadros", "Кадров: {}", "{} 帧", "{} フレーム", "{}프레임"],
    ["\nKaydedilmemiş değişiklikler de kaybolur.","\nUnsaved changes will be lost too.", "\nNicht gespeicherte Änderungen gehen ebenfalls verloren.", "\nLos cambios sin guardar también se perderán.", "\nLes modifications non enregistrées seront aussi perdues.", "\nAs alterações não salvas também serão perdidas.", "\nНесохранённые изменения тоже будут потеряны.", "\n未保存的更改也会丢失。", "\n未保存の変更も失われます。", "\n저장되지 않은 변경 내용도 사라집니다."],
    ["Sil", "Delete", "Löschen", "Eliminar", "Supprimer", "Excluir", "Удалить", "删除", "削除", "삭제"],
    ["\"{}\" Geri Dönüşüm Kutusu'na taşınsın mı?{}", "Move \"{}\" to the Recycle Bin?{}", "„{}“ in den Papierkorb verschieben?{}", "¿Quieres mover \"{}\" a la Papelera de reciclaje?{}", "Déplacer « {} » vers la Corbeille\u{a0}?{}", "Mover \"{}\" para a Lixeira?{}", "Переместить «{}» в корзину?{}", "要将“{}”移到回收站吗？{}", "「{}」をごみ箱に移動しますか？{}", "\"{}\" 파일을 휴지통으로 이동할까요?{}"],
    ["Silinemedi: {}", "Couldn't delete: {}", "Löschen fehlgeschlagen: {}", "No se pudo eliminar: {}", "Impossible de supprimer\u{a0}: {}", "Não foi possível excluir: {}", "Не удалось удалить: {}", "无法删除：{}", "削除できませんでした: {}", "삭제할 수 없습니다: {}"],
    ["Geri Dönüşüm Kutusu'na taşındı: {}", "Moved to the Recycle Bin: {}", "In den Papierkorb verschoben: {}", "Movido a la Papelera de reciclaje: {}", "Déplacé vers la Corbeille\u{a0}: {}", "Movido para a Lixeira: {}", "Перемещено в корзину: {}", "已移到回收站：{}", "ごみ箱に移動しました: {}", "휴지통으로 이동됨: {}"],
    ["Düzenlemeden çık (E)", "Stop editing (E)", "Bearbeitung beenden (E)", "Salir de la edición (E)", "Quitter la modification (E)", "Sair da edição (E)", "Закончить правку (E)", "退出编辑 (E)", "編集を終了 (E)", "편집 종료 (E)"],
    ["Düzenle", "Edit", "Bearbeiten", "Editar", "Modifier", "Editar", "Изменить", "编辑", "編集", "편집"],
    ["Düzenle (E)", "Edit (E)", "Bearbeiten (E)", "Editar (E)", "Modifier (E)", "Editar (E)", "Изменить (E)", "编辑 (E)", "編集 (E)", "편집 (E)"],
    ["Aç (Ctrl+O)", "Open (Ctrl+O)", "Öffnen (Strg+O)", "Abrir (Ctrl+O)", "Ouvrir (Ctrl+O)", "Abrir (Ctrl+O)", "Открыть (Ctrl+O)", "打开 (Ctrl+O)", "開く (Ctrl+O)", "열기 (Ctrl+O)"],
    ["Sağa döndür", "Rotate right", "Rechts drehen", "Girar a la der.", "Pivoter à droite", "Girar à direita", "Повернуть вправо", "向右旋转", "右に回転", "오른쪽으로 회전"],
    ["Geri Dönüşüm Kutusu'na taşı (Delete)", "Move to the Recycle Bin (Delete)", "In den Papierkorb verschieben (Entf)", "Mover a la Papelera de reciclaje (Supr)", "Déplacer vers la Corbeille (Suppr)", "Mover para a Lixeira (Delete)", "Переместить в корзину (Delete)", "移到回收站 (Delete)", "ごみ箱に移動 (Delete)", "휴지통으로 이동 (Delete)"],
    ["Geri al (Ctrl+Z)", "Undo (Ctrl+Z)", "Rückgängig (Strg+Z)", "Deshacer (Ctrl+Z)", "Annuler (Ctrl+Z)", "Desfazer (Ctrl+Z)", "Отменить (Ctrl+Z)", "撤消 (Ctrl+Z)", "元に戻す (Ctrl+Z)", "실행 취소 (Ctrl+Z)"],
    ["Yinele (Ctrl+Y)", "Redo (Ctrl+Y)", "Wiederholen (Strg+Y)", "Rehacer (Ctrl+Y)", "Rétablir (Ctrl+Y)", "Refazer (Ctrl+Y)", "Повторить (Ctrl+Y)", "重做 (Ctrl+Y)", "やり直し (Ctrl+Y)", "다시 실행 (Ctrl+Y)"],
    ["Kaydet (üzerine yaz)", "Save (overwrite)", "Speichern (überschreiben)", "Guardar (sobrescribir)", "Enregistrer (remplacer)", "Salvar (substituir)", "Сохранить (перезаписать)", "保存（覆盖）", "保存 (上書き)", "저장 (덮어쓰기)"],
    ["Değişiklik yok", "No changes", "Keine Änderungen", "No hay cambios", "Aucune modification", "Nenhuma alteração", "Изменений нет", "没有更改", "変更なし", "변경 내용 없음"],
    ["Farklı kaydet…", "Save as…", "Speichern unter…", "Guardar como…", "Enregistrer sous…", "Salvar como…", "Сохранить как…", "另存为…", "名前を付けて保存…", "다른 이름으로 저장…"],
    ["Konumsuz kopya kaydet…", "Save a copy without location…", "Kopie ohne Standort speichern…", "Guardar copia sin ubicación…", "Enregistrer une copie sans localisation…", "Salvar cópia sem localização…", "Сохранить копию без геоданных…", "保存不含位置的副本…", "位置情報なしのコピーを保存…", "위치 정보 없이 복사본 저장…"],
    ["{}-konumsuz", "{}-no-location", "{}-ohne-Standort", "{}-sin-ubicación", "{}-sans-localisation", "{}-sem-localização", "{}-без-геоданных", "{}-无位置", "{}-位置情報なし", "{}-위치없음"],
    ["Yazdır", "Print", "Drucken", "Imprimir", "Imprimer", "Imprimir", "Печать", "打印", "印刷", "인쇄"],
    ["Ctrl+P", "Ctrl+P", "Strg+P", "Ctrl+P", "Ctrl+P", "Ctrl+P", "Ctrl+P", "Ctrl+P", "Ctrl+P", "Ctrl+P"],
    ["Önce kaydet: kaydedilmemiş düzenlemeler yazdırılmaz", "Save first: unsaved edits aren't printed", "Zuerst speichern: Ungespeicherte Änderungen werden nicht gedruckt", "Guarda primero: los cambios sin guardar no se imprimen", "Enregistrez d’abord\u{a0}: les modifications non enregistrées ne sont pas imprimées", "Salve primeiro: edições não salvas não são impressas", "Сначала сохраните: несохранённые изменения не печатаются", "请先保存：未保存的编辑不会被打印", "先に保存してください。未保存の編集は印刷されません", "먼저 저장하세요. 저장되지 않은 편집 내용은 인쇄되지 않습니다"],
    ["Yazdırılamadı", "Couldn't print", "Drucken fehlgeschlagen", "No se pudo imprimir", "Impossible d’imprimer", "Não foi possível imprimir", "Не удалось напечатать", "无法打印", "印刷できませんでした", "인쇄할 수 없습니다"],
    ["Panoya kopyala", "Copy to clipboard", "In Zwischenablage kopieren", "Copiar al portapapeles", "Copier dans le Presse-papiers", "Copiar para a área de transferência", "Копировать в буфер обмена", "复制到剪贴板", "クリップボードにコピー", "클립보드에 복사"],
    ["Ctrl+S", "Ctrl+S", "Strg+S", "Ctrl+S", "Ctrl+S", "Ctrl+S", "Ctrl+S", "Ctrl+S", "Ctrl+S", "Ctrl+S"],
    ["Ctrl+C", "Ctrl+C", "Strg+C", "Ctrl+C", "Ctrl+C", "Ctrl+C", "Ctrl+C", "Ctrl+C", "Ctrl+C", "Ctrl+C"],
    ["Tam ekran (F11)", "Full screen (F11)", "Vollbild (F11)", "Pantalla completa (F11)", "Plein écran (F11)", "Tela cheia (F11)", "Во весь экран (F11)", "全屏 (F11)", "全画面表示 (F11)", "전체 화면 (F11)"],
    ["Ayarlar", "Settings", "Einstellungen", "Configuración", "Paramètres", "Configurações", "Параметры", "设置", "設定", "설정"],
    ["Sığdır (F)", "Fit to window (F)", "An Fenster anpassen (F)", "Ajustar a la ventana (F)", "Ajuster à la fenêtre (F)", "Ajustar à janela (F)", "По размеру окна (F)", "适应窗口 (F)", "ウィンドウに合わせる (F)", "창에 맞춤 (F)"],
    ["Yakınlaştır", "Zoom in", "Vergrößern", "Acercar", "Zoom avant", "Ampliar", "Увеличить", "放大", "拡大", "확대"],
    ["Uzaklaştır", "Zoom out", "Verkleinern", "Alejar", "Zoom arrière", "Reduzir", "Уменьшить", "缩小", "縮小", "축소"],
    ["{} GB", "{} GB", "{} GB", "{} GB", "{}\u{a0}Go", "{} GB", "{}\u{a0}ГБ", "{} GB", "{} GB", "{} GB"],
    ["{} MB", "{} MB", "{} MB", "{} MB", "{}\u{a0}Mo", "{} MB", "{}\u{a0}МБ", "{} MB", "{} MB", "{} MB"],
    ["{} KB", "{} KB", "{} KB", "{} KB", "{}\u{a0}Ko", "{} KB", "{}\u{a0}КБ", "{} KB", "{} KB", "{} KB"],
    ["Önceki", "Previous", "Zurück", "Anterior", "Précédent", "Anterior", "Назад", "上一个", "前へ", "이전"],
    ["Sonraki", "Next", "Weiter", "Siguiente", "Suivant", "Próximo", "Вперёд", "下一个", "次へ", "다음"],
    ["Güncelleme hazır, bir sonraki açılışta kullanılacak", "Update ready, used from the next start", "Update bereit, wird beim nächsten Start verwendet", "Actualización lista; se usará en el próximo inicio", "Mise à jour prête, utilisée au prochain démarrage", "Atualização pronta, será usada na próxima abertura", "Обновление готово и заработает при следующем запуске", "更新已就绪，下次启动时生效", "更新の準備ができました。次回の起動時から使用されます", "업데이트가 준비되었습니다. 다음 실행부터 적용됩니다"],
    ["rustview {} sürümüne güncellendi.", "Updated to rustview {}.", "Auf rustview {} aktualisiert.", "Actualizado a rustview {}.", "Mis à jour vers rustview {}.", "Atualizado para o rustview {}.", "rustview обновлён до версии {}.", "rustview 已更新到 {}。", "rustview {} に更新しました。", "rustview {} 버전으로 업데이트되었습니다."],
    ["Geri (Esc)", "Back (Esc)", "Zurück (Esc)", "Atrás (Esc)", "Retour (Échap)", "Voltar (Esc)", "Назад (Esc)", "返回 (Esc)", "戻る (Esc)", "뒤로 (Esc)"],
    // settings.rs
    ["Çalışma şekli", "Background", "Hintergrund", "Segundo plano", "Arrière-plan", "Segundo plano", "Фоновый режим", "后台运行", "バックグラウンド", "백그라운드"],
    ["Görünüm", "Appearance", "Darstellung", "Apariencia", "Apparence", "Aparência", "Оформление", "外观", "外観", "모양"],
    ["Dosyalar", "Files", "Dateien", "Archivos", "Fichiers", "Arquivos", "Файлы", "文件", "ファイル", "파일"],
    ["Performans", "Performance", "Leistung", "Rendimiento", "Performances", "Desempenho", "Быстродействие", "性能", "パフォーマンス", "성능"],
    ["Entegrasyon", "Integration", "Integration", "Integración", "Intégration", "Integração", "Интеграция", "集成", "連携", "통합"],
    ["Güncellemeler", "Updates", "Updates", "Actualizaciones", "Mises à jour", "Atualizações", "Обновления", "更新", "更新", "업데이트"],
    ["Ayarlarda ara", "Search settings", "Einstellung suchen", "Buscar una configuración", "Rechercher un paramètre", "Pesquisar configurações", "Поиск параметров", "搜索设置", "設定を検索", "설정 검색"],
    ["Aramayı temizle", "Clear search", "Suche löschen", "Borrar búsqueda", "Effacer la recherche", "Limpar pesquisa", "Очистить поиск", "清除搜索", "検索をクリア", "검색 지우기"],
    ["Yapılamadı: {}", "Failed: {}", "Fehlgeschlagen: {}", "Error: {}", "Échec\u{a0}: {}", "Falha: {}", "Не удалось: {}", "操作失败：{}", "失敗しました: {}", "실패: {}"],
    ["Pencereyi kapatınca rustview gizlenip bekler, çift tıklanan fotoğraf ve video anında açılır. Beklerken yaklaşık 6 MB bellek kullanır, işlemci kullanmaz. Kapalıyken pencereyi kapatmak uygulamadan çıkar.", "Closing the window hides rustview and keeps it waiting, so double-clicked photos and videos open instantly. While waiting it uses about 6 MB of memory and no CPU. When off, closing the window exits the app.", "Beim Schließen des Fensters wird rustview ausgeblendet und wartet, sodass doppelt geklickte Fotos und Videos sofort öffnen. Im Wartezustand belegt es etwa 6 MB Arbeitsspeicher und keine CPU-Zeit. Wenn deaktiviert, beendet das Schließen des Fensters die App.", "Al cerrar la ventana, rustview se oculta y queda a la espera, así que las fotos y los vídeos se abren al instante con doble clic. En espera usa unos 6 MB de memoria y nada de CPU. Si está desactivado, cerrar la ventana cierra la aplicación.", "La fermeture de la fenêtre masque rustview, qui reste en attente\u{a0}: les photos et vidéos s’ouvrent alors instantanément d’un double-clic. En attente, il utilise environ 6\u{a0}Mo de mémoire et aucun processeur. Désactivé, la fermeture de la fenêtre quitte l’application.", "Ao fechar a janela, o rustview fica oculto e em espera, e fotos e vídeos abrem na hora com um clique duplo. Em espera, usa cerca de 6 MB de memória e nada de CPU. Se desativado, fechar a janela encerra o aplicativo.", "При закрытии окна rustview скрывается и ждёт, поэтому фото и видео открываются по двойному щелчку мгновенно. В ожидании занимает около 6 МБ памяти и не нагружает процессор. Если выключить, закрытие окна завершает приложение.", "关闭窗口后 rustview 会隐藏并待命，双击照片和视频即可立即打开。待命时约占用 6 MB 内存，不占用 CPU。关闭此项后，关闭窗口将退出应用。", "ウィンドウを閉じると rustview は非表示で待機し、ダブルクリックした写真や動画がすぐに開きます。待機中のメモリ使用量は約 6 MB で、CPU は使用しません。オフにすると、ウィンドウを閉じたときにアプリが終了します。", "창을 닫으면 rustview가 숨겨진 채 대기하므로 두 번 클릭한 사진과 동영상이 바로 열립니다. 대기 중에는 메모리를 약 6 MB만 사용하고 CPU는 사용하지 않습니다. 끄면 창을 닫을 때 앱이 종료됩니다."],
    ["Arka planda çalış", "Run in the background", "Im Hintergrund ausführen", "Ejecutar en segundo plano", "Exécuter en arrière-plan", "Executar em segundo plano", "Работать в фоне", "在后台运行", "バックグラウンドで実行", "백그라운드에서 실행"],
    ["Oturum açılınca rustview pencere açmadan arka planda başlar, ilk dosya da anında açılır.", "rustview starts in the background without a window when you sign in, so even the first file opens instantly.", "rustview startet bei der Anmeldung ohne Fenster im Hintergrund, sodass auch die erste Datei sofort öffnet.", "rustview se inicia en segundo plano sin ventana al iniciar sesión, así que incluso el primer archivo se abre al instante.", "rustview démarre en arrière-plan sans fenêtre à l’ouverture de session, pour que même le premier fichier s’ouvre instantanément.", "O rustview inicia em segundo plano, sem janela, quando você entra no Windows, e até o primeiro arquivo abre na hora.", "rustview запускается в фоне без окна при входе в Windows, поэтому даже первый файл открывается мгновенно.", "登录 Windows 后，rustview 会在后台启动而不显示窗口，因此第一个文件也能立即打开。", "サインイン時に rustview がウィンドウを表示せずにバックグラウンドで起動するため、最初のファイルもすぐに開きます。", "로그인하면 rustview가 창 없이 백그라운드에서 시작되어 첫 파일도 바로 열립니다."],
    ["Windows ile başlat", "Start with Windows", "Mit Windows starten", "Iniciar con Windows", "Démarrer avec Windows", "Iniciar com o Windows", "Запускать вместе с Windows", "随 Windows 启动", "Windows と同時に起動", "Windows와 함께 시작"],
    ["Windows ile başlayacak.", "rustview will start with Windows.", "rustview wird mit Windows gestartet.", "rustview se iniciará con Windows.", "rustview démarrera avec Windows.", "O rustview vai iniciar com o Windows.", "rustview будет запускаться вместе с Windows.", "rustview 将随 Windows 启动。", "rustview は Windows と同時に起動します。", "rustview가 Windows와 함께 시작됩니다."],
    ["Windows ile başlamayacak.", "rustview won't start with Windows.", "rustview wird nicht mit Windows gestartet.", "rustview no se iniciará con Windows.", "rustview ne démarrera plus avec Windows.", "O rustview não vai iniciar com o Windows.", "rustview не будет запускаться вместе с Windows.", "rustview 不会随 Windows 启动。", "rustview は Windows と同時に起動しません。", "rustview가 Windows와 함께 시작되지 않습니다."],
    ["Saatin yanındaki simgeden rustview açılır, ayarlara gidilir ya da tamamen kapatılır.", "The icon next to the clock opens rustview or its settings, or exits it completely.", "Über das Symbol neben der Uhr lässt sich rustview öffnen, konfigurieren oder ganz beenden.", "El icono junto al reloj abre rustview o su configuración, o lo cierra por completo.", "L’icône près de l’horloge ouvre rustview ou ses paramètres, ou le quitte complètement.", "O ícone ao lado do relógio abre o rustview ou as configurações, ou encerra o aplicativo.", "Значок возле часов открывает rustview или его параметры либо полностью закрывает приложение.", "通过时钟旁的图标可以打开 rustview、进入设置或完全退出。", "時計の横のアイコンから rustview や設定を開いたり、アプリを完全に終了したりできます。", "시계 옆 아이콘으로 rustview나 설정을 열거나 앱을 완전히 종료할 수 있습니다."],
    ["Bildirim alanı simgesi", "Notification area icon", "Symbol im Infobereich", "Icono del área de notificación", "Icône de la zone de notification", "Ícone na área de notificação", "Значок в области уведомлений", "通知区域图标", "通知領域のアイコン", "알림 영역 아이콘"],
    ["Sistem", "System", "System", "Sistema", "Système", "Sistema", "Системная", "跟随系统", "システム", "시스템"],
    ["Koyu", "Dark", "Dunkel", "Oscuro", "Sombre", "Escuro", "Тёмная", "深色", "ダーク", "어둡게"],
    ["Açık", "Light", "Hell", "Claro", "Clair", "Claro", "Светлая", "浅色", "ライト", "밝게"],
    ["Sistem, Windows'un uygulama rengini izler.", "System follows the Windows app mode.", "System folgt dem App-Modus von Windows.", "Sistema sigue el modo de aplicación de Windows.", "Système suit le mode d’application de Windows.", "Sistema segue o modo de aplicativo do Windows.", "Системная тема повторяет режим приложений Windows.", "“跟随系统”会使用 Windows 的应用模式。", "「システム」は Windows のアプリ モードに従います。", "시스템은 Windows 앱 모드를 따릅니다."],
    ["Tema", "Theme", "Design", "Tema", "Thème", "Tema", "Тема", "主题", "テーマ", "테마"],
    ["Fotoğraf ve videonun arkasındaki alan temadan bağımsız olarak siyah olur.", "The area behind photos and videos is black, whatever the theme.", "Der Bereich hinter Fotos und Videos ist unabhängig vom Design schwarz.", "El área detrás de las fotos y los vídeos es negra, sea cual sea el tema.", "La zone derrière les photos et vidéos est noire, quel que soit le thème.", "A área atrás de fotos e vídeos fica preta, seja qual for o tema.", "Область за фото и видео остаётся чёрной при любой теме.", "无论使用哪种主题，照片和视频后面的区域都是黑色。", "テーマに関係なく、写真や動画の背後の領域が黒になります。", "테마와 관계없이 사진과 동영상 뒤의 영역이 검은색으로 표시됩니다."],
    ["Siyah arka plan", "Black background", "Schwarzer Hintergrund", "Fondo negro", "Fond noir", "Fundo preto", "Чёрный фон", "黑色背景", "黒い背景", "검은색 배경"],
    ["Kapalıyken tekerlek önceki ya da sonraki fotoğrafa geçer, Ctrl + tekerlek yakınlaştırır.", "When off, the wheel goes to the previous or next photo and Ctrl\u{a0}+\u{a0}wheel zooms.", "Wenn deaktiviert, wechselt das Mausrad zum vorherigen oder nächsten Foto, Strg\u{a0}+\u{a0}Mausrad zoomt.", "Si está desactivado, la rueda pasa a la foto anterior o siguiente y Ctrl\u{a0}+\u{a0}rueda hace zoom.", "Désactivé, la molette passe à la photo précédente ou suivante, et Ctrl\u{a0}+\u{a0}molette zoome.", "Se desativado, a roda passa para a foto anterior ou seguinte e Ctrl\u{a0}+\u{a0}roda altera o zoom.", "Если выключить, колесо листает фото, а Ctrl\u{a0}+\u{a0}колесо меняет масштаб.", "关闭后，滚轮用于切换上一张或下一张照片，Ctrl\u{a0}+\u{a0}滚轮用于缩放。", "オフにすると、ホイールで前後の写真に移動し、Ctrl\u{a0}+\u{a0}ホイールで拡大縮小します。", "끄면 휠로 이전 또는 다음 사진으로 이동하고 Ctrl\u{a0}+\u{a0}휠로 확대/축소합니다."],
    ["Fare tekerleği yakınlaştırır", "Mouse wheel zooms", "Mausrad zoomt", "La rueda hace zoom", "La molette zoome", "Roda do mouse altera o zoom", "Колесо мыши меняет масштаб", "鼠标滚轮缩放", "マウス ホイールで拡大縮小", "마우스 휠로 확대/축소"],
    ["rustview bir sonraki açılışta aynı boyutta, aynı yerde ve tam boy açıksa yine tam boy açılır.", "rustview opens at the same size and place next time, and maximized if it was.", "rustview öffnet beim nächsten Start in derselben Größe und Position, maximiert, falls es maximiert war.", "rustview se abre la próxima vez con el mismo tamaño y en el mismo lugar, y maximizado si lo estaba.", "rustview s’ouvre la prochaine fois à la même taille et au même endroit, et agrandi s’il l’était.", "Na próxima vez, o rustview abre no mesmo tamanho e lugar, e maximizado se estava assim.", "В следующий раз rustview откроется с тем же размером и на том же месте, а если был развёрнут — развёрнутым.", "下次启动时，rustview 会以相同的大小和位置打开；如果之前已最大化，则仍为最大化。", "次回も同じサイズと位置で開きます。最大化していた場合は最大化して開きます。", "다음에 실행할 때 같은 크기와 위치로 열리며, 최대화되어 있었다면 최대화된 상태로 열립니다."],
    ["Pencerenin boyutunu ve yerini hatırla", "Remember window size and position", "Fenstergröße und -position merken", "Recordar el tamaño y la posición de la ventana", "Mémoriser la taille et la position de la fenêtre", "Lembrar tamanho e posição da janela", "Запоминать размер и положение окна", "记住窗口大小和位置", "ウィンドウのサイズと位置を記憶", "창 크기와 위치 기억"],
    ["Dosya yine de Geri Dönüşüm Kutusu'na taşınır. Kaydedilmemiş düzenleme varsa her zaman sorulur.", "Files still go to the Recycle Bin. With unsaved edits rustview always asks.", "Dateien landen trotzdem im Papierkorb. Bei nicht gespeicherten Änderungen wird immer gefragt.", "Los archivos van igualmente a la Papelera de reciclaje. Si hay cambios sin guardar, siempre se pregunta.", "Les fichiers vont quand même dans la Corbeille. En cas de modifications non enregistrées, la question est toujours posée.", "Os arquivos vão para a Lixeira de qualquer forma. Se houver edições não salvas, o rustview sempre pergunta.", "Файлы всё равно попадают в корзину. Если есть несохранённые изменения, rustview спрашивает всегда.", "文件仍会移到回收站。如果有未保存的编辑，rustview 始终会询问。", "ファイルはオフでもごみ箱に移動します。未保存の編集がある場合は常に確認します。", "끄더라도 파일은 휴지통으로 이동합니다. 저장되지 않은 편집 내용이 있으면 항상 묻습니다."],
    ["Silmeden önce sor", "Ask before deleting", "Vor dem Löschen fragen", "Preguntar antes de eliminar", "Demander avant de supprimer", "Perguntar antes de excluir", "Спрашивать перед удалением", "删除前询问", "削除する前に確認", "삭제하기 전에 확인"],
    ["JPEG olarak kaydederken kullanılır. Yüksek değer daha iyi görüntü ama daha büyük dosya demek.", "Used when saving as JPEG. Higher means a better picture but a larger file.", "Wird beim Speichern als JPEG verwendet. Ein höherer Wert ergibt ein besseres Bild, aber eine größere Datei.", "Se usa al guardar como JPEG. Un valor más alto da mejor imagen, pero un archivo más grande.", "Utilisée pour l’enregistrement en JPEG. Une valeur plus élevée donne une meilleure image, mais un fichier plus lourd.", "Usada ao salvar como JPEG. Um valor maior dá uma imagem melhor, mas um arquivo maior.", "Используется при сохранении в JPEG. Чем выше значение, тем лучше изображение и больше файл.", "保存为 JPEG 时使用。数值越高，画质越好，文件也越大。", "JPEG で保存するときに使用します。値が大きいほど高画質になりますが、ファイルも大きくなります。", "JPEG로 저장할 때 사용됩니다. 값이 높을수록 화질이 좋아지지만 파일이 커집니다."],
    ["JPEG kalitesi", "JPEG quality", "JPEG-Qualität", "Calidad JPEG", "Qualité JPEG", "Qualidade JPEG", "Качество JPEG", "JPEG 质量", "JPEG の品質", "JPEG 품질"],
    ["Sonraki ve önceki fotoğraf arka planda hazırlanır, oklarla geçiş beklemeden olur. Biraz daha bellek kullanır.", "The next and previous photos are prepared in the background, so the arrow keys switch without waiting. Uses a little more memory.", "Das nächste und das vorherige Foto werden im Hintergrund vorbereitet, sodass die Pfeiltasten ohne Wartezeit wechseln. Benötigt etwas mehr Arbeitsspeicher.", "Las fotos siguiente y anterior se preparan en segundo plano, así que las flechas cambian de foto sin esperas. Usa algo más de memoria.", "Les photos suivante et précédente sont préparées en arrière-plan\u{a0}: les flèches changent de photo sans attente. Utilise un peu plus de mémoire.", "A próxima foto e a anterior são preparadas em segundo plano, e as setas trocam de foto sem espera. Usa um pouco mais de memória.", "Следующее и предыдущее фото готовятся в фоне, и стрелки листают без задержки. Требует немного больше памяти.", "在后台准备上一张和下一张照片，用方向键切换时无需等待。会多占用一些内存。", "前後の写真をバックグラウンドで準備し、矢印キーで待たずに切り替えられます。メモリの使用量が少し増えます。", "이전 사진과 다음 사진을 백그라운드에서 준비하여 화살표 키로 기다림 없이 넘길 수 있습니다. 메모리를 조금 더 사용합니다."],
    ["Komşu fotoğrafları önceden yükle", "Preload neighboring photos", "Benachbarte Fotos vorladen", "Precargar las fotos vecinas", "Précharger les photos voisines", "Pré-carregar fotos vizinhas", "Загружать соседние фото заранее", "预加载相邻照片", "前後の写真を先読み", "앞뒤 사진 미리 불러오기"],
    ["Videoyu ekran kartı çözer, işlemci boşta kalır. Kapalıyken video biraz daha hızlı açılır ama işlemciyi daha çok kullanır.", "The graphics card decodes videos and the CPU stays idle. When off, videos open a little faster but use more CPU.", "Die Grafikkarte dekodiert Videos, der Prozessor bleibt frei. Wenn deaktiviert, öffnen Videos etwas schneller, belasten aber den Prozessor stärker.", "La tarjeta gráfica descodifica el vídeo y el procesador queda libre. Si está desactivado, los vídeos se abren algo más rápido, pero usan más el procesador.", "La carte graphique décode la vidéo et le processeur reste libre. Désactivé, les vidéos s’ouvrent un peu plus vite mais sollicitent davantage le processeur.", "A placa de vídeo decodifica os vídeos e a CPU fica livre. Se desativado, os vídeos abrem um pouco mais rápido, mas usam mais CPU.", "Видео декодирует видеокарта, процессор остаётся свободным. Если выключить, видео открывается чуть быстрее, но сильнее нагружает процессор.", "由显卡解码视频，CPU 保持空闲。关闭后视频打开会稍快，但会占用更多 CPU。", "動画をグラフィックス カードでデコードし、CPU の負荷を抑えます。オフにすると動画は少し早く開きますが、CPU の使用量が増えます。", "그래픽 카드가 동영상을 디코딩하여 CPU 부담을 줄입니다. 끄면 동영상이 조금 더 빨리 열리지만 CPU를 더 많이 사용합니다."],
    ["GPU hızlandırma", "GPU acceleration", "GPU-Beschleunigung", "Aceleración por GPU", "Accélération GPU", "Aceleração por GPU", "Ускорение на видеокарте", "GPU 加速", "GPU アクセラレーション", "GPU 가속"],
    ["5 dakikadan uzun bir video yeniden açıldığında bırakıldığı yerden başlar.", "A video longer than 5 minutes starts where you left off when you open it again.", "Ein Video über 5 Minuten wird beim erneuten Öffnen an der zuletzt gesehenen Stelle fortgesetzt.", "Un vídeo de más de 5 minutos se reanuda donde lo dejaste al volver a abrirlo.", "Une vidéo de plus de 5\u{a0}minutes reprend là où vous l’avez laissée quand vous la rouvrez.", "Um vídeo com mais de 5 minutos recomeça de onde você parou quando é aberto de novo.", "Видео длиннее 5 минут при повторном открытии продолжается с места остановки.", "超过 5 分钟的视频再次打开时，会从上次离开的位置继续播放。", "5 分を超える動画をもう一度開くと、前回の続きから再生します。", "5분이 넘는 동영상을 다시 열면 마지막으로 본 위치부터 재생됩니다."],
    ["Kaldığı yerden devam et", "Resume where you left off", "An letzter Stelle fortsetzen", "Reanudar donde lo dejaste", "Reprendre là où vous en étiez", "Continuar de onde parou", "Продолжать с места остановки", "从上次的位置继续", "続きから再生", "마지막 위치부터 이어서 재생"],
    ["Videonun içindeki ya da yanındaki altyazı kendiliğinden açılır. Oynatırken altyazı düğmesinden değiştirilebilir.", "Subtitles inside or next to the video turn on by themselves. Change them with the subtitles button while playing.", "Untertitel im Video oder daneben werden automatisch eingeblendet. Beim Abspielen über die Untertitel-Schaltfläche änderbar.", "Los subtítulos dentro del vídeo o junto a él se activan solos. Puedes cambiarlos con el botón de subtítulos durante la reproducción.", "Les sous-titres intégrés à la vidéo ou placés à côté s’affichent automatiquement. Le bouton Sous-titres permet de les changer pendant la lecture.", "As legendas dentro do vídeo ou ao lado dele aparecem sozinhas. Use o botão de legendas para trocá-las durante a reprodução.", "Субтитры внутри видео или рядом с ним включаются сами. Во время просмотра их можно сменить кнопкой субтитров.", "视频内嵌或同一文件夹中的字幕会自动显示。播放时可用字幕按钮切换。", "動画に含まれる字幕や、同じ場所にある字幕が自動的に表示されます。再生中に字幕ボタンで変更できます。", "동영상에 포함되었거나 같은 위치에 있는 자막이 자동으로 표시됩니다. 재생 중 자막 버튼으로 바꿀 수 있습니다."],
    ["Altyazıları göster", "Show subtitles", "Untertitel anzeigen", "Mostrar subtítulos", "Afficher les sous-titres", "Mostrar legendas", "Показывать субтитры", "显示字幕", "字幕を表示", "자막 표시"],
    ["rustview açıkken çift tıklanan fotoğraf yeni pencere yerine açık pencerede gösterilir.", "While rustview is open, a double-clicked photo shows in its window instead of a new one.", "Ist rustview geöffnet, erscheint ein doppelt geklicktes Foto in dessen Fenster statt in einem neuen.", "Con rustview abierto, la foto en la que hagas doble clic se muestra en su ventana en lugar de en una nueva.", "Quand rustview est ouvert, une photo ouverte d’un double-clic s’affiche dans sa fenêtre au lieu d’une nouvelle.", "Com o rustview aberto, uma foto aberta com clique duplo aparece na janela dele, e não em uma nova.", "Если rustview открыт, фото по двойному щелчку появится в его окне, а не в новом.", "rustview 已打开时，双击的照片会显示在现有窗口中，而不是新窗口。", "rustview が開いているときは、ダブルクリックした写真を新しいウィンドウではなく、そのウィンドウに表示します。", "rustview가 열려 있으면 두 번 클릭한 사진이 새 창 대신 열려 있는 창에 표시됩니다."],
    ["Tek pencere", "Single window", "Einzelnes Fenster", "Una sola ventana", "Fenêtre unique", "Janela única", "Одно окно", "单一窗口", "1 つのウィンドウを使用", "단일 창"],
    ["rustview, Windows'un \"Birlikte aç\" listesinde ve varsayılan uygulamalar sayfasında yer almaz.", "rustview isn't in Windows' \"Open with\" list or on the Default apps page.", "rustview erscheint weder in der Windows-Liste „Öffnen mit“ noch auf der Seite „Standard-Apps“.", "rustview no aparece en la lista \"Abrir con\" de Windows ni en la página de aplicaciones predeterminadas.", "rustview n’apparaît ni dans la liste « Ouvrir avec » de Windows ni dans la page Applications par défaut.", "O rustview não está na lista \"Abrir com\" do Windows nem na página de aplicativos padrão.", "rustview нет ни в списке «Открыть с помощью» Windows, ни на странице приложений по умолчанию.", "rustview 不在 Windows 的“打开方式”列表和默认应用页面中。", "rustview は Windows の「プログラムから開く」の一覧にも、既定のアプリのページにも表示されません。", "rustview가 Windows의 \"연결 프로그램\" 목록과 기본 앱 페이지에 없습니다."],
    ["rustview fotoğraf ve video türleri için Windows'a kayıtlı. Kapatınca kayıt silinir.", "rustview is registered with Windows for photo and video types. Turning this off removes the registration.", "rustview ist in Windows für Foto- und Videotypen registriert. Beim Ausschalten wird die Registrierung entfernt.", "rustview está registrado en Windows para los tipos de foto y vídeo. Al desactivarlo se elimina el registro.", "rustview est inscrit auprès de Windows pour les types photo et vidéo. Le désactiver supprime l’inscription.", "O rustview está registrado no Windows para tipos de foto e vídeo. Desativar remove o registro.", "rustview зарегистрирован в Windows для типов фото и видео. Если выключить, регистрация удаляется.", "rustview 已在 Windows 中注册为照片和视频类型的应用。关闭后将删除注册。", "rustview は写真と動画の種類について Windows に登録されています。オフにすると登録が削除されます。", "rustview가 사진 및 동영상 형식용으로 Windows에 등록되어 있습니다. 끄면 등록이 제거됩니다."],
    ["Kayıt başka bir konumdaki rustview.exe'yi gösteriyor. Bu kopya için yeniden aç.", "The registration points to a rustview.exe in another location. Turn it on again for this copy.", "Die Registrierung verweist auf eine rustview.exe an einem anderen Ort. Für diese Kopie erneut einschalten.", "El registro apunta a un rustview.exe en otra ubicación. Vuelve a activarlo para esta copia.", "L’inscription pointe vers un rustview.exe situé ailleurs. Réactivez-la pour cette copie.", "O registro aponta para um rustview.exe em outro local. Ative de novo para esta cópia.", "Регистрация указывает на rustview.exe в другом месте. Включите снова для этой копии.", "注册信息指向其他位置的 rustview.exe。请为此副本重新开启。", "登録は別の場所にある rustview.exe を指しています。このコピーで使うには、もう一度オンにしてください。", "등록 정보가 다른 위치의 rustview.exe를 가리킵니다. 이 복사본을 사용하려면 다시 켜세요."],
    ["Varsayılan uygulama kaydı", "Default app registration", "Registrierung als Standard-App", "Registro como aplicación predeterminada", "Inscription comme application par défaut", "Registro como aplicativo padrão", "Регистрация как приложения по умолчанию", "默认应用注册", "既定のアプリとしての登録", "기본 앱 등록"],
    ["Kaydedildi.", "Registered.", "Registriert.", "Registrado.", "Inscrit.", "Registrado.", "Зарегистрировано.", "已注册。", "登録しました。", "등록되었습니다."],
    ["Kayıt kaldırıldı.", "Registration removed.", "Registrierung entfernt.", "Registro eliminado.", "Inscription supprimée.", "Registro removido.", "Регистрация удалена.", "已取消注册。", "登録を削除しました。", "등록이 제거되었습니다."],
    ["Windows uygulamaların kendini varsayılan yapmasına izin vermez: açılan Windows Ayarları'nda her türe tıklayıp rustview'i seç.", "Windows doesn't let apps make themselves the default: in the Windows Settings that open, click each type and choose rustview.", "Windows erlaubt Apps nicht, sich selbst als Standard festzulegen: In den geöffneten Windows-Einstellungen jeden Typ anklicken und rustview auswählen.", "Windows no permite que las aplicaciones se establezcan como predeterminadas: en la Configuración de Windows que se abre, haz clic en cada tipo y elige rustview.", "Windows ne permet pas aux applications de se définir par défaut\u{a0}: dans les Paramètres Windows qui s’ouvrent, cliquez sur chaque type et choisissez rustview.", "O Windows não deixa que os aplicativos se definam como padrão: nas Configurações do Windows que se abrem, clique em cada tipo e escolha o rustview.", "Windows не разрешает приложениям самим назначать себя по умолчанию: в открывшихся параметрах Windows щёлкните каждый тип и выберите rustview.", "Windows 不允许应用将自己设为默认应用：请在打开的 Windows 设置中点击每种类型，然后选择 rustview。", "Windows では、アプリが自分自身を既定に設定することはできません。開いた Windows の設定で種類を 1 つずつクリックし、rustview を選択してください。", "Windows에서는 앱이 스스로 기본 앱이 될 수 없습니다. 열리는 Windows 설정에서 각 형식을 클릭하고 rustview를 선택하세요."],
    ["Varsayılan uygulama yap", "Make it the default app", "Als Standard-App festlegen", "Establecer como predeterminada", "Définir par défaut", "Tornar aplicativo padrão", "Сделать приложением по умолчанию", "设为默认应用", "既定のアプリにする", "기본 앱으로 설정"],
    ["Windows Ayarları", "Windows Settings", "Windows-Einstellungen", "Configuración de Windows", "Paramètres Windows", "Configurações do Windows", "Параметры Windows", "Windows 设置", "Windows の設定", "Windows 설정"],
    ["Ana sayfada hangi türlerin rustview ile açıldığını gösterir; hepsi rustview'deyken kendiliğinden gizlenir.", "Shows on the home screen which types open with rustview; hides itself once they all do.", "Zeigt auf der Startseite, welche Typen mit rustview öffnen, und verschwindet, sobald es alle tun.", "Muestra en la pantalla de inicio qué tipos se abren con rustview; se oculta sola cuando lo hacen todos.", "Indique sur l’écran d’accueil quels types s’ouvrent avec rustview, et se masque quand c’est le cas de tous.", "Mostra na tela inicial quais tipos abrem com o rustview; some sozinho quando todos abrem.", "Показывает на главном экране, какие типы открывает rustview; исчезает, когда он открывает все.", "在主页上显示哪些类型用 rustview 打开；全部设置完成后会自动隐藏。", "どの種類が rustview で開くかをホーム画面に表示します。すべて設定されると自動的に非表示になります。", "어떤 형식이 rustview로 열리는지 홈 화면에 표시합니다. 모두 설정되면 자동으로 숨겨집니다."],
    ["Hızlı kurulum kartı", "Quick setup card", "Karte „Schnelleinrichtung“", "Tarjeta de configuración rápida", "Carte de configuration rapide", "Cartão de configuração rápida", "Карточка быстрой настройки", "快速设置卡片", "クイック設定カード", "빠른 설정 카드"],
    ["Günde en çok bir kez GitHub'daki son sürüme bakılır. Yenisi indirilir, doğrulanır ve bir sonraki açılışta kullanılır. Kapalıyken rustview kendiliğinden internete bağlanmaz.", "At most once a day rustview checks GitHub for the latest version. A newer one is downloaded, verified and used from the next start. When off, rustview never goes online by itself.", "Höchstens einmal täglich wird auf GitHub nach der neuesten Version gesucht. Eine neuere wird heruntergeladen, geprüft und beim nächsten Start verwendet. Wenn deaktiviert, geht rustview nie von selbst online.", "Como mucho una vez al día se busca la última versión en GitHub. Si hay una más nueva, se descarga, se verifica y se usa en el próximo inicio. Si está desactivado, rustview nunca se conecta a internet por sí solo.", "Au plus une fois par jour, rustview recherche la dernière version sur GitHub. Une version plus récente est téléchargée, vérifiée et utilisée au prochain démarrage. Désactivé, rustview ne se connecte jamais seul à Internet.", "No máximo uma vez por dia, o rustview procura a versão mais recente no GitHub. Uma versão nova é baixada, verificada e usada na próxima abertura. Se desativado, o rustview nunca acessa a internet sozinho.", "Не чаще раза в день rustview проверяет последнюю версию на GitHub. Новая версия загружается, проверяется и заработает при следующем запуске. Если выключить, rustview сам не выходит в интернет.", "rustview 每天最多在 GitHub 上检查一次最新版本。新版本会自动下载并验证，下次启动时生效。关闭后，rustview 绝不会自行连接互联网。", "1 日に最大 1 回、GitHub で最新バージョンを確認します。新しいバージョンはダウンロードと検証の後、次回の起動時から使用されます。オフにすると、rustview が自動的にインターネットに接続することはありません。", "하루에 최대 한 번 GitHub에서 최신 버전을 확인합니다. 새 버전은 다운로드와 검증을 거쳐 다음 실행부터 적용됩니다. 끄면 rustview가 스스로 인터넷에 연결하지 않습니다."],
    ["Güncellemeleri otomatik kur", "Install updates automatically", "Updates automatisch installieren", "Instalar actualizaciones automáticamente", "Installer les mises à jour automatiquement", "Instalar atualizações automaticamente", "Устанавливать обновления автоматически", "自动安装更新", "更新を自動的にインストール", "업데이트 자동 설치"],
    ["Denetleniyor…", "Checking…", "Wird geprüft…", "Comprobando…", "Vérification…", "Verificando…", "Проверка…", "正在检查…", "確認しています…", "확인 중…"],
    ["Yeniden başlat", "Restart", "Neu starten", "Reiniciar", "Redémarrer", "Reiniciar", "Перезапустить", "重新启动", "再起動", "다시 시작"],
    ["Henüz denetlenmedi.", "Not checked yet.", "Noch nicht geprüft.", "Aún no se ha comprobado.", "Pas encore vérifié.", "Ainda não verificado.", "Проверок ещё не было.", "尚未检查。", "まだ確認していません。", "아직 확인하지 않았습니다."],
    ["Sürüm {}", "Version {}", "Version {}", "Versión {}", "Version {}", "Versão {}", "Версия {}", "版本 {}", "バージョン {}", "버전 {}"],
    ["Şimdi denetle", "Check now", "Jetzt prüfen", "Comprobar ahora", "Vérifier maintenant", "Verificar agora", "Проверить сейчас", "立即检查", "今すぐ確認", "지금 확인"],
    ["Sürümler sayfası", "Releases page", "Versionsseite", "Página de versiones", "Page des versions", "Página de versões", "Страница версий", "版本发布页面", "リリース ページ", "릴리스 페이지"],
    ["\"{}\" için sonuçlar", "Results for \"{}\"", "Ergebnisse für „{}“", "Resultados de \"{}\"", "Résultats pour « {} »", "Resultados para \"{}\"", "Результаты для «{}»", "“{}”的搜索结果", "「{}」の検索結果", "\"{}\" 검색 결과"],
    ["Eşleşen ayar yok. Başka bir sözcük dene.", "No matching settings. Try another word.", "Keine passenden Einstellungen. Anderen Begriff versuchen.", "Ninguna configuración coincide. Prueba con otra palabra.", "Aucun paramètre correspondant. Essayez un autre mot.", "Nenhuma configuração encontrada. Tente outra palavra.", "Ничего не найдено. Попробуйте другое слово.", "没有匹配的设置。请换个词试试。", "一致する設定がありません。別の言葉で試してください。", "일치하는 설정이 없습니다. 다른 단어로 검색해 보세요."],
    ["Ayarlar kaydedilemedi: {}", "Couldn't save settings: {}", "Einstellungen konnten nicht gespeichert werden: {}", "No se pudo guardar la configuración: {}", "Impossible d’enregistrer les paramètres\u{a0}: {}", "Não foi possível salvar as configurações: {}", "Не удалось сохранить параметры: {}", "无法保存设置：{}", "設定を保存できませんでした: {}", "설정을 저장할 수 없습니다: {}"],
    ["Dil / Language", "Language", "Sprache / Language", "Idioma / Language", "Langue / Language", "Idioma / Language", "Язык / Language", "语言 / Language", "言語 / Language", "언어 / Language"],
    ["Sistem, Windows'un görüntü dilini izler.", "System follows the Windows display language.", "System folgt der Anzeigesprache von Windows.", "Sistema sigue el idioma para mostrar de Windows.", "Système suit la langue d’affichage de Windows.", "Sistema segue o idioma de exibição do Windows.", "«Системная» — как язык интерфейса Windows.", "“跟随系统”会使用 Windows 的显示语言。", "「システム」は Windows の表示言語に従います。", "시스템은 Windows 표시 언어를 따릅니다."],
    // home.rs
    ["Fotoğraf ve video görüntüleyici", "Photo and video viewer", "Foto- und Videobetrachter", "Visor de fotos y vídeos", "Visionneuse de photos et de vidéos", "Visualizador de fotos e vídeos", "Просмотр фото и видео", "照片和视频查看器", "写真と動画のビューアー", "사진 및 동영상 뷰어"],
    ["Aç", "Open", "Öffnen", "Abrir", "Ouvrir", "Abrir", "Открыть", "打开", "開く", "열기"],
    ["Fotoğraf ya da video aç (Ctrl+O)", "Open a photo or video (Ctrl+O)", "Foto oder Video öffnen (Strg+O)", "Abrir una foto o un vídeo (Ctrl+O)", "Ouvrir une photo ou une vidéo (Ctrl+O)", "Abrir uma foto ou um vídeo (Ctrl+O)", "Открыть фото или видео (Ctrl+O)", "打开照片或视频 (Ctrl+O)", "写真または動画を開く (Ctrl+O)", "사진 또는 동영상 열기 (Ctrl+O)"],
    ["Son açılanlar", "Recent", "Zuletzt geöffnet", "Recientes", "Récents", "Recentes", "Недавние", "最近打开", "最近使用したファイル", "최근 항목"],
    ["Temizle", "Clear", "Leeren", "Borrar", "Effacer", "Limpar", "Очистить", "清除", "クリア", "지우기"],
    ["Listeyi sil (dosyalara dokunulmaz)", "Clear the list (the files stay)", "Liste leeren (die Dateien bleiben)", "Borrar la lista (los archivos no se tocan)", "Effacer la liste (les fichiers restent)", "Limpar a lista (os arquivos não são alterados)", "Очистить список (файлы останутся)", "清除列表（不会影响文件）", "一覧をクリア (ファイルは残ります)", "목록 지우기 (파일은 그대로 유지됩니다)"],
    ["Fotoğrafı ya da videoyu bu pencereye sürükleyip bırakarak da açabilirsin.", "You can also open a photo or video by dragging it onto this window.", "Fotos und Videos lassen sich auch öffnen, indem sie in dieses Fenster gezogen werden.", "También puedes abrir una foto o un vídeo arrastrándolo a esta ventana.", "Vous pouvez aussi ouvrir une photo ou une vidéo en la faisant glisser dans cette fenêtre.", "Você também pode abrir uma foto ou um vídeo arrastando para esta janela.", "Фото или видео можно также открыть, перетащив его в это окно.", "也可以将照片或视频拖到此窗口中打开。", "写真や動画をこのウィンドウにドラッグして開くこともできます。", "사진이나 동영상을 이 창으로 끌어다 놓아 열 수도 있습니다."],
    ["Kayıt yapılamadı: {}", "Couldn't register: {}", "Registrierung fehlgeschlagen: {}", "No se pudo registrar: {}", "Échec de l’inscription\u{a0}: {}", "Não foi possível registrar: {}", "Не удалось зарегистрировать: {}", "无法注册：{}", "登録できませんでした: {}", "등록할 수 없습니다: {}"],
    ["Hızlı kurulum", "Quick setup", "Schnelleinrichtung", "Configuración rápida", "Configuration rapide", "Configuração rápida", "Быстрая настройка", "快速设置", "クイック設定", "빠른 설정"],
    ["Kartı kapat (Ayarlar'dan yeniden açılır)", "Close the card (Settings bring it back)", "Karte schließen (in den Einstellungen wieder einblendbar)", "Cerrar la tarjeta (se recupera en Configuración)", "Fermer la carte (réactivable dans Paramètres)", "Fechar o cartão (volta em Configurações)", "Закрыть карточку (вернуть можно в параметрах)", "关闭卡片（可在设置中重新显示）", "カードを閉じる (設定で再表示できます)", "카드 닫기 (설정에서 다시 표시할 수 있습니다)"],
    ["rustview'i fotoğraf ve videoların varsayılan uygulaması yap. Yeşil olanlar zaten rustview ile açılıyor.", "Make rustview the default app for photos and videos. The green ones already open with rustview.", "rustview als Standard-App für Fotos und Videos festlegen. Die grünen öffnen bereits mit rustview.", "Haz que rustview sea la aplicación predeterminada para fotos y vídeos. Los tipos en verde ya se abren con rustview.", "Faites de rustview l’application par défaut pour les photos et vidéos. Les types en vert s’ouvrent déjà avec rustview.", "Torne o rustview o aplicativo padrão para fotos e vídeos. Os tipos em verde já abrem com o rustview.", "Сделайте rustview приложением по умолчанию для фото и видео. Зелёные типы уже открываются в rustview.", "将 rustview 设为照片和视频的默认应用。绿色的类型已经用 rustview 打开。", "rustview を写真と動画の既定のアプリにしましょう。緑色の種類はすでに rustview で開きます。", "rustview를 사진과 동영상의 기본 앱으로 설정하세요. 초록색 형식은 이미 rustview로 열립니다."],
    ["Varsayılan yap", "Make default", "Als Standard festlegen", "Establecer como predeterminada", "Définir par défaut", "Tornar padrão", "По умолчанию", "设为默认", "既定にする", "기본으로 설정"],
    ["Açılan sayfada her türe tıklayıp rustview'i seç.", "On the page that opens, click each type and choose rustview.", "Auf der geöffneten Seite jeden Typ anklicken und rustview auswählen.", "En la página que se abre, haz clic en cada tipo y elige rustview.", "Sur la page qui s’ouvre, cliquez sur chaque type et choisissez rustview.", "Na página que se abre, clique em cada tipo e escolha o rustview.", "На открывшейся странице щёлкните каждый тип и выберите rustview.", "在打开的页面中点击每种类型，然后选择 rustview。", "開いたページで種類を 1 つずつクリックし、rustview を選択してください。", "열리는 페이지에서 각 형식을 클릭하고 rustview를 선택하세요."],
    ["İlk açılış: Windows varsayılan uygulamayı yalnızca senin seçmene izin verdiği için o sayfa kendiliğinden açıldı.", "First start: Windows only lets you choose the default app yourself, so that page opened by itself.", "Erster Start: Windows lässt die Standard-App nur von Hand festlegen, daher wurde diese Seite automatisch geöffnet.", "Primer inicio: Windows solo te deja elegir a ti la aplicación predeterminada, por eso esa página se abrió sola.", "Premier démarrage\u{a0}: Windows vous laisse seul choisir l’application par défaut, c’est pourquoi cette page s’est ouverte automatiquement.", "Primeira abertura: o Windows só deixa você mesmo escolher o aplicativo padrão, por isso essa página se abriu sozinha.", "Первый запуск: Windows позволяет выбрать приложение по умолчанию только вам, поэтому эта страница открылась сама.", "首次启动：Windows 只允许由您本人选择默认应用，因此自动打开了该页面。", "初回起動: 既定のアプリはユーザー自身しか選択できないため、Windows のページを自動的に開きました。", "첫 실행: Windows에서는 사용자만 기본 앱을 선택할 수 있으므로 해당 페이지가 자동으로 열렸습니다."],
    // tools.rs and edit.rs: the edit panel
    ["Kırp", "Crop", "Zuschneiden", "Recortar", "Rogner", "Cortar", "Обрезка", "裁剪", "トリミング", "자르기"],
    ["İyileştir", "Adjust", "Anpassen", "Ajustar", "Ajuster", "Ajustar", "Коррекция", "调整", "調整", "조정"],
    ["Filtreler", "Filters", "Filter", "Filtros", "Filtres", "Filtros", "Фильтры", "滤镜", "フィルター", "필터"],
    ["Bulanık", "Blur", "Unschärfe", "Desenfoque", "Flou", "Desfoque", "Размытие", "模糊", "ぼかし", "흐리게"],
    ["Ekle", "Add", "Einfügen", "Agregar", "Ajouter", "Adicionar", "Вставка", "添加", "追加", "추가"],
    ["Yoğunluk", "Intensity", "Intensität", "Intensidad", "Intensité", "Intensidade", "Интенсивность", "强度", "強さ", "강도"],
    ["Uygula", "Apply", "Anwenden", "Aplicar", "Appliquer", "Aplicar", "Применить", "应用", "適用", "적용"],
    ["Önce fotoğrafın üzerinde sürükleyerek bir alan seç", "First select an area by dragging on the photo", "Zuerst auf dem Foto einen Bereich aufziehen", "Primero arrastra sobre la foto para seleccionar un área", "Sélectionnez d’abord une zone en faisant glisser sur la photo", "Primeiro arraste sobre a foto para selecionar uma área", "Сначала выделите область, проведя по фото", "请先在照片上拖动以选择区域", "先に写真の上をドラッグして範囲を選択してください", "먼저 사진 위에서 끌어 영역을 선택하세요"],
    ["Işık", "Light", "Licht", "Luz", "Lumière", "Luz", "Свет", "光线", "ライト", "조명"],
    ["Parlaklık", "Brightness", "Helligkeit", "Brillo", "Luminosité", "Brilho", "Яркость", "亮度", "明るさ", "밝기"],
    ["Pozlama", "Exposure", "Belichtung", "Exposición", "Exposition", "Exposição", "Экспозиция", "曝光", "露出", "노출"],
    ["Karşıtlık", "Contrast", "Kontrast", "Contraste", "Contraste", "Contraste", "Контраст", "对比度", "コントラスト", "대비"],
    ["Parlak alanlar", "Highlights", "Lichter", "Luces", "Hautes lumières", "Realces", "Светлые участки", "高光", "ハイライト", "밝은 영역"],
    ["Gölgeler", "Shadows", "Tiefen", "Sombras", "Ombres", "Sombras", "Тени", "阴影", "シャドウ", "어두운 영역"],
    ["Vinyet", "Vignette", "Vignette", "Viñeta", "Vignette", "Vinheta", "Виньетка", "晕影", "周辺光量", "비네트"],
    ["Renk", "Color", "Farbe", "Color", "Couleur", "Cor", "Цвет", "颜色", "カラー", "색"],
    ["Doygunluk", "Saturation", "Sättigung", "Saturación", "Saturation", "Saturação", "Насыщенность", "饱和度", "彩度", "채도"],
    ["Sıcaklık", "Warmth", "Wärme", "Calidez", "Chaleur", "Calor", "Теплота", "色温", "暖かさ", "온도"],
    ["Ton", "Tint", "Tönung", "Matiz", "Teinte", "Matiz", "Оттенок", "色调", "色合い", "색조"],
    ["Ayrıntı", "Detail", "Details", "Detalle", "Détail", "Detalhe", "Детали", "细节", "ディテール", "세부 정보"],
    ["Keskinlik", "Sharpness", "Schärfe", "Nitidez", "Netteté", "Nitidez", "Резкость", "锐度", "シャープネス", "선명도"],
    ["Çift tıklamak sürgüyü sıfırlar.", "Double-click a slider to reset it.", "Doppelklick setzt einen Regler zurück.", "Haz doble clic en un control deslizante para restablecerlo.", "Double-cliquez sur un curseur pour le réinitialiser.", "Clique duas vezes em um controle para redefini-lo.", "Двойной щелчок сбрасывает ползунок.", "双击滑块可将其重置。", "スライダーをダブルクリックするとリセットされます。", "슬라이더를 두 번 클릭하면 초기화됩니다."],
    ["Sıfırla", "Reset", "Zurücksetzen", "Restablecer", "Réinitialiser", "Redefinir", "Сбросить", "重置", "リセット", "초기화"],
    ["Bulanıklaştır", "Blur", "Weichzeichnen", "Desenfocar", "Flouter", "Desfocar", "Размыть", "模糊", "ぼかし", "흐리게"],
    ["Alan seçersen yalnızca orası, seçmezsen fotoğrafın tümü bulanıklaşır.", "With an area selected only that part is blurred, otherwise the whole photo.", "Mit einer Auswahl wird nur dieser Bereich weichgezeichnet, sonst das ganze Foto.", "Si seleccionas un área, solo se desenfoca esa parte; si no, toda la foto.", "Avec une zone sélectionnée, seule celle-ci est floutée, sinon toute la photo.", "Com uma área selecionada, só ela é desfocada; sem seleção, a foto inteira.", "Если выделена область, размывается только она, иначе всё фото.", "如果选择了区域，则只模糊该区域，否则模糊整张照片。", "範囲を選択するとその部分だけ、選択しないと写真全体がぼやけます。", "영역을 선택하면 그 부분만, 선택하지 않으면 사진 전체가 흐려집니다."],
    ["Güç", "Strength", "Stärke", "Intensidad", "Intensité", "Força", "Сила", "强度", "強さ", "세기"],
    ["Seçimi bulanıklaştır", "Blur selection", "Auswahl weichzeichnen", "Desenfocar la selección", "Flouter la sélection", "Desfocar seleção", "Размыть выделение", "模糊所选区域", "選択範囲をぼかす", "선택 영역 흐리게"],
    ["Tümünü bulanıklaştır", "Blur whole photo", "Ganzes Foto weichzeichnen", "Desenfocar toda la foto", "Flouter toute la photo", "Desfocar a foto inteira", "Размыть всё фото", "模糊整张照片", "写真全体をぼかす", "사진 전체 흐리게"],
    ["Mozaik", "Mosaic", "Mosaik", "Mosaico", "Mosaïque", "Mosaico", "Мозаика", "马赛克", "モザイク", "모자이크"],
    ["Plaka ya da yüz gibi seçili alanı karelere böler.", "Splits the selected area, such as a license plate or a face, into squares.", "Zerlegt den ausgewählten Bereich, etwa ein Kennzeichen oder ein Gesicht, in Quadrate.", "Divide en cuadrados el área seleccionada, como una matrícula o una cara.", "Divise la zone sélectionnée, comme une plaque ou un visage, en carrés.", "Divide em quadrados a área selecionada, como uma placa ou um rosto.", "Разбивает на квадраты выделенную область, например номер машины или лицо.", "将车牌或人脸等所选区域变成方块。", "ナンバー プレートや顔など、選択した範囲を四角いブロックに変えます。", "번호판이나 얼굴 같은 선택 영역을 사각형으로 나눕니다."],
    ["Kare boyu", "Block size", "Blockgröße", "Tamaño del bloque", "Taille des blocs", "Tamanho do bloco", "Размер блока", "方块大小", "ブロックのサイズ", "블록 크기"],
    ["Seçimi mozaikle", "Pixelate selection", "Auswahl verpixeln", "Pixelar la selección", "Pixéliser la sélection", "Pixelar seleção", "Пикселизировать выделение", "为所选区域打码", "選択範囲にモザイク", "선택 영역 모자이크"],
    ["Yazı", "Text", "Text", "Texto", "Texte", "Texto", "Текст", "文字", "テキスト", "텍스트"],
    ["Önce eklenecek yeri seç. Yazının boyu seçtiğin alanın yüksekliği kadar olur ve eklemeden önce fotoğrafta görünür.", "First select where it goes. The text is as tall as the selection and shows on the photo before you add it.", "Zuerst die Stelle auswählen. Der Text wird so hoch wie die Auswahl und erscheint schon vor dem Einfügen auf dem Foto.", "Primero selecciona dónde va. El texto mide lo mismo que el alto de la selección y se ve en la foto antes de agregarlo.", "Sélectionnez d’abord l’emplacement. Le texte prend la hauteur de la sélection et s’affiche sur la photo avant d’être ajouté.", "Primeiro selecione o lugar. O texto fica da altura da seleção e aparece na foto antes de ser adicionado.", "Сначала выделите место. Высота текста равна высоте выделения, и он виден на фото ещё до вставки.", "请先选择位置。文字高度与所选区域相同，添加前即可在照片上预览。", "先に位置を選択してください。文字の高さは選択範囲と同じになり、追加する前に写真の上で確認できます。", "먼저 위치를 선택하세요. 텍스트 높이는 선택 영역과 같으며 추가하기 전에 사진 위에 표시됩니다."],
    ["Yazı rengi", "Text color", "Textfarbe", "Color del texto", "Couleur du texte", "Cor do texto", "Цвет текста", "文字颜色", "文字の色", "텍스트 색"],
    ["Yazıyı ekle", "Add text", "Text einfügen", "Agregar texto", "Ajouter le texte", "Adicionar texto", "Вставить текст", "添加文字", "テキストを追加", "텍스트 추가"],
    ["Segoe UI yazı tipi bulunamadı", "Couldn't find the Segoe UI font", "Schriftart Segoe UI nicht gefunden", "No se encontró la fuente Segoe UI", "Police Segoe UI introuvable", "Fonte Segoe UI não encontrada", "Шрифт Segoe UI не найден", "找不到 Segoe UI 字体", "Segoe UI フォントが見つかりません", "Segoe UI 글꼴을 찾을 수 없습니다"],
    ["Seçili alana sığacak biçimde, oranı bozulmadan eklenir.", "Added to fit the selection, keeping its proportions.", "Wird passend zur Auswahl eingefügt, ohne verzerrt zu werden.", "Se agrega ajustada a la selección, sin deformarse.", "Ajoutée à la taille de la sélection, sans déformation.", "É adicionada para caber na seleção, sem distorcer.", "Вставляется по размеру выделения с сохранением пропорций.", "按所选区域的大小添加，并保持比例。", "縦横比を保ったまま、選択範囲に収まるように追加されます。", "비율을 유지한 채 선택 영역에 맞게 추가됩니다."],
    ["Resim ekle", "Add image", "Bild einfügen", "Agregar imagen", "Ajouter une image", "Adicionar imagem", "Вставить изображение", "添加图片", "画像を追加", "이미지 추가"],
    ["Açılamadı: {}", "Couldn't open: {}", "Öffnen fehlgeschlagen: {}", "No se pudo abrir: {}", "Impossible d’ouvrir\u{a0}: {}", "Não foi possível abrir: {}", "Не удалось открыть: {}", "无法打开：{}", "開けませんでした: {}", "열 수 없습니다: {}"],
    ["Canlı", "Vivid", "Lebhaft", "Vívido", "Éclatant", "Vívido", "Яркий", "鲜明", "鮮やか", "생생하게"],
    ["Sıcak", "Warm", "Warm", "Cálido", "Chaud", "Quente", "Тёплый", "暖色", "暖色", "따뜻하게"],
    ["Soğuk", "Cool", "Kühl", "Frío", "Froid", "Frio", "Холодный", "冷色", "寒色", "차갑게"],
    ["Siyah Beyaz", "Black & white", "Schwarzweiß", "Blanco y negro", "Noir et blanc", "Preto e branco", "Чёрно-белый", "黑白", "白黒", "흑백"],
    ["Sepya", "Sepia", "Sepia", "Sepia", "Sépia", "Sépia", "Сепия", "棕褐色", "セピア", "세피아"],
    ["Soluk", "Faded", "Verblasst", "Desvaído", "Délavé", "Desbotado", "Блёклый", "褪色", "色あせ", "바랜 색"],
    ["Dramatik", "Dramatic", "Dramatisch", "Dramático", "Dramatique", "Dramático", "Драма", "戏剧", "ドラマチック", "극적으로"],
    ["Mat", "Matte", "Matt", "Mate", "Mat", "Fosco", "Матовый", "哑光", "マット", "무광"],
    ["Altın", "Golden", "Golden", "Dorado", "Doré", "Dourado", "Золотой", "金色", "ゴールデン", "황금빛"],
    ["Kırp ve düzleştir", "Crop and straighten", "Zuschneiden und begradigen", "Recortar y enderezar", "Rogner et redresser", "Cortar e endireitar", "Обрезка и выравнивание", "裁剪和拉直", "トリミングと傾き補正", "자르기 및 수평 맞춤"],
    ["Köşelerden ya da kenarlardan sürükleyerek kırp. Sağ tuşla sürüklemek fotoğrafı kaydırır, Esc seçimi bırakır.", "Drag the corners or edges to crop. Dragging with the right button moves the photo, Esc clears the selection.", "Zum Zuschneiden Ecken oder Kanten ziehen. Ziehen mit der rechten Maustaste verschiebt das Foto, Esc hebt die Auswahl auf.", "Arrastra las esquinas o los bordes para recortar. Arrastrar con el botón derecho mueve la foto y Esc quita la selección.", "Faites glisser les coins ou les bords pour rogner. Glisser avec le bouton droit déplace la photo, Échap annule la sélection.", "Arraste os cantos ou as bordas para cortar. Arrastar com o botão direito move a foto, Esc limpa a seleção.", "Тяните за углы или края, чтобы обрезать. Правой кнопкой можно сдвинуть фото, Esc снимает выделение.", "拖动边角或边缘进行裁剪。按住右键拖动可移动照片，按 Esc 可取消选择。", "角や辺をドラッグしてトリミングします。右ボタンでドラッグすると写真が移動し、Esc で選択を解除します。", "모서리나 가장자리를 끌어 자릅니다. 오른쪽 단추로 끌면 사진이 이동하고 Esc 키를 누르면 선택이 해제됩니다."],
    ["Düzleştir", "Straighten", "Begradigen", "Enderezar", "Redresser", "Endireitar", "Выровнять", "拉直", "傾き補正", "수평 맞춤"],
    ["En boy oranı", "Aspect ratio", "Seitenverhältnis", "Relación de aspecto", "Proportions", "Proporção", "Пропорции", "宽高比", "縦横比", "가로세로 비율"],
    ["Döndür ve çevir", "Rotate and flip", "Drehen und spiegeln", "Girar y voltear", "Pivoter et retourner", "Girar e inverter", "Поворот и отражение", "旋转和翻转", "回転と反転", "회전 및 대칭"],
    ["Sola döndür", "Rotate left", "Links drehen", "Girar a la izq.", "Pivoter à gauche", "Girar à esquerda", "Повернуть влево", "向左旋转", "左に回転", "왼쪽으로 회전"],
    ["Yatay çevir", "Flip horizontal", "Horiz. spiegeln", "Voltear horiz.", "Retourner horiz.", "Inverter horiz.", "По горизонтали", "水平翻转", "左右反転", "좌우 대칭"],
    ["Dikey çevir", "Flip vertical", "Vert. spiegeln", "Voltear vert.", "Retourner vert.", "Inverter vert.", "По вертикали", "垂直翻转", "上下反転", "상하 대칭"],
    ["Yeniden boyutlandır", "Resize", "Größe ändern", "Cambiar tamaño", "Redimensionner", "Redimensionar", "Изменить размер", "调整大小", "サイズ変更", "크기 조정"],
    ["Yüzde", "Percent", "Prozent", "Porcentaje", "Pourcentage", "Porcentagem", "Проценты", "百分比", "パーセント", "백분율"],
    ["En boy oranını koru", "Keep aspect ratio", "Seitenverhältnis beibehalten", "Mantener la relación de aspecto", "Conserver les proportions", "Manter a proporção", "Сохранять пропорции", "保持宽高比", "縦横比を維持", "가로세로 비율 유지"],
    ["Oranı koru", "Keep ratio", "Proportional", "Proporción", "Proportions", "Proporcional", "Пропорции", "保持比例", "比率を維持", "비율 유지"],
    ["Boyutlandır", "Resize", "Größe ändern", "Cambiar tamaño", "Redimensionner", "Redimensionar", "Изменить размер", "调整大小", "サイズ変更", "크기 조정"],
    // menu.rs: the info panel and the right-click menu
    ["Bilgi (I)", "Info (I)", "Info (I)", "Información (I)", "Informations (I)", "Informações (I)", "Сведения (I)", "信息 (I)", "情報 (I)", "정보 (I)"],
    ["Bilgi", "Info", "Info", "Información", "Informations", "Informações", "Сведения", "信息", "情報", "정보"],
    ["Dosya", "File", "Datei", "Archivo", "Fichier", "Arquivo", "Файл", "文件", "ファイル", "파일"],
    ["Ad", "Name", "Name", "Nombre", "Nom", "Nome", "Имя", "名称", "名前", "이름"],
    ["Klasör", "Folder", "Ordner", "Carpeta", "Dossier", "Pasta", "Папка", "文件夹", "フォルダー", "폴더"],
    ["Dosya boyutu", "File size", "Dateigröße", "Tamaño del archivo", "Taille du fichier", "Tamanho do arquivo", "Размер файла", "文件大小", "ファイル サイズ", "파일 크기"],
    ["Ölçüler", "Dimensions", "Abmessungen", "Dimensiones", "Dimensions", "Dimensões", "Размеры", "尺寸", "寸法", "치수"],
    ["Değiştirilme tarihi", "Date modified", "Änderungsdatum", "Fecha de modificación", "Date de modification", "Data de modificação", "Дата изменения", "修改日期", "更新日時", "수정한 날짜"],
    ["Bu dosyada kamera bilgisi yok.", "This file has no camera information.", "Diese Datei enthält keine Kamerainformationen.", "Este archivo no tiene información de la cámara.", "Ce fichier ne contient aucune information d’appareil photo.", "Este arquivo não tem informações da câmera.", "В этом файле нет данных камеры.", "此文件没有相机信息。", "このファイルにはカメラ情報がありません。", "이 파일에는 카메라 정보가 없습니다."],
    ["Bu dosya türünün kamera bilgisi okunamıyor.", "Camera information can't be read from this file type.", "Kamerainformationen können bei diesem Dateityp nicht gelesen werden.", "No se puede leer la información de la cámara de este tipo de archivo.", "Les informations d’appareil photo de ce type de fichier ne peuvent pas être lues.", "Não é possível ler as informações da câmera neste tipo de arquivo.", "Данные камеры в файлах этого типа прочитать нельзя.", "无法读取此文件类型的相机信息。", "この種類のファイルのカメラ情報は読み取れません。", "이 파일 형식의 카메라 정보는 읽을 수 없습니다."],
    ["Patladı", "Fired", "Ausgelöst", "Disparado", "Déclenché", "Disparado", "Сработала", "已闪光", "発光", "터짐"],
    ["Patlamadı", "Did not fire", "Nicht ausgelöst", "No disparado", "Non déclenché", "Não disparado", "Не сработала", "未闪光", "非発光", "터지지 않음"],
    ["Çekim tarihi", "Date taken", "Aufnahmedatum", "Fecha de captura", "Date de prise de vue", "Data da foto", "Дата съёмки", "拍摄日期", "撮影日時", "찍은 날짜"],
    ["Kamera", "Camera", "Kamera", "Cámara", "Appareil photo", "Câmera", "Камера", "相机", "カメラ", "카메라"],
    ["Objektif", "Lens", "Objektiv", "Objetivo", "Objectif", "Lente", "Объектив", "镜头", "レンズ", "렌즈"],
    ["Pozlama süresi", "Exposure time", "Belichtungszeit", "Tiempo de exposición", "Temps d’exposition", "Tempo de exposição", "Выдержка", "曝光时间", "露出時間", "노출 시간"],
    ["Diyafram", "Aperture", "Blende", "Apertura", "Ouverture", "Abertura", "Диафрагма", "光圈", "絞り値", "조리개"],
    ["Odak uzaklığı", "Focal length", "Brennweite", "Distancia focal", "Focale", "Distância focal", "Фокусное расстояние", "焦距", "焦点距離", "초점 거리"],
    ["Flaş", "Flash", "Blitz", "Flash", "Flash", "Flash", "Вспышка", "闪光灯", "フラッシュ", "플래시"],
    ["Çekildiği yer", "Location", "Aufnahmeort", "Ubicación", "Lieu de prise de vue", "Local", "Место съёмки", "拍摄地点", "撮影場所", "촬영 위치"],
    ["Enlem, boylam", "Latitude, longitude", "Breite, Länge", "Latitud, longitud", "Latitude, longitude", "Latitude, longitude", "Широта, долгота", "纬度、经度", "緯度、経度", "위도, 경도"],
    ["Kopyala", "Copy", "Kopieren", "Copiar", "Copier", "Copiar", "Копировать", "复制", "コピー", "복사"],
    ["Yolu kopyala", "Copy path", "Pfad kopieren", "Copiar ruta", "Copier le chemin d’accès", "Copiar caminho", "Копировать путь", "复制路径", "パスをコピー", "경로 복사"],
    ["Klasörde göster", "Show in folder", "Im Ordner anzeigen", "Mostrar en la carpeta", "Afficher dans le dossier", "Mostrar na pasta", "Показать в папке", "在文件夹中显示", "フォルダーで表示", "폴더에서 보기"],
    ["Duvar kâğıdı yap", "Set as desktop background", "Als Desktophintergrund festlegen", "Establecer como fondo de escritorio", "Définir comme arrière-plan du Bureau", "Definir como plano de fundo", "Сделать фоном рабочего стола", "设为桌面背景", "デスクトップの背景に設定", "바탕 화면 배경으로 설정"],
    ["Duvar kâğıdı ayarlandı", "Desktop background set", "Desktophintergrund festgelegt", "Fondo de escritorio establecido", "Arrière-plan du Bureau défini", "Plano de fundo definido", "Фон рабочего стола установлен", "已设为桌面背景", "デスクトップの背景に設定しました", "바탕 화면 배경으로 설정됨"],
    ["Duvar kâğıdı ayarlanamadı: {}", "Couldn't set the desktop background: {}", "Desktophintergrund konnte nicht festgelegt werden: {}", "No se pudo establecer el fondo de escritorio: {}", "Impossible de définir l’arrière-plan du Bureau\u{a0}: {}", "Não foi possível definir o plano de fundo: {}", "Не удалось установить фон рабочего стола: {}", "无法设置桌面背景：{}", "デスクトップの背景を設定できませんでした: {}", "바탕 화면 배경을 설정할 수 없습니다: {}"],
    ["bu boyut çok büyük","this size is too large", "diese Größe ist zu groß", "este tamaño es demasiado grande", "cette taille est trop grande", "este tamanho é grande demais", "этот размер слишком большой", "此尺寸太大", "このサイズは大きすぎます", "크기가 너무 큽니다"],
    // video.rs
    ["dosya bulunamadı, bozuk ya da okunamıyor", "the file is missing, damaged or unreadable", "die Datei fehlt, ist beschädigt oder nicht lesbar", "el archivo no existe, está dañado o no se puede leer", "le fichier est introuvable, endommagé ou illisible", "o arquivo não existe, está danificado ou não pode ser lido", "файл не найден, повреждён или не читается", "文件不存在、已损坏或无法读取", "ファイルが見つからないか、破損しているか、読み取れません", "파일이 없거나 손상되었거나 읽을 수 없습니다"],
    ["dosyada oynatılacak görüntü ya da ses yok", "the file has no picture or sound to play", "die Datei enthält kein abspielbares Bild oder Audio", "el archivo no tiene imagen ni sonido que reproducir", "le fichier ne contient ni image ni son à lire", "o arquivo não tem imagem nem som para reproduzir", "в файле нет ни изображения, ни звука", "文件中没有可播放的画面或声音", "再生できる映像も音声もファイルに含まれていません", "파일에 재생할 영상이나 소리가 없습니다"],
    ["bu dosya biçimi tanınmadı", "this file format wasn't recognized", "dieses Dateiformat wurde nicht erkannt", "no se reconoce este formato de archivo", "ce format de fichier n’est pas reconnu", "este formato de arquivo não foi reconhecido", "этот формат файла не распознан", "无法识别此文件格式", "このファイル形式を認識できませんでした", "인식할 수 없는 파일 형식입니다"],
    ["Video açılamadı: {}", "Couldn't open the video: {}", "Video konnte nicht geöffnet werden: {}", "No se pudo abrir el vídeo: {}", "Impossible d’ouvrir la vidéo\u{a0}: {}", "Não foi possível abrir o vídeo: {}", "Не удалось открыть видео: {}", "无法打开视频：{}", "動画を開けませんでした: {}", "동영상을 열 수 없습니다: {}"],
    ["Kare kaydedilemedi: {}", "Couldn't save the frame: {}", "Bild konnte nicht gespeichert werden: {}", "No se pudo guardar el fotograma: {}", "Impossible d’enregistrer l’image\u{a0}: {}", "Não foi possível salvar o quadro: {}", "Не удалось сохранить кадр: {}", "无法保存画面：{}", "フレームを保存できませんでした: {}", "프레임을 저장할 수 없습니다: {}"],
    ["Parça {}", "Track {}", "Spur {}", "Pista {}", "Piste {}", "Faixa {}", "Дорожка {}", "轨道 {}", "トラック {}", "트랙 {}"],
    ["Duraklat (Boşluk)", "Pause (Space)", "Pause (Leertaste)", "Pausar (Espacio)", "Pause (Espace)", "Pausar (Espaço)", "Пауза (Пробел)", "暂停（空格）", "一時停止 (スペース)", "일시 중지 (스페이스바)"],
    ["Oynat (Boşluk)", "Play (Space)", "Wiedergabe (Leertaste)", "Reproducir (Espacio)", "Lecture (Espace)", "Reproduzir (Espaço)", "Воспроизвести (Пробел)", "播放（空格）", "再生 (スペース)", "재생 (스페이스바)"],
    ["Kaldığın yerden devam ediliyor: {}", "Resuming at {}", "Fortsetzen bei {}", "Reanudando en {}", "Reprise à {}", "Continuando em {}", "Продолжаем с {}", "从 {} 继续播放", "{} から再開します", "{}부터 이어서 재생합니다"],
    ["Kalan süreyi göster", "Show time remaining", "Restzeit anzeigen", "Mostrar tiempo restante", "Afficher le temps restant", "Mostrar tempo restante", "Показать оставшееся время", "显示剩余时间", "残り時間を表示", "남은 시간 표시"],
    ["Toplam süreyi göster", "Show total length", "Gesamtdauer anzeigen", "Mostrar duración total", "Afficher la durée totale", "Mostrar duração total", "Показать общую длительность", "显示总时长", "全体の長さを表示", "전체 길이 표시"],
    ["Klasörde başka fotoğraf ya da video yok", "No other photos or videos in this folder", "Keine weiteren Fotos oder Videos in diesem Ordner", "No hay más fotos ni vídeos en esta carpeta", "Aucune autre photo ou vidéo dans ce dossier", "Não há outras fotos ou vídeos nesta pasta", "В этой папке больше нет фото и видео", "此文件夹中没有其他照片或视频", "このフォルダーに他の写真や動画はありません", "이 폴더에 다른 사진이나 동영상이 없습니다"],
    ["10 sn geri (J)", "Back 10 s (J)", "10 Sek. zurück (J)", "Retroceder 10 s (J)", "Reculer de 10\u{a0}s (J)", "Voltar 10 s (J)", "Назад на 10 с (J)", "后退 10 秒 (J)", "10 秒戻る (J)", "10초 뒤로 (J)"],
    ["Önceki dosya (PageUp)", "Previous file (Page Up)", "Vorherige Datei (Bild auf)", "Archivo anterior (RePág)", "Fichier précédent (Pg préc)", "Arquivo anterior (Page Up)", "Предыдущий файл (Page Up)", "上一个文件 (Page Up)", "前のファイル (Page Up)", "이전 파일 (Page Up)"],
    ["30 sn ileri (L)", "Forward 30 s (L)", "30 Sek. vor (L)", "Avanzar 30 s (L)", "Avancer de 30\u{a0}s (L)", "Avançar 30 s (L)", "Вперёд на 30 с (L)", "前进 30 秒 (L)", "30 秒進む (L)", "30초 앞으로 (L)"],
    ["Sonraki dosya (PageDown)", "Next file (Page Down)", "Nächste Datei (Bild ab)", "Archivo siguiente (AvPág)", "Fichier suivant (Pg suiv)", "Próximo arquivo (Page Down)", "Следующий файл (Page Down)", "下一个文件 (Page Down)", "次のファイル (Page Down)", "다음 파일 (Page Down)"],
    ["Tekrarı kapat", "Turn off repeat", "Wiederholung aus", "Desactivar repetición", "Désactiver la répétition", "Desativar repetição", "Выключить повтор", "关闭循环播放", "リピートをオフ", "반복 끄기"],
    ["Tekrarla", "Repeat", "Wiederholen", "Repetir", "Répéter", "Repetir", "Повторять", "循环播放", "リピート", "반복"],
    ["Diğer", "More", "Mehr", "Más", "Plus", "Mais", "Ещё", "更多", "その他", "더 보기"],
    ["Kareyi kaydet", "Save frame", "Bild speichern", "Guardar fotograma", "Enregistrer l’image", "Salvar quadro", "Сохранить кадр", "保存当前画面", "フレームを保存", "프레임 저장"],
    ["Videoyu döndür", "Rotate video", "Video drehen", "Girar vídeo", "Faire pivoter la vidéo", "Girar vídeo", "Повернуть видео", "旋转视频", "動画を回転", "동영상 회전"],
    ["Delete", "Delete", "Entf", "Supr", "Suppr", "Delete", "Delete", "Delete", "Delete", "Delete"],
    ["Tam ekrandan çık (F)", "Exit full screen (F)", "Vollbild beenden (F)", "Salir de pantalla completa (F)", "Quitter le plein écran (F)", "Sair da tela cheia (F)", "Выйти из полноэкранного режима (F)", "退出全屏 (F)", "全画面表示を終了 (F)", "전체 화면 종료 (F)"],
    ["Tam ekran (F)", "Full screen (F)", "Vollbild (F)", "Pantalla completa (F)", "Plein écran (F)", "Tela cheia (F)", "Во весь экран (F)", "全屏 (F)", "全画面表示 (F)", "전체 화면 (F)"],
    ["Oynatma hızı ([ ve ])", "Playback speed ([ and ])", "Wiedergabegeschwindigkeit ([ und ])", "Velocidad de reproducción ([ y ])", "Vitesse de lecture ([ et ])", "Velocidade de reprodução ([ e ])", "Скорость воспроизведения ([ и ])", "播放速度（[ 和 ]）", "再生速度 ([ と ])", "재생 속도 ([ 및 ])"],
    ["Altyazı", "Subtitles", "Untertitel", "Subtítulos", "Sous-titres", "Legendas", "Субтитры", "字幕", "字幕", "자막"],
    ["Ses parçası", "Audio track", "Audiospur", "Pista de audio", "Piste audio", "Faixa de áudio", "Звуковая дорожка", "音轨", "音声トラック", "오디오 트랙"],
    ["Kapalı", "Off", "Aus", "Desactivados", "Désactivés", "Desativadas", "Выключены", "关闭", "オフ", "끔"],
    ["Dosyadan ekle…", "Add from file…", "Aus Datei hinzufügen…", "Agregar desde archivo…", "Ajouter depuis un fichier…", "Adicionar de um arquivo…", "Добавить из файла…", "从文件添加…", "ファイルから追加…", "파일에서 추가…"],
    ["Konum", "Position", "Position", "Posición", "Position", "Posição", "Позиция", "位置", "再生位置", "재생 위치"],
    ["Sesi aç (M)", "Unmute (M)", "Ton ein (M)", "Activar sonido (M)", "Activer le son (M)", "Ativar som (M)", "Включить звук (M)", "取消静音 (M)", "ミュート解除 (M)", "음소거 해제 (M)"],
    ["Sesi kapat (M)", "Mute (M)", "Stummschalten (M)", "Silenciar (M)", "Couper le son (M)", "Desativar som (M)", "Выключить звук (M)", "静音 (M)", "ミュート (M)", "음소거 (M)"],
    ["Ses düzeyi", "Volume", "Lautstärke", "Volumen", "Volume", "Volume", "Громкость", "音量", "音量", "볼륨"],
    ["Bu video açılamadı", "Couldn't open this video", "Dieses Video konnte nicht geöffnet werden", "No se pudo abrir este vídeo", "Impossible d’ouvrir cette vidéo", "Não foi possível abrir este vídeo", "Не удалось открыть это видео", "无法打开此视频", "この動画を開けませんでした", "이 동영상을 열 수 없습니다"],
    ["{}. Oklarla başka bir dosyaya geçebilir ya da yenisini açabilirsin.", "{}. Use the arrow keys to go to another file, or open a new one.", "{}. Mit den Pfeiltasten zu einer anderen Datei wechseln oder eine neue öffnen.", "{}. Usa las flechas para ir a otro archivo o abre uno nuevo.", "{}. Utilisez les flèches pour passer à un autre fichier ou ouvrez-en un nouveau.", "{}. Use as setas para ir a outro arquivo ou abra um novo.", "{}. Перейдите к другому файлу стрелками или откройте новый.", "{}。请用方向键切换到其他文件，或打开新文件。", "{}。矢印キーで別のファイルに移動するか、新しいファイルを開いてください。", "{}. 화살표 키로 다른 파일로 이동하거나 새 파일을 여세요."],
    ["Video oynatılamıyor: libmpv-2.dll yüklenemedi. Fotoğraflar çalışmaya devam eder.", "Videos can't play: libmpv-2.dll couldn't be loaded. Photos still work.", "Videos können nicht abgespielt werden: libmpv-2.dll konnte nicht geladen werden. Fotos funktionieren weiterhin.", "No se pueden reproducir vídeos: no se pudo cargar libmpv-2.dll. Las fotos siguen funcionando.", "Impossible de lire les vidéos\u{a0}: libmpv-2.dll n’a pas pu être chargée. Les photos fonctionnent toujours.", "Não é possível reproduzir vídeos: libmpv-2.dll não pôde ser carregada. As fotos continuam funcionando.", "Видео не воспроизводится: не удалось загрузить libmpv-2.dll. Фото по-прежнему открываются.", "无法播放视频：无法加载 libmpv-2.dll。照片仍可正常使用。", "動画を再生できません: libmpv-2.dll を読み込めませんでした。写真は引き続き使用できます。", "동영상을 재생할 수 없습니다: libmpv-2.dll을 불러올 수 없습니다. 사진은 계속 사용할 수 있습니다."],
    ["video karesi", "video frame", "Videobild", "fotograma de vídeo", "image vidéo", "quadro de vídeo", "кадр видео", "视频画面", "動画のフレーム", "동영상 프레임"],
    ["Kare kaydedildi: {}", "Frame saved: {}", "Bild gespeichert: {}", "Fotograma guardado: {}", "Image enregistrée\u{a0}: {}", "Quadro salvo: {}", "Кадр сохранён: {}", "画面已保存：{}", "フレームを保存しました: {}", "프레임 저장됨: {}"],
    ["OpenGL yok", "No OpenGL", "Kein OpenGL", "No hay OpenGL", "OpenGL indisponible", "OpenGL indisponível", "Нет OpenGL", "没有 OpenGL", "OpenGL がありません", "OpenGL 없음"],
    // video.rs: the lossless cut
    ["Başlangıcı işaretle", "Mark start", "Anfang markieren", "Marcar inicio", "Marquer le début", "Marcar início", "Отметить начало", "标记起点", "開始位置をマーク", "시작 지점 표시"],
    ["Bitişi işaretle", "Mark end", "Ende markieren", "Marcar el final", "Marquer la fin", "Marcar fim", "Отметить конец", "标记终点", "終了位置をマーク", "끝 지점 표시"],
    ["Kesiti kaydet", "Save clip", "Ausschnitt speichern", "Guardar fragmento", "Enregistrer l’extrait", "Salvar trecho", "Сохранить фрагмент", "保存片段", "クリップを保存", "클립 저장"],
    ["Kesiti iptal et", "Cancel saving clip", "Speichern abbrechen", "Cancelar guardado", "Annuler l’enregistrement", "Cancelar gravação do trecho", "Отменить сохранение фрагмента", "取消保存片段", "クリップの保存を中止", "클립 저장 취소"],
    ["İşaretleri temizle", "Clear marks", "Markierungen entfernen", "Borrar marcas", "Effacer les marques", "Limpar marcas", "Убрать отметки", "清除标记", "マークを消去", "표시 지우기"],
    ["Başlangıç: {}", "Start: {}", "Anfang: {}", "Inicio: {}", "Début\u{a0}: {}", "Início: {}", "Начало: {}", "起点：{}", "開始: {}", "시작: {}"],
    ["Bitiş: {}", "End: {}", "Ende: {}", "Fin: {}", "Fin\u{a0}: {}", "Fim: {}", "Конец: {}", "终点：{}", "終了: {}", "끝: {}"],
    ["Önce başlangıcı ve bitişi işaretle (I, O)", "Mark the start and end first (I, O)", "Zuerst Anfang und Ende markieren (I, O)", "Marca primero el inicio y el final (I, O)", "Marquez d’abord le début et la fin (I, O)", "Marque primeiro o início e o fim (I, O)", "Сначала отметьте начало и конец (I, O)", "请先标记起点和终点（I、O）", "先に開始位置と終了位置をマークしてください (I、O)", "먼저 시작 지점과 끝 지점을 표시하세요 (I, O)"],
    ["Kesit hazırlanıyor… %{}", "Preparing clip… {}%", "Ausschnitt wird vorbereitet… {}\u{a0}%", "Preparando fragmento… {}%", "Préparation de l’extrait… {}\u{a0}%", "Preparando trecho… {}%", "Подготовка фрагмента… {}\u{a0}%", "正在准备片段… {}%", "クリップを準備しています… {}%", "클립 준비 중… {}%"],
    ["Kesit yazılıyor…", "Writing clip…", "Ausschnitt wird geschrieben…", "Escribiendo fragmento…", "Écriture de l’extrait…", "Gravando trecho…", "Запись фрагмента…", "正在写入片段…", "クリップを書き込んでいます…", "클립 쓰는 중…"],
    ["Kesit kaydedildi: {}. Yeniden kodlanmadığı için önceki anahtar kareden başlar, birkaç saniye uzun olabilir.", "Clip saved: {}. As it isn't re-encoded, it starts at the previous keyframe and may be a few seconds longer.", "Ausschnitt gespeichert: {}. Da er nicht neu kodiert wird, beginnt er beim vorherigen Schlüsselbild und kann einige Sekunden länger sein.", "Fragmento guardado: {}. Como no se vuelve a codificar, empieza en el fotograma clave anterior y puede durar unos segundos más.", "Extrait enregistré\u{a0}: {}. Comme il n’est pas réencodé, il commence à l’image clé précédente et peut durer quelques secondes de plus.", "Trecho salvo: {}. Como não é recodificado, começa no quadro-chave anterior e pode ter alguns segundos a mais.", "Фрагмент сохранён: {}. Он не перекодируется, поэтому начинается с предыдущего ключевого кадра и может быть длиннее на несколько секунд.", "片段已保存：{}。由于未重新编码，片段从前一个关键帧开始，可能会长几秒。", "クリップを保存しました: {}。再エンコードしないため、直前のキーフレームから始まり、数秒長くなることがあります。", "클립 저장됨: {}. 다시 인코딩하지 않으므로 이전 키프레임부터 시작하며 몇 초 더 길 수 있습니다."],
    ["Kesit kaydedilemedi: {}", "Couldn't save the clip: {}", "Ausschnitt konnte nicht gespeichert werden: {}", "No se pudo guardar el fragmento: {}", "Impossible d’enregistrer l’extrait\u{a0}: {}", "Não foi possível salvar o trecho: {}", "Не удалось сохранить фрагмент: {}", "无法保存片段：{}", "クリップを保存できませんでした: {}", "클립을 저장할 수 없습니다: {}"],
    ["Kesit iptal edildi", "Clip cancelled", "Speichern des Ausschnitts abgebrochen", "Guardado del fragmento cancelado", "Enregistrement de l’extrait annulé", "Gravação do trecho cancelada", "Сохранение фрагмента отменено", "已取消保存片段", "クリップの保存を中止しました", "클립 저장이 취소되었습니다"],
    ["video okunamadı", "the video couldn't be read", "das Video konnte nicht gelesen werden", "no se pudo leer el vídeo", "la vidéo n’a pas pu être lue", "não foi possível ler o vídeo", "не удалось прочитать видео", "无法读取视频", "動画を読み取れませんでした", "동영상을 읽을 수 없습니다"],
    ["diskte yeterli yer yok ({} gerekli)", "not enough disk space ({} needed)", "nicht genug Speicherplatz ({} benötigt)", "no hay suficiente espacio en disco (se necesitan {})", "espace disque insuffisant ({} nécessaires)", "não há espaço suficiente em disco (são necessários {})", "недостаточно места на диске (нужно {})", "磁盘空间不足（需要 {}）", "ディスクの空き容量が足りません ({} 必要)", "디스크 공간이 부족합니다 ({} 필요)"],
    ["yazılan dosya eksik", "the written file is incomplete", "die geschriebene Datei ist unvollständig", "el archivo escrito está incompleto", "le fichier écrit est incomplet", "o arquivo gravado está incompleto", "записанный файл неполон", "写入的文件不完整", "書き込んだファイルが不完全です", "기록된 파일이 불완전합니다"],
    // tray.rs
    ["Çıkış", "Exit", "Beenden", "Salir", "Quitter", "Sair", "Выход", "退出", "終了", "종료"],
    // update.rs: the last check, as the settings page shows it
    ["Son denetim {}: güncel.", "Last checked {}: up to date.", "Zuletzt geprüft {}: aktuell.", "Última comprobación {}: actualizado.", "Dernière vérification {}\u{a0}: à jour.", "Última verificação {}: atualizado.", "Последняя проверка {}: установлена последняя версия.", "上次检查 {}：已是最新版本。", "最終確認 {}: 最新の状態です。", "마지막 확인 {}: 최신 버전입니다."],
    ["Son denetim {}: {} kuruldu, bir sonraki açılışta kullanılacak.", "Last checked {}: {} installed, used from the next start.", "Zuletzt geprüft {}: {} installiert, wird beim nächsten Start verwendet.", "Última comprobación {}: {} instalada; se usará en el próximo inicio.", "Dernière vérification {}\u{a0}: version {} installée, utilisée au prochain démarrage.", "Última verificação {}: versão {} instalada, será usada na próxima abertura.", "Последняя проверка {}: версия {} установлена и заработает при следующем запуске.", "上次检查 {}：已安装 {}，下次启动时生效。", "最終確認 {}: {} をインストールしました。次回の起動時から使用されます。", "마지막 확인 {}: {} 버전이 설치되었으며 다음 실행부터 적용됩니다."],
    ["Son denetim {}: {} çıktı; bu klasöre yazılamadığı için kendiliğinden kurulamıyor.", "Last checked {}: {} is out, but can't install itself because this folder isn't writable.", "Zuletzt geprüft {}: {} ist erschienen, kann sich aber nicht selbst installieren, da dieser Ordner schreibgeschützt ist.", "Última comprobación {}: ya está disponible la {}, pero no puede instalarse sola porque no se puede escribir en esta carpeta.", "Dernière vérification {}\u{a0}: la version {} est disponible, mais ne peut pas s’installer seule car ce dossier est protégé en écriture.", "Última verificação {}: a versão {} saiu, mas não pode se instalar sozinha porque não é possível gravar nesta pasta.", "Последняя проверка {}: вышла версия {}, но установить её автоматически нельзя: в эту папку нет доступа на запись.", "上次检查 {}：{} 已发布，但此文件夹不可写入，无法自动安装。", "最終確認 {}: {} が公開されていますが、このフォルダーに書き込めないため自動でインストールできません。", "마지막 확인 {}: {} 버전이 나왔지만 이 폴더에 쓸 수 없어 자동으로 설치할 수 없습니다."],
    ["Son denetim {}: denetlenemedi, yarın yeniden denenecek.", "Last checked {}: the check failed, will try again tomorrow.", "Zuletzt geprüft {}: Prüfung fehlgeschlagen, morgen erneuter Versuch.", "Última comprobación {}: no se pudo comprobar; se volverá a intentar mañana.", "Dernière vérification {}\u{a0}: échec, nouvel essai demain.", "Última verificação {}: falhou, nova tentativa amanhã.", "Последняя проверка {}: не удалось проверить, следующая попытка завтра.", "上次检查 {}：检查失败，明天将重试。", "最終確認 {}: 確認できませんでした。明日もう一度確認します。", "마지막 확인 {}: 확인하지 못했습니다. 내일 다시 시도합니다."],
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
        // tr-TR, de-DE, de-AT, es-ES, es-MX, fr-FR, fr-CA, pt-BR, pt-PT, ru-RU, zh-CN, zh-SG, ja-JP, ko-KR; then
        // en-US, en-GB, zh-TW, zh-HK, nl-NL.
        let cases = [(0x041F, Lang::Tr), (0x0407, Lang::De), (0x0C07, Lang::De), (0x0C0A, Lang::Es), (0x080A, Lang::Es), (0x040C, Lang::Fr), (0x0C0C, Lang::Fr)];
        let more = [(0x0416, Lang::Pt), (0x0816, Lang::Pt), (0x0419, Lang::Ru), (0x0804, Lang::Zh), (0x1004, Lang::Zh), (0x0411, Lang::Ja), (0x0412, Lang::Ko)];
        for (id, want) in cases.into_iter().chain(more).chain([0x0409, 0x0809, 0x0404, 0x0C04, 0x0413].map(|id| (id, Lang::En))) {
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
    fn the_ui_fonts_have_every_letter() {
        use ab_glyph::{Font, FontRef};
        let face = |(file, index)| FontRef::try_from_slice_and_index(crate::theme::mapped(file)?, index).ok();
        let Some(segoe) = face(("SegUIVar.ttf", 0)) else { return };
        for (l, lang) in ALL.into_iter().enumerate() {
            // Chinese, Japanese and Korean fall back to their own fonts, regular and semibold.
            let own = crate::theme::CJK.iter().find(|(of, _)| *of == lang).map(|(_, faces)| faces.map(|f| face(f).unwrap()));
            for c in ROWS.iter().flat_map(|row| row[l].chars()).chain(lang.name().chars()).filter(|c| *c != '\n') {
                let found = segoe.glyph_id(c).0 != 0 || own.as_ref().is_some_and(|own| own.iter().all(|f| f.glyph_id(c).0 != 0));
                assert!(found, "{lang:?}: {c:?} U+{:04X}", c as u32);
            }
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
