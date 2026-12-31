//! Команды чтения сведений об установленном издании корпуса.

#[cfg(doc)]
use super::inventory::corpus_location;
use super::said;
use crate::dto::{CorpusOverview, CorpusStats, XmlSummary};
use crate::read::{named_package, read_overview, read_stats, read_xml_summary};
use std::path::Path;

// Передаем в пул владеющую строку пути. Проверка каталога, чтение,
// разбор и возможный обход десятков тысяч файлов выполняются вместе.
async fn read_package<T: Send + 'static>(
    path: String,
    read: impl FnOnce(&Path) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = Path::new(&path);
        named_package(root).map_err(said)?;
        let before = crate::read::PackageStamp::read(root);
        let result = read(root);
        if before != crate::read::PackageStamp::read(root) {
            return Err("Библиотека изменилась. Откройте ее заново.".into());
        }
        result
    })
    .await
    .map_err(|_| "Не удалось прочитать сведения о пакете.".to_owned())?
}

/// Числа о пакете, который лежит по этому пути.
///
/// Путь приходит от окна, а окно берет его из [`corpus_location`] – своей
/// второй догадки о том, где лежит пакет, здесь нет.
#[tauri::command]
#[specta::specta]
pub(super) async fn corpus_stats(path: String) -> Result<CorpusStats, String> {
    read_package(path, |package| read_stats(package).map_err(said)).await
}

/// Что разборщик сказал о документах пакета, лежащего по этому пути.
///
/// Путь приходит от окна из [`corpus_location`], как и у [`corpus_stats`].
#[tauri::command]
#[specta::specta]
pub(super) async fn corpus_xml(path: String) -> Result<XmlSummary, String> {
    read_package(path, |package| read_xml_summary(package).map_err(said)).await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn corpus_overview(path: String) -> Result<CorpusOverview, String> {
    read_package(path, |package| Ok(read_overview(package))).await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn corpus_edition(path: String) -> Result<Option<String>, String> {
    read_package(path, |package| {
        aruna::editions::installed_caption(package)
            .map_err(|_| "Не удалось прочитать сведения об издании.".to_owned())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn overview_rejects_replacement_during_read() {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join("TLHdig_Beta_0.4");
        fs::create_dir(&package).unwrap();
        let manifest = package.join(aruna::export::MANIFEST);
        fs::write(&manifest, "{}").unwrap();
        let result = tauri::async_runtime::block_on(read_package(
            package.display().to_string(),
            move |root| {
                let info = read_overview(root);
                let next = root.join("next");
                fs::write(&next, "{}").unwrap();
                fs::rename(next, manifest).unwrap();
                Ok(info)
            },
        ));
        assert_eq!(
            result.err().as_deref(),
            Some("Библиотека изменилась. Откройте ее заново.")
        );
    }
}
