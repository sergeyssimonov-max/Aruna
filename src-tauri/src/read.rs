//! Сведения о готовом пакете для окна сборки.
//!
//! Статистику, сводку XML и подпись издания читаем из `manifest.json`.
//! Обход каталога позволяет восстановить только статистику корпуса.

use crate::dto::{
    counted, CommandError, CorpusOverview, CorpusStats, Fonts, GroupSize, OverviewStats, Spread,
    StatsSource, XmlDocument, XmlLimitCount, XmlLimitDocument, XmlReasonCount, XmlSummary,
};
use manifest_xml::{Manifest as XmlManifest, XmlSection};
use serde_json::value::RawValue;
use std::path::{Path, PathBuf};

/// Ошибки подсчета рукописей и групп. В окно не передаем путь к пакету.
#[derive(Debug, thiserror::Error)]
pub(crate) enum StatsError {
    #[error("пакет по этому пути не найден")]
    Missing,
    #[error("каталог пакета не читается: {0}")]
    Read(String),
}

/// Отсутствие секции `xml` в старом пакете отличается от ошибки чтения.
#[derive(Debug, thiserror::Error)]
pub(crate) enum XmlSummaryError {
    #[error("пакет по этому пути не найден")]
    Missing,
    #[error("манифест пакета не читается")]
    Unreadable,
    #[error("манифест пакета не содержит сведений о разметке")]
    Absent,
}

/// Проверяет допустимость имени пакета и отклоняет символические ссылки.
///
/// Наличие каталога проверяют сами команды, чтобы окно могло отличить
/// недопустимый путь от отсутствующего пакета.
pub(crate) fn named_package(path: &Path) -> Result<(), CommandError> {
    if !path
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(aruna::editions::is_package_name)
    {
        return Err(CommandError::NotPackage);
    }
    if is_link(path) {
        return Err(CommandError::NotPackage);
    }
    Ok(())
}

