//! Отказ консольной формы – целиком по-русски.
//!
//! До 24.09.2026 консоль печатала русскую оболочку вокруг английской середины:
//! «Ошибка: I/O error at …: Permission denied (os error 13)». `Display` у
//! [`ArunaError`] остается английским – его читают журналы, тесты и провод к
//! окну, – а человеку у терминала отказ пересказывается здесь: заголовок на
//! каждый вариант, причина системы по ее виду, а формулировки, которые ядро
//! пишет само (сверка нормализации, проверка пакета и назначения, держатель
//! блокировки, покрытие шрифтов), – по таблице [`Phrase`].
//!
//! Ключи и английские шаблоны собраны в приватном `diagnostics`: проверка
//! пакета уже пользуется ими, а русский текст выбирается исчерпывающим `match`.
//! Остальные источники пока пишут строки; их полноту держит тест исходников.
//! Публичные ошибки сохраняют строки, поэтому сопоставление с шаблоном еще
//! нужно. Имена, пути, адреса и числа – данные, они не переводятся.

use aruna::error::ArunaError;
use aruna::job::Phase;

/// Этап, на котором остановлен прогон, словами.
pub(crate) fn phase(phase: Phase) -> &'static str {
    match phase {
        Phase::Obtaining => "получение архива",
        Phase::Parsing => "разбор архива",
        Phase::Exporting => "запись документов",
        Phase::Validating => "проверка пакета",
        Phase::Publishing => "публикация",
    }
}

/// Что случилось, одной строкой: вариант, а в нем – его данные.
///
/// `match` без `_`: новый вариант без заголовка здесь не соберется.
pub(crate) fn headline(err: &ArunaError) -> String {
    use ArunaError::*;
    match err {
        Network { url, .. } => format!("сетевой сбой при загрузке {url}"),
        Http { url, status, .. } => format!("сервер ответил HTTP {status} на запрос {url}"),
        Truncated { url, expected, got } => {
            format!("загрузка {url} оборвалась: ожидалось {expected} байт, пришло {got}")
        }
        Oversized { url, limit, got } => {
            format!("ответ {url} длиннее предела: остановлено на {got} байтах, предел {limit}")
        }
        // Не установка неполна, а каталог не назван: консольный случай.
        FontMissing { path, covers } if *covers == aruna::app::NO_FONT_DIRECTORY => format!(
            "для PDF нужны шрифты docs/FONTS.md, а каталог с ними не назван: первым нужен {}",
            path.display()
        ),
        FontMissing { path, covers } => format!(
            "шрифта {} нет на месте, а он рисует {}; приложение установлено не полностью",
            path.display(),
            translated(covers)
        ),
        FontAltered {
            path,
            expected,
            found,
        } => format!(
            "файл шрифта {} заменен или поврежден: ожидался SHA-256 {expected}, найден {found}",
            path.display()
        ),
        ChecksumMismatch { url, expected, got } => {
            format!("сумма архива {url} не сошлась: ожидался MD5 {expected}, получен {got}")
        }
        Zip(_) => "архив ZIP не читается".to_string(),
        Edition(issue) => issue.russian().into(),
        EmptyArchive => "архив пуст или в нем нет XML-документов".to_string(),
        Cancelled { phase: stage } => format!("остановлено на этапе: {}", phase(*stage)),
        Io { path, .. } => format!("сбой ввода-вывода: {}", path.display()),
        Replace { path, scratch, .. } => format!(
            "не удалось заменить {}; новая опись готова и лежит в {}",
            path.display(),
            scratch.display()
        ),
        ExportCollision {
            group,
            fragment,
            first,
            second,
            path,
        } => format!(
            "совпадение имен в {group}: {fragment} ведет к {}, и на него претендуют и {first}, и {second}",
            path.display()
        ),
        ExportFolderCollision {
            first_group,
            second_group,
            first,
            second,
        } => folder_collision(first_group, second_group, first, second),
        ArchiveDuplicateEntry { entry } => {
            format!("архив называет {entry} дважды; документ может встречаться в нем один раз")
        }
        ExportDocumentTooLarge { entry, limit } => {
            format!("{entry} больше предела в {limit} байт для одного документа")
        }
        ExportDistorted { entry, reason } => distorted(entry, reason),
        ExportIncomplete { expected, written } => {
            format!("записано {written} документов, а размечено {expected}")
        }
        ArchiveTooManyEntries { entries, limit } => {
            format!("в архиве {entries} записей, больше предела в {limit}")
        }
        ExportPackageTooLarge { written, limit } => {
            format!("следующий файл увеличил бы размер пакета до {written} Б при лимите {limit} Б")
        }
        ExportInvalid { root, count, first } => format!(
            "{} не прошел проверку: расхождений {count}, первое – {}",
            root.display(),
            // До десяти расхождений через «; » – каждое переводится само:
            // целиком строка не совпадет ни с одним шаблоном.
            first
                .split("; ")
                .map(translated)
                .collect::<Vec<_>>()
                .join("; ")
        ),
        ExportRollback { publication, rollback } => {
            let mut original = headline(publication);
            if let Some(cause) = cause(publication) {
                original.push_str(&format!(" ({cause})"));
            }
            format!("{original}. Не удалось выполнить откат. {}", headline(rollback))
        }
        // Документ внутри пакета и правило, которое PDF нарушил, или
        // семейство, которого нет в стеке шрифтов. Путей машины здесь нет.
        PdfInvariant {
            document: Some(document),
            invariant,
        } => format!(
            "PDF документа {document} нарушил правило программы; {}",
            translated(invariant)
        ),
        PdfInvariant {
            document: None,
            invariant,
        } => format!("в стеке шрифтов нет прямого начертания {invariant}"),
        PublishBusy { path, holder } => format!(
            "в эту папку публикует другой запуск: {} ({})",
            path.display(),
            translated(holder)
        ),
        ExportDestination { path, reason } => {
            format!("не заменяю {}: {}", path.display(), translated(reason))
        }
        DownloadsDir => "не удалось определить каталог Downloads".to_string(),

    }
}

