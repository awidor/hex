//! The strings of a diarized meeting: its Speakers block, naming a voice,
//! Identify speakers, subtitles, and the subtitled copy of a video.
//! Columns: Polish, Chinese (Simplified), Japanese, German, Spanish, Ukrainian.
//! French, Portuguese, Russian, Hungarian, and Turkish follow. All are
//! machine translations, none yet reviewed by a native speaker.

#[rustfmt::skip]
pub(super) const TRANSLATIONS: &[(&str, [&str; 6])] = &[
    ("Identify speakers", ["Rozpoznaj mówców", "识别说话人", "話者を識別", "Sprecher erkennen", "Identificar interlocutores", "Розпізнати спікерів"]),
    ("Identifying speakers", ["Rozpoznawanie mówców", "正在识别说话人", "話者を識別中", "Sprecher werden erkannt", "Identificando interlocutores", "Розпізнавання спікерів"]),
    ("Identifying speakers…", ["Rozpoznawanie mówców…", "正在识别说话人…", "話者を識別しています…", "Sprecher werden erkannt…", "Identificando a los interlocutores…", "Розпізнавання спікерів…"]),
    ("Speaker {}", ["Mówca {}", "说话人 {}", "話者 {}", "Sprecher {}", "Interlocutor {}", "Спікер {}"]),
    ("Speakers", ["Mówcy", "说话人", "話者", "Sprecher", "Interlocutores", "Спікери"]),
    ("Speakers could not be told apart.", ["Nie udało się rozróżnić mówców.", "无法区分说话人。", "話者を区別できませんでした。", "Die Sprecher konnten nicht unterschieden werden.", "No se pudo distinguir a los interlocutores.", "Не вдалося розрізнити спікерів."]),
    ("This is me", ["To ja", "这是我", "これは自分", "Das bin ich", "Soy yo", "Це я"]),
    ("Save subtitles", ["Zapisz napisy", "保存字幕", "字幕を保存", "Untertitel sichern", "Guardar subtítulos", "Зберегти субтитри"]),
    ("Save subtitles…", ["Zapisz napisy…", "保存字幕…", "字幕を保存…", "Untertitel sichern…", "Guardar subtítulos…", "Зберегти субтитри…"]),
    ("SubRip subtitles", ["Napisy SubRip", "SubRip 字幕", "SubRip 字幕", "SubRip-Untertitel", "Subtítulos SubRip", "Субтитри SubRip"]),
    ("WebVTT subtitles", ["Napisy WebVTT", "WebVTT 字幕", "WebVTT 字幕", "WebVTT-Untertitel", "Subtítulos WebVTT", "Субтитри WebVTT"]),
    ("Import audio or video…", ["Importuj audio lub wideo…", "导入音频或视频…", "音声またはビデオを読み込む…", "Audio oder Video importieren…", "Importar audio o vídeo…", "Імпортувати аудіо або відео…"]),
    ("Import audio or video", ["Importuj audio lub wideo", "导入音频或视频", "音声またはビデオを読み込む", "Audio oder Video importieren", "Importar audio o vídeo", "Імпортувати аудіо або відео"]),
    ("Audio and video files", ["Pliki audio i wideo", "音频和视频文件", "音声ファイルとビデオファイル", "Audio- und Videodateien", "Archivos de audio y vídeo", "Аудіо- та відеофайли"]),
    ("Add subtitles to video", ["Dodaj napisy do wideo", "为视频添加字幕", "ビデオに字幕を追加", "Untertitel zum Video hinzufügen", "Añadir subtítulos al vídeo", "Додати субтитри до відео"]),
    ("Adding subtitles…", ["Dodawanie napisów…", "正在添加字幕…", "字幕を追加中…", "Untertitel werden hinzugefügt…", "Añadiendo subtítulos…", "Додавання субтитрів…"]),
];

#[rustfmt::skip]
pub(super) const FRENCH: &[(&str, &str)] = &[
    ("Identify speakers", "Identifier les intervenants"),
    ("Identifying speakers", "Identification des intervenants"),
    ("Identifying speakers…", "Identification des intervenants…"),
    ("Speaker {}", "Intervenant {}"),
    ("Speakers", "Intervenants"),
    ("Speakers could not be told apart.", "Impossible de distinguer les intervenants."),
    ("This is me", "C'est moi"),
    ("Save subtitles", "Enregistrer les sous-titres"),
    ("Save subtitles…", "Enregistrer les sous-titres…"),
    ("SubRip subtitles", "Sous-titres SubRip"),
    ("WebVTT subtitles", "Sous-titres WebVTT"),
    ("Import audio or video…", "Importer un audio ou une vidéo…"),
    ("Import audio or video", "Importer un audio ou une vidéo"),
    ("Audio and video files", "Fichiers audio et vidéo"),
    ("Add subtitles to video", "Ajouter des sous-titres à la vidéo"),
    ("Adding subtitles…", "Ajout des sous-titres…"),
];