/// Проверяет последний компонент пути. Убираем завершающий `/`, иначе
/// `lstat` перейдет по ссылке, хотя `file_name` вернет имя самой ссылки.
pub(crate) fn is_link(path: &Path) -> bool {
    let path: PathBuf = path.components().collect();
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Предел манифеста совпадает с ограничением при проверке пакета в ядре.
pub(crate) use aruna::export::validate::MAX_MANIFEST as MANIFEST_LIMIT;

// run.id воспроизводим. При пересборке с теми же входными данными он
// не отличает старый каталог от нового. ctime учитывает и правку на месте
// с восстановлением прежнего mtime.
#[derive(PartialEq, Eq)]
pub(crate) struct PackageStamp {
    directory: (u64, u64),
    manifest: (u64, u64),
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl PackageStamp {
    pub(crate) fn read(root: &Path) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        let dir = root.symlink_metadata().ok()?;
        let file = root.join(aruna::export::MANIFEST).symlink_metadata().ok()?;
        if !dir.is_dir() || !file.is_file() || file.len() > MANIFEST_LIMIT {
            return None;
        }
        Some(Self {
            directory: (dir.dev(), dir.ino()),
            manifest: (file.dev(), file.ino()),
            size: file.len(),
            modified: (file.mtime(), file.mtime_nsec()),
            changed: (file.ctime(), file.ctime_nsec()),
        })
    }

    pub(crate) fn coarse_time(&self) -> bool {
        self.changed.1 == 0
    }
}

/// Проверяем до открытия. Открытие канала само может ждать бесконечно.
pub(crate) fn regular_size(path: &Path, limit: u64) -> Option<u64> {
    let meta = path.symlink_metadata().ok()?;
    (meta.is_file() && meta.len() <= limit).then_some(meta.len())
}

/// Для XML, PDF и манифеста действуют разные пределы, но одна политика
/// чтения. Не принимаем укороченную копию или выросший во время чтения файл.
pub(crate) fn read_regular(path: &Path, limit: u64) -> Option<Vec<u8>> {
    aruna::paths::read_regular(path, limit).ok()
}

pub(crate) fn read_manifest(package: &Path) -> Option<String> {
    let path = package.join(aruna::export::MANIFEST);
    String::from_utf8(read_regular(&path, MANIFEST_LIMIT)?).ok()
}

/// Поля манифеста для независимого чтения сводки XML.
mod manifest_xml {
    #[derive(serde::Deserialize)]
    pub(super) struct Manifest {
        pub(super) xml: Option<XmlSection>,
    }

    #[derive(serde::Deserialize)]
    pub(super) struct XmlSection {
        pub(super) documents: usize,
        pub(super) well_formed: usize,
        pub(super) not_well_formed: usize,
        #[serde(default)]
        pub(super) by_reason: std::collections::BTreeMap<String, usize>,
        #[serde(default)]
        pub(super) not_well_formed_documents: Vec<Entry>,
        // В пакетах до 10.09.2026 нет сведений о пределах разборщика и итогов.
        // Остальная часть сводки остается доступной.
        #[serde(default)]
        pub(super) beyond_this_parser: Option<BeyondSection>,
        #[serde(default)]
        pub(super) totals: Option<Totals>,
    }

    #[derive(serde::Deserialize, Default)]
    pub(super) struct BeyondSection {
        #[serde(default)]
        pub(super) documents: usize,
        #[serde(default)]
        pub(super) by_limit: std::collections::BTreeMap<String, usize>,
        #[serde(default)]
        pub(super) documents_beyond_this_parser: Vec<LimitEntry>,
    }

    #[derive(serde::Deserialize, Default)]
    pub(super) struct Totals {
        #[serde(default)]
        pub(super) not_well_formed_xml: Total,
        #[serde(default)]
        pub(super) objected_to_by_a_conforming_parser: Total,
    }

    #[derive(serde::Deserialize, Default)]
    pub(super) struct Total {
        #[serde(default)]
        pub(super) documents: usize,
    }

    #[derive(serde::Deserialize)]
    pub(super) struct Entry {
        pub(super) file: String,
        pub(super) reason: String,
        pub(super) line: usize,
        pub(super) column: usize,
    }

    #[derive(serde::Deserialize)]
    pub(super) struct LimitEntry {
        pub(super) file: String,
        pub(super) limit: String,
        pub(super) line: usize,
        pub(super) column: usize,
    }
}

/// Возвращает результаты разбора при сборке пакета без повторного чтения XML.
pub(crate) fn read_xml_summary(package: &Path) -> Result<XmlSummary, XmlSummaryError> {
    if !package.is_dir() {
        return Err(XmlSummaryError::Missing);
    }
    let text = read_manifest(package).ok_or(XmlSummaryError::Unreadable)?;
    parse_xml_summary(&text)
}

fn parse_xml_summary(text: &str) -> Result<XmlSummary, XmlSummaryError> {
    let manifest: XmlManifest =
        serde_json::from_str(text).map_err(|_| XmlSummaryError::Unreadable)?;
    let section = manifest.xml.ok_or(XmlSummaryError::Absent)?;
    Ok(xml_summary(section))
}

fn xml_summary(section: XmlSection) -> XmlSummary {
    let beyond = section.beyond_this_parser.unwrap_or_default();
    let totals = section.totals.unwrap_or_default();
    XmlSummary {
        documents: counted(section.documents),
        read: counted(section.well_formed),
        unread: counted(section.not_well_formed),
        reasons: section
            .by_reason
            .into_iter()
            .map(|(reason, documents)| XmlReasonCount {
                reason,
                documents: counted(documents),
            })
            .collect(),
        documents_not_well_formed: section
            .not_well_formed_documents
            .into_iter()
            .map(|entry| XmlDocument {
                file: entry.file,
                reason: entry.reason,
                line: counted(entry.line),
                column: counted(entry.column),
            })
            .collect(),
        beyond_this_parser: counted(beyond.documents),
        limits: beyond
            .by_limit
            .into_iter()
            .map(|(limit, documents)| XmlLimitCount {
                limit,
                documents: counted(documents),
            })
            .collect(),
        documents_beyond_this_parser: beyond
            .documents_beyond_this_parser
            .into_iter()
            .map(|entry| XmlLimitDocument {
                file: entry.file,
                limit: entry.limit,
                line: counted(entry.line),
                column: counted(entry.column),
            })
            .collect(),
        // Какие ограничения разборщика входят в итоги, определяет ядро.
        // Для старых пакетов оставляем нули.
        not_well_formed_xml: counted(totals.not_well_formed_xml.documents),
        objected_to: counted(totals.objected_to_by_a_conforming_parser.documents),
    }
}

/// Если статистика манифеста недоступна, ядро считает файлы в каталоге.
pub(crate) fn read_stats(package: &Path) -> Result<CorpusStats, StatsError> {
    stats_or_walk(package, counts_from_manifest(package))
}

fn stats_or_walk(package: &Path, stats: Option<CorpusStats>) -> Result<CorpusStats, StatsError> {
    stats.map_or_else(|| walk_stats(package), Ok)
}

fn walk_stats(package: &Path) -> Result<CorpusStats, StatsError> {
    let walked = aruna::export::count_package(package).map_err(|err| match err {
        aruna::export::CountError::NotAPackage => StatsError::Missing,
        aruna::export::CountError::Read(err) => StatsError::Read(err.to_string()),
    })?;
    Ok(CorpusStats {
        manuscripts: counted(walked.documents),
        groups: counted(walked.groups),
        source: StatsSource::Walk,
        spread: wire_spread(walked.spread),
        // Для статистики шрифтов нужно содержимое рукописей.
        fonts: None,
    })
}

/// Итоговые счетчики экспорта из секции `counts`.
#[derive(serde::Deserialize)]
struct Counts {
    documents: usize,
    groups: usize,
}

#[derive(serde::Deserialize)]
struct Group {
    label: String,
    // Для разбивки нужна только длина массива. Serde пропускает поля рукописей.
    #[serde(default)]
    documents: Vec<serde::de::IgnoredAny>,
}

/// Карта аномалий учитывает и новые категории, добавленные при экспорте.
#[derive(serde::Deserialize)]
struct FontsEntry {
    documents_not_in_nfc: usize,
    documents_with_private_use: usize,
    #[serde(default)]
    private_use_points: Vec<serde::de::IgnoredAny>,
    #[serde(default)]
    anomalies: std::collections::BTreeMap<String, usize>,
}

#[derive(serde::Deserialize)]
struct StatsManifest {
    counts: Counts,
    // Без списка групп доступны общие итоги, но нет разбивки.
    #[serde(default)]
    groups: Vec<Group>,
    #[serde(default)]
    fonts: Option<FontsEntry>,
}

pub(crate) fn counts_from_manifest(package: &Path) -> Option<CorpusStats> {
    let text = read_manifest(package)?;
    parse_stats(&text)
}

fn parse_stats(text: &str) -> Option<CorpusStats> {
    serde_json::from_str(text).ok().map(wire_stats)
}

fn wire_stats(manifest: StatsManifest) -> CorpusStats {
    CorpusStats {
        manuscripts: counted(manifest.counts.documents),
        groups: counted(manifest.counts.groups),
        source: StatsSource::Manifest,
        spread: wire_spread(aruna::export::spread(
            manifest
                .groups
                .into_iter()
                .map(|group| (group.label, group.documents.len())),
        )),
        fonts: manifest.fonts.map(|fonts| Fonts {
            not_in_nfc: counted(fonts.documents_not_in_nfc),
            with_private_use: counted(fonts.documents_with_private_use),
            private_use_points: counted(fonts.private_use_points.len()),
            // Манифест мог быть поврежден. Насыщаем сумму до
            // преобразования в u32, пока еще нельзя потерять старшие биты.
            anomalies: counted(
                fonts
                    .anomalies
                    .into_values()
                    .fold(0usize, usize::saturating_add),
            ),
        }),
    }
}

/// Малые секции заимствуем из исходного JSON и разбираем независимо друг от друга.
#[derive(serde::Deserialize)]
struct OverviewManifest<'a> {
    #[serde(borrow)]
    counts: Option<&'a RawValue>,
    // Самая большая секция. Считаем документы при первом проходе.
    // Отсутствие groups допустимо, явный null требует обхода каталога.
    #[serde(default)]
    groups: Vec<Group>,
    #[serde(borrow)]
    fonts: Option<&'a RawValue>,
    #[serde(borrow)]
    xml: Option<&'a RawValue>,
    #[serde(borrow)]
    source: Option<&'a RawValue>,
}