/// Две группы, которые диск кладет в одну папку.
fn folder_collision(first_group: &str, second_group: &str, first: &str, second: &str) -> String {
    // Регистр виден на экране сам; форма Unicode – нет, и два имени
    // печатаются одинаково. Тогда называется то, чем они различаются.
    let apart = aruna::error::spelled_apart(first_group, second_group)
        .map(|(a, b)| format!(" (различаются формой Unicode: {a} против {b})"))
        .unwrap_or_default();
    format!(
        "папки групп {first_group} и {second_group}{apart} на этом диске – одна папка: в первую ложится {first}, во вторую – {second}"
    )
}

/// Документ, который нормализация исказила бы: первая причина в строке
/// заголовка, остальные – строкой каждая.
fn distorted(entry: &str, reason: &str) -> String {
    let mut parts = reason.split(" | ");
    let mut text = format!(
        "{entry} исказился бы при нормализации: {}",
        translated(parts.next().unwrap_or_default())
    );
    for more in parts {
        match more.split_once(": ") {
            Some((name, why)) => text.push_str(&format!("\n  то же с {name}: {}", translated(why))),
            None => text.push_str(&format!("\n  то же: {}", translated(more))),
        }
    }
    text
}

/// Причина, которую назвала система или сеть, – по ее виду, а не ее словами.
pub(crate) fn cause(err: &ArunaError) -> Option<String> {
    match err {
        ArunaError::Io { source, .. } | ArunaError::Replace { source, .. } => Some(io(source)),
        ArunaError::Network { source, .. } => Some(network(source.as_ref())),
        ArunaError::ExportRollback { rollback, .. } => cause(rollback),
        ArunaError::Zip(inner) => Some(zip(inner)),
        _ => None,
    }
}

/// Системная ошибка словами, с ее кодом, если он есть.
fn io(err: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    let what = match err.kind() {
        NotFound => "нет такого файла или каталога",
        PermissionDenied => "нет прав",
        AlreadyExists => "такое имя уже занято",
        StorageFull => "на диске нет места",
        QuotaExceeded => "исчерпана квота на диске",
        ReadOnlyFilesystem => "диск доступен только для чтения",
        DirectoryNotEmpty => "каталог не пуст",
        NotADirectory => "это не каталог",
        IsADirectory => "это каталог, а не файл",
        FileTooLarge => "файл слишком велик",
        InvalidData => "данные не в том виде, какой ожидался",
        UnexpectedEof => "данные кончились раньше времени",
        TimedOut => "время ожидания истекло",
        Interrupted => "операция прервана",
        BrokenPipe => "читающая сторона закрыла канал",
        ConnectionRefused => "в соединении отказано",
        ConnectionReset => "соединение сброшено",
        ConnectionAborted => "соединение прервано",
        NotConnected => "соединения нет",
        ResourceBusy => "ресурс занят",
        OutOfMemory => "не хватило памяти",
        Unsupported => "операция не поддерживается",
        CrossesDevices => "переименование между разными дисками",
        _ => "сбой ввода-вывода",
    };
    match err.raw_os_error() {
        Some(code) => format!("{what} (код системы {code})"),
        None => what.to_string(),
    }
}