#[rustfmt::skip]
pub(super) const PORTUGUESE: &[(&str, &str)] = &[
    ("Identify speakers", "Identificar falantes"),
    ("Identifying speakers", "Identificando falantes"),
    ("Identifying speakers…", "Identificando os falantes…"),
    ("Speaker {}", "Falante {}"),
    ("Speakers", "Falantes"),
    ("Speakers could not be told apart.", "Não foi possível distinguir os falantes."),
    ("This is me", "Sou eu"),
    ("Save subtitles", "Salvar legendas"),
    ("Save subtitles…", "Salvar legendas…"),
    ("SubRip subtitles", "Legendas SubRip"),
    ("WebVTT subtitles", "Legendas WebVTT"),
    ("Import audio or video…", "Importar áudio ou vídeo…"),
    ("Import audio or video", "Importar áudio ou vídeo"),
    ("Audio and video files", "Arquivos de áudio e vídeo"),
    ("Add subtitles to video", "Adicionar legendas ao vídeo"),
    ("Adding subtitles…", "Adicionando legendas…"),
];

#[rustfmt::skip]
pub(super) const RUSSIAN: &[(&str, &str)] = &[
    ("Identify speakers", "Определить говорящих"),
    ("Identifying speakers", "Определение говорящих"),
    ("Identifying speakers…", "Определение говорящих…"),
    ("Speaker {}", "Говорящий {}"),
    ("Speakers", "Говорящие"),
    ("Speakers could not be told apart.", "Не удалось различить говорящих."),
    ("This is me", "Это я"),
    ("Save subtitles", "Сохранить субтитры"),
    ("Save subtitles…", "Сохранить субтитры…"),
    ("SubRip subtitles", "Субтитры SubRip"),
    ("WebVTT subtitles", "Субтитры WebVTT"),
    ("Import audio or video…", "Импортировать аудио или видео…"),
    ("Import audio or video", "Импортировать аудио или видео"),
    ("Audio and video files", "Аудио- и видеофайлы"),
    ("Add subtitles to video", "Добавить субтитры к видео"),
    ("Adding subtitles…", "Добавление субтитров…"),
];

#[rustfmt::skip]
pub(super) const HUNGARIAN: &[(&str, &str)] = &[
    ("Identify speakers", "Beszélők felismerése"),
    ("Identifying speakers", "Beszélők azonosítása"),
    ("Identifying speakers…", "Beszélők azonosítása…"),
    ("Speaker {}", "{}. beszélő"),
    ("Speakers", "Beszélők"),
    ("Speakers could not be told apart.", "Nem sikerült megkülönböztetni a beszélőket."),
    ("This is me", "Ez én vagyok"),
    ("Save subtitles", "Feliratok mentése"),
    ("Save subtitles…", "Feliratok mentése…"),
    ("SubRip subtitles", "SubRip-feliratok"),
    ("WebVTT subtitles", "WebVTT-feliratok"),
    ("Import audio or video…", "Hang vagy videó importálása…"),
    ("Import audio or video", "Hang vagy videó importálása"),
    ("Audio and video files", "Hang- és videófájlok"),
    ("Add subtitles to video", "Feliratok hozzáadása a videóhoz"),
    ("Adding subtitles…", "Feliratok hozzáadása…"),
];

#[rustfmt::skip]
pub(super) const TURKISH: &[(&str, &str)] = &[
    ("Identify speakers", "Konuşmacıları belirle"),
    ("Identifying speakers", "Konuşmacılar belirleniyor"),
    ("Identifying speakers…", "Konuşmacılar belirleniyor…"),
    ("Speaker {}", "Konuşmacı {}"),
    ("Speakers", "Konuşmacılar"),
    ("Speakers could not be told apart.", "Konuşmacılar ayırt edilemedi."),
    ("This is me", "Bu benim"),
    ("Save subtitles", "Altyazıları kaydet"),
    ("Save subtitles…", "Altyazıları kaydet…"),
    ("SubRip subtitles", "SubRip altyazıları"),
    ("WebVTT subtitles", "WebVTT altyazıları"),
    ("Import audio or video…", "Ses veya video içe aktar…"),
    ("Import audio or video", "Ses veya video içe aktar"),
    ("Audio and video files", "Ses ve video dosyaları"),
    ("Add subtitles to video", "Videoya altyazı ekle"),
    ("Adding subtitles…", "Altyazılar ekleniyor…"),
];