impl OverviewManifest<'_> {
    fn stats(self) -> Option<CorpusStats> {
        Some(wire_stats(StatsManifest {
            counts: serde_json::from_str(self.counts?.get()).ok()?,
            groups: self.groups,
            fonts: self
                .fonts
                .map(|value| serde_json::from_str(value.get()))
                .transpose()
                .ok()?,
        }))
    }
}

/// Собирает сводку за один проход по манифесту, если его структура это позволяет.
pub(crate) fn read_overview(package: &Path) -> CorpusOverview {
    let Some(text) = read_manifest(package) else {
        return CorpusOverview {
            stats: overview_stats(package, None),
            xml: None,
            edition: None,
        };
    };
    let Ok(manifest) = serde_json::from_str::<OverviewManifest<'_>>(&text) else {
        // Например, повтор поля `xml` мешает общему разбору, но не чтению
        // статистики. Применяем те же правила, что и в отдельных командах.
        return CorpusOverview {
            stats: overview_stats(package, parse_stats(&text)),
            xml: parse_xml_summary(&text).ok(),
            edition: aruna::editions::installed_caption(package).ok().flatten(),
        };
    };
    let xml = manifest
        .xml
        .and_then(|value| serde_json::from_str(value.get()).ok())
        .map(xml_summary);
    let edition = package.file_name().and_then(|name| {
        aruna::editions::caption_from_manifest_source(
            manifest.source.map(RawValue::get),
            name.to_str()?,
        )
        .ok()
        .flatten()
    });
    let stats = manifest.stats();
    // Все заимствования завершены. Освобождаем буфер до возможного обхода.
    drop(text);
    CorpusOverview {
        stats: overview_stats(package, stats),
        xml,
        edition,
    }
}

fn overview_stats(package: &Path, stats: Option<CorpusStats>) -> OverviewStats {
    match stats_or_walk(package, stats) {
        Ok(stats) => OverviewStats::Ok(stats),
        Err(error) => OverviewStats::Error(error.to_string()),
    }
}

/// Ядро рассчитывает разбивку для обоих источников. Окно получает счетчики `u32`.
pub(crate) fn wire_spread(spread: aruna::export::Spread) -> Spread {
    Spread {
        largest: spread.largest.map(|group| GroupSize {
            label: group.label,
            fragments: counted(group.fragments),
        }),
        singletons: counted(spread.singletons),
        without_cth: counted(spread.without_cth),
    }
}