/// Сетевой отказ словами. Источник – ошибка `ureq`, системная ошибка или
/// собственная строка загрузчика; вид узнается по ним, текст не переносится.
fn network(source: &(dyn std::error::Error + 'static)) -> String {
    // Истекший срок – по виду системной ошибки где угодно в цепочке, раньше
    // текста: ureq 2 переводит EAGAIN в `TimedOut` только на своих чтениях, а
    // рукопожатие TLS читает голый сокет, и там истекший срок чтения на macOS –
    // EAGAIN (код 35) под словами «tls connection init failed». По тексту это
    // становилось «не удалось установить защищенное соединение» (заслон
    // 26.09.2026, замолчавший прокси).
    if waited_out(source) {
        return "сервер не ответил вовремя".into();
    }
    if let Some(err) = source.downcast_ref::<std::io::Error>() {
        return io(err);
    }
    // ureq 3.6.0 передает код ответа CONNECT внутри строки ошибки.
    // Различаем отказ в авторизации (407) и другие отказы прокси.
    match source.downcast_ref::<ureq::Error>() {
        Some(ureq::Error::ConnectProxyFailed(reason))
            if reason.starts_with("proxy server responded 407/") =>
        {
            return "прокси не принял учетные данные".into()
        }
        Some(ureq::Error::ConnectProxyFailed(_)) => return "прокси не пропустил соединение".into(),
        Some(ureq::Error::Timeout(_)) => return "сервер не ответил вовремя".into(),
        Some(ureq::Error::InvalidProxyUrl) => return "адрес прокси записан неверно".into(),
        _ => {}
    }
    let text = source.to_string();
    let lower = text.to_ascii_lowercase();
    let what = if lower.contains("ran past its deadline") {
        "попытка не уложилась в свой срок"
    } else if lower.contains("timed out") {
        "сервер не ответил вовремя"
    } else if lower.contains("connection refused") {
        "в соединении отказано"
    } else if lower.contains("dns") {
        "имя сервера не найдено"
    } else if lower.contains("reset") {
        "соединение сброшено"
    } else if lower.contains("too many redirects") {
        "слишком много перенаправлений"
    } else if lower.contains("closed before") || lower.contains("unexpected eof") {
        "сервер оборвал ответ"
    } else if lower.contains("tls") || lower.contains("certificate") {
        "не удалось установить защищенное соединение"
    } else {
        "сетевой сбой"
    };
    what.to_string()
}

/// Есть ли в цепочке ошибки системная ошибка истекшего срока. На сетевом
/// сокете `WouldBlock` значит ровно это: сокеты блокирующие, и EAGAIN
/// возвращается только по сроку чтения или записи.
fn waited_out(source: &(dyn std::error::Error + 'static)) -> bool {
    let mut next = Some(source);
    while let Some(err) = next {
        if let Some(io) = err.downcast_ref::<std::io::Error>() {
            if matches!(
                io.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) {
                return true;
            }
        }
        next = err.source();
    }
    false
}

/// Отказ библиотеки ZIP словами.
fn zip(err: &zip::result::ZipError) -> String {
    use zip::result::ZipError;
    match err {
        ZipError::Io(inner) => io(inner),
        ZipError::InvalidArchive(_) => "архив поврежден".to_string(),
        ZipError::UnsupportedArchive(_) => "формат архива не поддерживается".to_string(),
        ZipError::FileNotFound => "в архиве нет такого файла".to_string(),
        _ => "архив не читается".to_string(),
    }
}

// The binary and the library compile the same private catalogue; neither
// needs a new public API solely to share diagnostic wording.
#[path = "diagnostics.rs"]
mod diagnostics;

macro_rules! define_phrases {
    ($($key:ident => $english:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Phrase { $($key,)* }

        impl Phrase {
            const ALL: &'static [Self] = &[$(Self::$key,)*];

            fn english(self) -> &'static str {
                match self { $(Self::$key => diagnostics::text!($key),)* }
            }
        }
    };
}
diagnostics::with_diagnostics!(define_phrases);

impl Phrase {
    /// Exhaustive: a new diagnostic key cannot compile without its wording.
    fn russian(self) -> &'static str {
        match self {
            Self::SourceEncoding => "источник объявляет encoding=\"{}\", а каноническое объявление – UTF-8: байты остались бы прежними, а их смысл изменился",
            Self::SourceVersion => "источник объявляет version=\"{}\", а каноническое объявление – 1.0: байты остались бы прежними, а их смысл изменился",
            Self::DroppedInstruction => "инструкция <?{}…?> снята, а в списке разрешенных ее нет",
            Self::ContentDiffers => "содержимое расходится с байта {} (в источнике {} байт, на выходе {})\n      источник: …{}…\n      выход: …{}…",
            Self::MissingDeclaration => "выход начинается не с канонического объявления",
            Self::AddedInstruction => "на выходе появилась инструкция, которой в источнике не было",
            Self::InventoryOutsideRows => "опись ссылается на что-то вне строк документов: {}",
            Self::InventoryDocumentCount => "в описи {} документов, а размещено {}",
            Self::MissingInventoryLink => "у документа {} нет ссылки в описи",
            Self::MultipleInventoryLinks => "у документа {} в описи {} ссылок, а ссылка у документа одна",
            Self::LinkOutsidePackage => "ссылка документа {} ведет не внутрь пакета: {}",
            Self::LinkNotDocument => "ссылка документа {} ведет не на документ: {}",
            Self::LinkToRefusedPdf => "документ {} ссылается на PDF, а в его PDF отказано: {}",
            Self::LinkToXmlWithPdf => "документ {} ссылается на свой XML, а его PDF построен: {}",
            Self::LinkToUnownedFile => "документ {} ссылается на файл, который не принадлежит ни одному документу: {}",
            Self::LinkToOtherDocument => "документ {} ссылается на файл документа {}: {}",
            Self::LinkMissingFile => "ссылка документа {} ведет в пустоту: {}",
            Self::PackageMissingFile => "в пакете нет {}",
            Self::OrphanFile => "в пакете лишний файл: {}",
            Self::MissingDocument => "нет ожидаемого документа: {}",
            Self::UnopenableDocument => "ожидаемый документ не открывается по своему имени: {}",
            Self::DocumentUnicodeTwins => "два документа различаются только формой Unicode, а на диске для обоих один файл: {} и {}",
            Self::DiskUnicodeTwins => "два файла на диске различаются только формой Unicode: {} и {}",
            Self::MissingGroupFolder => "у группы нет папки: {}",
            Self::UnreadableManifest => "манифест не читается: {}",
            Self::PackageFileTooLarge => "{} больше предела в {} байт для этого файла – значит, писала его не эта программа",
            Self::MissingManifestEntry => "в манифесте нет записи {} для {}",
            Self::ExtraManifestEntry => "в манифесте есть запись {} для {}, а в пакете такого нет",
            Self::ManifestNameCount => "в манифесте {} разных имен {} на {} документов",
            Self::MissingPdfsSection => "в манифесте нет раздела pdfs",
            Self::PdfRefusalCount => "в манифесте {} причин отказа в PDF, а без PDF {} документов",
            Self::PackageTooDeep => "{} вложен глубже, чем бывает в пакете",
            Self::UnreadableDirectory => "не читается {}",
            Self::PackageSymlink => "в пакете символьная ссылка, а сборка их не пишет: {}",
            Self::UnexpectedPackageFile => "в пакете неожиданный файл: {}",
            Self::DestinationSymlink => "это символьная ссылка, и заменять то, на что она указывает, не дело сборщика",
            Self::DestinationFile => "это файл, а не пакет",
            Self::DestinationMissingInventory => "в нем нет {}",
            Self::DestinationForeignFile => "в нем лежит {}, которого сборщик туда не клал",
            Self::PublishedPackageDiffers => "опубликованный пакет отличается от собранного и проверенного",
            Self::InvalidPublishLock => "на месте блокировки публикации стоит не файл блокировки",
            Self::PublishHolder => "процесс {}, с {}",
            Self::ForeignPublishLock => "файл блокировки, который эта программа не писала",
            Self::UnnamedRun => "запуск без имени",
            Self::FontUnassignedCuneiform => "U+100000, которого не рисует ни один шрифт обычной машины",
            Self::FontCorpusCuneiform => "376 клинописных знаков корпуса",
            Self::FontEditorialMarks => "шесть редакторских помет",
            Self::FontMain => "основное начертание PDF",
            Self::FontItalic => "основное начертание, курсив",
            Self::FontBold => "основное начертание, полужирный",
            Self::FontHebrewPunctuation => "U+05C3",
            Self::FontTerms => "условия, на которых распространяется шрифт рядом",
            Self::FontDirectoryUnnamed => "PDF, а каталог шрифтов не назван (в консоли – ARUNA_FONTS)",
            Self::MissingPdf => "PDF построен, но на диске его нет: {}",
            Self::OrphanPdf => "PDF на диске, которого не строил ни один документ: {}",
            Self::PdfUnicodeTwins => "два PDF различаются только формой Unicode, а на диске для обоих один файл: {} и {}",
            Self::PdfWorldAsked => "Typst запросил {}, а есть только шаблон и данные",
            Self::PdfUnplacedLabels => "меток в тексте {}, их изображений в файле {}",
            Self::PdfUnplacedSpans => "{} меток не нашли своего места в потоке страницы",
            Self::PdfClusterOverlap => "страница {}: два повтора кластера перекрываются у MCID {}",
            Self::PdfCreditMissing => "использование UllikummiA предсказано, но шрифт не встроен",
            Self::PdfCreditUnexpected => "UllikummiA встроен, хотя его использование не предсказано",
            Self::PdfLabelGlyph => "основное начертание не рисует надпись метки: {}",
            Self::PdfStackFace => "в стеке шрифтов нет прямого начертания {}",
            Self::PdfWorld => "мир шаблона не построен",
            Self::PdfReadBack => "PDF, только что записанный программой, не прочитан обратно: {}",
            Self::PdfRefused => "Typst отказал документу: {}",
        }
    }
}

/// Перевод формулировки ядра; незнакомая остается как есть.
///
/// Незнакомой в выпуске быть не должно – это держит тест ниже, – но и
/// потерять текст отказа хуже, чем показать его по-английски.
/// Выбирается первый подходящий шаблон: частные фразы идут раньше общих.
fn translated(text: &str) -> String {
    Phrase::ALL
        .iter()
        .find_map(|phrase| fill(phrase.russian(), capture_values(phrase.english(), text)?))
        .unwrap_or_else(|| text.to_string())
}

/// Что стоит на местах `{}` шаблона `template` в тексте `text`, если текст
/// сделан по этому шаблону.
fn capture_values<'a>(template: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut literals = template.split("{}").peekable();
    let mut remaining = text.strip_prefix(literals.next()?)?;
    let mut values = Vec::new();
    while let Some(literal) = literals.next() {
        let (value, rest) = if literals.peek().is_none() {
            // Последний литерал закреплен в конце фразы; его повторы внутри
            // значения остаются данными.
            (remaining.strip_suffix(literal)?, "")
        } else {
            remaining.split_once(literal)?
        };
        values.push(value);
        remaining = rest;
    }
    remaining.is_empty().then_some(values)
}

