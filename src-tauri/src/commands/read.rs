//! Команды чтения сведений об установленном издании корпуса.

#[cfg(doc)]
use super::inventory::corpus_location;
use super::said;
use crate::dto::{CorpusOverview, CorpusStats, XmlSummary};
use crate::read::{named_package, read_overview, read_stats, read_xml_summary};
use std::path::Path;

/// Числа о пакете, который лежит по этому пути.
///
/// Путь приходит от окна, а окно берет его из [`corpus_location`] – своей
/// второй догадки о том, где лежит пакет, здесь нет.
// **`async` здесь не про ожидание, а про поток.** Без него команда исполняется
// на главном потоке – правило Tauri: синхронная команда остается на главном,
// помеченная `async` уходит в `async_runtime::spawn`. Работа тут не мгновенная:
// манифест – без малого девять мегабайт разбора, а запасной путь – обход
// десятков тысяч файлов; и то и другое на главном потоке подвешивает окно ровно
// на свою длительность, что запрещает 4.9.7.
//
// Комментарий намеренно обычный, а не доксрока: доксроки команд specta
// переносит в `bindings.ts`, и объяснение про поток уехало бы в продукт,
// которому оно не адресовано.
#[tauri::command(async)]
#[specta::specta]
pub(super) fn corpus_stats(path: String) -> Result<CorpusStats, String> {
    let package = Path::new(&path);
    named_package(package).map_err(said)?;
    read_stats(package).map_err(said)
}

/// Что разборщик сказал о документах пакета, лежащего по этому пути.
///
/// Путь приходит от окна из [`corpus_location`], как и у [`corpus_stats`].
// `async` по той же причине, что у `corpus_stats`: манифест – без малого
// девять мегабайт разбора, и на главном потоке это подвешивает окно ровно на
// свою длительность.
#[tauri::command(async)]
#[specta::specta]
pub(super) fn corpus_xml(path: String) -> Result<XmlSummary, String> {
    let package = Path::new(&path);
    named_package(package).map_err(said)?;
    read_xml_summary(package).map_err(said)
}

#[tauri::command(async)]
#[specta::specta]
pub(super) fn corpus_overview(path: String) -> Result<CorpusOverview, String> {
    let package = Path::new(&path);
    named_package(package).map_err(said)?;
    Ok(read_overview(package))
}

#[tauri::command(async)]
#[specta::specta]
pub(super) fn corpus_edition(path: String) -> Result<Option<String>, String> {
    let path = Path::new(&path);
    named_package(path).map_err(said)?;
    aruna::editions::installed_caption(path)
        .map_err(|_| "Не удалось прочитать сведения об издании.".to_owned())
}