/// `template` с подстановками `values` на местах `{}`, по порядку.
fn fill(template: &str, values: Vec<&str>) -> Option<String> {
    let parts: Vec<&str> = template.split("{}").collect();
    if parts.len() != values.len() + 1 {
        return None;
    }
    let mut out = parts[0].to_string();
    for (value, literal) in values.iter().zip(&parts[1..]) {
        out.push_str(value);
        out.push_str(literal);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Английские слова, которых в русском отказе быть не может. Данные –
    /// имена, пути, адреса – в примерах ниже выбраны так, чтобы в них этих слов
    /// не было, поэтому найденное слово – слово сообщения, а не данных.
    const ENGLISH: &[&str] = &[
        " the ",
        " is ",
        " was ",
        " and ",
        " not ",
        " of ",
        " for ",
        " in the ",
        "error",
        "failed",
        "could",
        "cannot",
        "refusing",
        "while",
        "which",
        "missing",
        "unnamed",
        "since",
        "declares",
        "package",
        "archive",
        "download ",
        "downloading",
        "entry",
        "limit",
        "bytes",
    ];

    fn english_in(text: &str) -> Vec<&'static str> {
        let padded = format!(" {} ", text.to_lowercase());
        ENGLISH
            .iter()
            .copied()
            .filter(|word| padded.contains(word))
            .collect()
    }

    fn io_error() -> std::io::Error {
        std::io::Error::from_raw_os_error(13)
    }

    /// По одному значению каждого варианта, с данными без английских слов.
    fn every_variant() -> Vec<ArunaError> {
        let p = || PathBuf::from("/п/к");
        vec![
            ArunaError::Network {
                url: "http://х/а.zip".into(),
                source: Box::new(io_error()),
            },
            ArunaError::Http {
                url: "http://х/а.zip".into(),
                status: 503,
                retry_after: None,
            },
            ArunaError::Truncated {
                url: "http://х/а.zip".into(),
                expected: 10,
                got: 5,
            },
            ArunaError::Oversized {
                url: "http://х/а.zip".into(),
                limit: 10,
                got: 11,
            },
            ArunaError::FontMissing {
                path: p(),
                covers: "six editorial marks",
            },
            ArunaError::FontAltered {
                path: p(),
                expected: "аа",
                found: "бб".into(),
            },
            ArunaError::ChecksumMismatch {
                url: "http://х/а.zip".into(),
                expected: "аа".into(),
                got: "бб".into(),
            },
            ArunaError::from(zip::result::ZipError::FileNotFound),
            ArunaError::EmptyArchive,
            ArunaError::Cancelled {
                phase: Phase::Publishing,
            },
            ArunaError::Io {
                path: p(),
                source: io_error(),
            },
            ArunaError::Replace {
                path: p(),
                scratch: p(),
                source: io_error(),
            },
            ArunaError::ExportCollision {
                group: "Г".into(),
                fragment: "Ф".into(),
                first: "А".into(),
                second: "Б".into(),
                path: p(),
            },
            ArunaError::ExportFolderCollision {
                first_group: "Г".into(),
                second_group: "г".into(),
                first: "А".into(),
                second: "Б".into(),
            },
            ArunaError::ArchiveDuplicateEntry { entry: "А".into() },
            ArunaError::ExportDocumentTooLarge {
                entry: "А".into(),
                limit: 1,
            },
            ArunaError::ExportDistorted {
                entry: "А".into(),
                reason: "the source declares encoding=\"Л\" and the canonical declaration says UTF-8; \
                         the bytes would be kept and their meaning changed | Б: the source declares \
                         version=\"1.1\" and the canonical declaration says 1.0; the bytes would be \
                         kept and their meaning changed"
                    .into(),
            },
            ArunaError::ExportIncomplete {
                expected: 2,
                written: 1,
            },
            ArunaError::ArchiveTooManyEntries {
                entries: 2,
                limit: 1,
            },
            ArunaError::ExportPackageTooLarge {
                written: 2,
                limit: 1,
            },
            ArunaError::ExportInvalid {
                root: p(),
                count: 3,
                first: "the link of Х points at nothing: ./Х".into(),
            },
            // Несколько расхождений через «; », как их сводит проверка пакета.
            ArunaError::ExportInvalid {
                root: p(),
                count: 2,
                first: "Х has no link in the inventory; the manifest cannot be read: Ш".into(),
            },
            ArunaError::ExportInvalid {
                root: p(),
                count: 1,
                first: "content differs at byte 7 (source 9 bytes, output 8 bytes)\n      source: …Х…\n      output: …Ш…".into(),
            },
            ArunaError::PublishBusy {
                path: p(),
                holder: "an unnamed run".into(),
            },
            ArunaError::ExportDestination {
                path: p(),
                reason: "it contains \"Ш\", which this exporter did not put there".into(),
            },
            ArunaError::DownloadsDir,
            ArunaError::FontMissing {
                path: PathBuf::from("UllikummiA.ttf"),
                covers: aruna::app::NO_FONT_DIRECTORY,
            },
        ]
    }

    /// **Ни один отказ консоли не несет английской фразы.**
    #[test]
    fn every_refusal_is_told_in_russian() {
        for err in every_variant() {
            let mut text = headline(&err);
            if let Some(why) = cause(&err) {
                text.push_str(&why);
            }
            let found = english_in(&text);
            assert!(found.is_empty(), "{err:?} → {text:?}: {found:?}");
        }
    }

    /// **Папки, которые на экране не различить, различены кодовыми точками.**
    /// Заслон 26.09.2026 (З1) видел «папки групп CTH 5Ç и CTH 5Ç»: два имени,
    /// одинаковые на вид. Регистр виден и так – у такой пары добавки нет.
    #[test]
    fn a_folder_collision_in_unicode_form_names_the_code_points() {
        let err = |a: &str, b: &str| ArunaError::ExportFolderCollision {
            first_group: a.into(),
            second_group: b.into(),
            first: "root/x/nfc.xml".into(),
            second: "root/x/nfd.xml".into(),
        };
        let form = headline(&err("CTH 5\u{c7}", "CTH 5C\u{327}"));
        assert!(
            form.contains("различаются формой Unicode: U+00C7 против U+0043 U+0327"),
            "{form}"
        );
        let case = headline(&err("CTH 5a", "CTH 5A"));
        assert!(!case.contains("U+"), "{case}");
        assert!(!case.contains("Unicode"), "{case}");
    }

    /// Ошибка-обертка с источником – так ureq отдает отказ рукопожатия TLS:
    /// «tls connection init failed» поверх системной ошибки сокета.
    #[derive(Debug)]
    struct Wrapped(std::io::Error);
    impl std::fmt::Display for Wrapped {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(
                f,
                "Connection Failed: tls connection init failed: {}",
                self.0
            )
        }
    }
    impl std::error::Error for Wrapped {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    /// **Истекший срок под рукопожатием TLS называется сроком, а не отказом
    /// защищенного соединения.** ureq 2 переводит EAGAIN в `TimedOut` только
    /// на тех чтениях, которые оборачивает сам; рукопожатие читает голый сокет,
    /// и истекший срок чтения на macOS приходит как EAGAIN (код 35). Заслон
    /// 26.09.2026 увидел за замолчавшим прокси «не удалось установить
    /// защищенное соединение» – слово «tls» в тексте брало верх.
    #[test]
    fn a_deadline_under_the_tls_handshake_is_named_as_a_deadline() {
        for kind in [std::io::ErrorKind::WouldBlock, std::io::ErrorKind::TimedOut] {
            let wrapped = Wrapped(std::io::Error::from(kind));
            assert_eq!(network(&wrapped), "сервер не ответил вовремя", "{kind:?}");
            let bare = std::io::Error::from(kind);
            assert_eq!(network(&bare), "сервер не ответил вовремя", "{kind:?}");
        }
        // Настоящий отказ TLS – без истекшего срока в цепочке – остается собой.
        let refused = Wrapped(std::io::Error::other("invalid peer certificate"));
        assert_eq!(
            network(&refused),
            "не удалось установить защищенное соединение"
        );
    }

    /// Страж со своим отрицательным контролем: английский текст ядра, не
    /// прошедший через перевод, он замечает.
    #[test]
    fn the_english_guard_notices_english() {
        assert!(!english_in("I/O error at /п/к: Permission denied").is_empty());
        assert!(!english_in(&ArunaError::EmptyArchive.to_string()).is_empty());
    }

    #[test]
    fn failed_rollback_reports_both_causes_in_russian() {
        let root = std::path::PathBuf::from("/корпус");
        let failure = ArunaError::ExportRollback {
            publication: Box::new(ArunaError::ExportInvalid {
                root: root.clone(),
                count: 1,
                first: "PDF built but not on disk: лист.pdf".into(),
            }),
            rollback: Box::new(ArunaError::io(&root)(std::io::Error::from_raw_os_error(13))),
        };
        let message = headline(&failure);
        assert!(
            message.contains("не прошел проверку")
                && message.contains("лист.pdf")
                && message.contains("Не удалось выполнить откат")
        );
        assert!(english_in(&message).is_empty());
        assert_eq!(
            cause(&failure).as_deref(),
            Some("нет прав (код системы 13)")
        );
    }

    /// Многоместные случаи перевода, включая данные с двоеточием внутри, и
    /// два шаблона ссылки описи, где более общий прочел бы и частный: частный
    /// стоит в таблице раньше.
    #[test]
    fn a_phrase_is_filled_in_with_its_data() {
        assert_eq!(
            translated("the manifest lists 3 distinct pdf names for 4 documents"),
            "в манифесте 3 разных имен pdf на 4 документов"
        );
        assert_eq!(
            translated("pid 12, since 1790000000.5"),
            "процесс 12, с 1790000000.5"
        );
        assert_eq!(
            translated("the link of CTH 1/a:b.xml points at nothing: ./CTH%201/a:b.xml"),
            "ссылка документа CTH 1/a:b.xml ведет в пустоту: ./CTH%201/a:b.xml"
        );
        assert_eq!(
            translated("CTH 1/a.xml links a file of CTH 1/b.xml: ./CTH%201/b.pdf"),
            "документ CTH 1/a.xml ссылается на файл документа CTH 1/b.xml: ./CTH%201/b.pdf"
        );
        assert_eq!(
            translated("CTH 1/a.xml links a file of no document: ./CTH%201/c.pdf"),
            "документ CTH 1/a.xml ссылается на файл, который не принадлежит ни одному документу: ./CTH%201/c.pdf"
        );
        assert_eq!(translated("никакой шаблон"), "никакой шаблон");
    }

    #[test]
    fn a_translation_preserves_empty_unicode_and_separator_like_values() {
        for (source, expected) in [
            ("the package is missing ", "в пакете нет "),
            (
                "the package is missing CTH 1/𒀭-e\u{301}-{}.xml",
                "в пакете нет CTH 1/𒀭-e\u{301}-{}.xml",
            ),
            (
                "instruction <?…?> was dropped and is not on the permit list",
                "инструкция <?…?> снята, а в списке разрешенных ее нет",
            ),
            (
                "the manifest lists 3 distinct distinct pdf names for 4 documents",
                "в манифесте 3 разных имен distinct pdf на 4 документов",
            ),
            (
                "the manifest lists 3 distinct pdf names for 4 documents documents",
                "в манифесте 3 разных имен pdf на 4 documents документов",
            ),
        ] {
            assert_eq!(translated(source), expected, "for {source:?}");
        }
    }

    #[test]
    fn a_translation_requires_the_whole_phrase_to_match() {
        assert_eq!(translated("an unnamed run"), "запуск без имени");
        for source in [
            "prefix an unnamed run",
            "an unnamed run suffix",
            "prefix the manifest lists 3 distinct pdf names for 4 documents",
            "the manifest lists 3 distinct pdf names for 4 documents suffix",
        ] {
            assert_eq!(translated(source), source);
        }
    }

    /// Эталон снят с main до перехода на ключи: английские шаблоны, их
    /// порядок и русские сообщения с различимыми данными на каждом месте.
    #[test]
    fn phrase_wording_and_order_stay_unchanged() {
        let mut wording = String::new();
        for phrase in Phrase::ALL {
            let english = phrase.english();
            let values: Vec<_> = (0..english.matches("{}").count())
                .map(|i| format!("𒀭-e\u{301}-{{}}-{i}:данные"))
                .collect();
            let text = fill(english, values.iter().map(String::as_str).collect())
                .expect("one value per placeholder");
            wording.push_str(&format!("{english:?} => {:?}\n", translated(&text)));
        }
        assert_eq!(wording, include_str!("console/phrases.txt"));
    }

    #[test]
    fn every_template_has_one_translation_with_the_same_slots() {
        let mut seen = std::collections::HashSet::new();
        for phrase in Phrase::ALL {
            let english = phrase.english();
            let russian = phrase.russian();
            assert!(seen.insert(english), "duplicate template: {phrase:?}");
            assert!(!russian.is_empty(), "empty translation: {phrase:?}");
            assert_eq!(
                english.matches("{}").count(),
                russian.matches("{}").count(),
                "translation drops or adds data: {phrase:?}"
            );
        }
    }

    /// **Отказ прокси называется отказом прокси**, а не сетевым сбоем.
    #[test]
    fn a_proxy_refusal_is_named_as_one() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;
        // Прокси, который на CONNECT отвечает отказом.
        let refused_by = |status: &'static str| {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            let port = listener.local_addr().expect("addr").port();
            let proxy = std::thread::spawn(move || {
                let (mut conn, _) = listener.accept().expect("accept");
                // Один read может вернуть только начало CONNECT.
                let mut head = [0u8; 4096];
                let mut len = 0;
                while !head[..len].ends_with(b"\r\n\r\n") {
                    conn.read_exact(&mut head[len..len + 1])
                        .expect("read CONNECT headers");
                    len += 1;
                }
                assert!(head[..len].starts_with(b"CONNECT aruna-proxy-test.invalid:443 "));
                conn.write_all(format!("HTTP/1.1 {status}\r\n\r\n").as_bytes())
                    .expect("reply");
            });
            let agent = ureq::Agent::config_builder()
                .proxy(Some(
                    ureq::Proxy::new(&format!("http://127.0.0.1:{port}")).expect("proxy"),
                ))
                .build()
                .new_agent();
            let err = agent
                .get("https://aruna-proxy-test.invalid/")
                .call()
                .expect_err("the proxy lets nothing through");
            proxy.join().expect("proxy");
            (network(&err), err.to_string())
        };
        let (told, err) = refused_by("502 Bad Gateway");
        assert_eq!(told, "прокси не пропустил соединение", "for {err}");
        let (told, err) = refused_by("407 Proxy Authentication Required");
        assert_eq!(told, "прокси не принял учетные данные", "for {err}");
    }

    /// Литералы в первом аргументе вызовов `names` в файле `source`.
    fn literals_after(source: &str, calls: &[&str]) -> Vec<String> {
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);
        let mut found = Vec::new();
        for call in calls {
            let mut rest = code;
            while let Some(at) = rest.find(call) {
                rest = &rest[at + call.len()..];
                let trimmed = rest.trim_start();
                let Some(body) = trimmed.strip_prefix('"') else {
                    continue;
                };
                let mut literal = String::new();
                let mut chars = body.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('"') => literal.push('"'),
                            Some('n') => literal.push('\n'),
                            Some('\n') => {
                                // строка продолжается: пробелы начала следующей не считаются
                                while chars.clone().next().is_some_and(char::is_whitespace) {
                                    chars.next();
                                }
                            }
                            Some(other) => {
                                literal.push('\\');
                                literal.push(other);
                            }
                            None => break,
                        },
                        _ => literal.push(c),
                    }
                }
                found.push(literal);
            }
        }
        found
    }

    /// Шаблон из литерала `format!`: каждая подстановка `{…}` – это `{}`.
    fn as_template(literal: &str) -> String {
        let mut out = String::new();
        let mut depth = 0;
        for c in literal.chars() {
            match c {
                '{' => {
                    if depth == 0 {
                        out.push_str("{}");
                    }
                    depth += 1;
                }
                '}' => depth -= 1,
                _ if depth == 0 => out.push(c),
                _ => {}
            }
        }
        out
    }

    /// **Каждая формулировка, которую ядро пишет в отказ, здесь переведена.**
    ///
    /// Для `text!(Key)` полноту держит исчерпывающий `Phrase::russian`.
    /// Здесь остаются литералы старых источников и обходы каталога: новая
    /// формулировка без перевода роняет тест.
    #[test]
    fn every_phrase_the_core_writes_has_a_translation() {
        let sources = [
            // Каждый `format!` и каждый литерал в `Err(` этих двух файлов, а не
            // только известные формы вызова: 25.09 четыре формулировки прошли
            // мимо – `Err(distortion(…))`, `Err("…".into())` и `first: format!(`.
            (include_str!("export/verify.rs"), &["format!(", "Err("][..]),
            (
                include_str!("export/validate.rs"),
                &["format!(", "refuse(", "Err(", "errors.push("][..],
            ),
            (
                include_str!("export/lock.rs"),
                &["Some(_) => ", "None => ", "reason:"][..],
            ),
            (include_str!("fonts.rs"), &["covers: "][..]),
            (include_str!("export/mod.rs"), &["first: "][..]),
            (include_str!("export/pdf.rs"), &["first: "][..]),
            (include_str!("pdf/mod.rs"), &["#[error("][..]),
        ];
        // Не отказы: команды для нормализатора, а не текст для человека.
        // И сообщение, которое целиком – чужое сообщение внутри: `PdfError`
        // передает инвариант и отказ шрифтов как есть, их фразы – выше.
        let not_refusals = ["DROP_PI {}", "{}"];
        let known: Vec<&str> = Phrase::ALL
            .iter()
            .map(|phrase| phrase.english())
            .chain(not_refusals)
            .collect();
        let mut missing = Vec::new();
        let mut seen = 0;
        for (source, calls) in sources {
            // Учитываются места создания отказа, а не копия каталога:
            // переводы вызовов по ключу уже проверены компилятором.
            seen += source
                .split("#[cfg(test)]")
                .next()
                .unwrap_or(source)
                .matches("text!(")
                .count();
            for literal in literals_after(source, calls) {
                seen += 1;
                let template = as_template(&literal);
                if !known.contains(&template.as_str()) {
                    missing.push(template);
                }
            }
        }
        assert!(seen >= 30, "the scan found only {seen} phrases");
        assert!(missing.is_empty(), "no Russian for: {missing:#?}");
    }

    /// Отрицательный контроль обхода старых источников: перенос строки,
    /// экранированные кавычки и именованные подстановки не скрывают отказ.
    #[test]
    fn the_source_guard_notices_an_untranslated_refusal() {
        let source = r#"
            Err("a new refusal".into());
            refuse(
                "a new destination refusal".to_string()
            );
            first: format!(
                "new \"{name}\" refusal; \
                 count {count}",
            );
        "#;
        let templates: Vec<_> = literals_after(source, &["Err(", "refuse(", "format!("])
            .iter()
            .map(|literal| as_template(literal))
            .collect();
        assert_eq!(
            templates,
            [
                "a new refusal",
                "a new destination refusal",
                "new \"{}\" refusal; count {}"
            ]
        );
        for template in templates {
            assert!(!Phrase::ALL
                .iter()
                .any(|phrase| phrase.english() == template));
        }
    }
}
