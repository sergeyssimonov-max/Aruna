//! Расположение библиотеки и восстановление пакета.

use super::said;
use crate::build;
use crate::dto::{CommandError, CorpusLocation};
use crate::read::{is_link, named_package};
use aruna::error::ArunaError;
use std::path::{Path, PathBuf};

#[tauri::command(async)]
#[specta::specta]
pub(super) fn corpus_location(app: tauri::AppHandle) -> Result<CorpusLocation, String> {
    let downloads = aruna::paths::downloads_dir().map_err(|_| said(CommandError::Downloads))?;
    use tauri::Manager as _;
    let chosen = app
        .path()
        .app_config_dir()
        .ok()
        .and_then(|dir| build::last_library(&dir));
    locate_reader(&downloads, chosen)
}

pub(super) fn reader_paths(parent: &Path) -> Result<(PathBuf, PathBuf), String> {
    aruna::export::reader_paths(parent).map_err(|error| {
        // В выпуске плагин журнала не подключен, поэтому оставляем и stderr.
        let diagnostic = format!("Не удалось проверить папку библиотеки {}. {error}", parent.display());
        log::error!("{diagnostic}");
        eprintln!("Aruna: {diagnostic}");

        match error {
            ArunaError::ExportInvalid { count, .. } => {
                format!("Не удалось открыть библиотеку. Проблем при проверке – {count}.")
            }
            ArunaError::Edition(issue) => {
                format!("Не удалось проверить папку библиотеки. {}", issue.russian())
            }
            ArunaError::PublishBusy { .. } => {
                "Другой запуск Aruna еще публикует библиотеку. Дождитесь его окончания и попробуйте снова."
                    .into()
            }
            _ => "Не удалось проверить папку библиотеки.".into(),
        }
    })
}

pub(super) fn locate_reader(
    downloads: &Path,
    chosen: Option<PathBuf>,
) -> Result<CorpusLocation, String> {
    let mut chosen = chosen.filter(|p| p != downloads);
    let (mut package, mut inventory) = reader_paths(chosen.as_deref().unwrap_or(downloads))?;
    if chosen.is_some() && (!package.is_dir() || named_package(&package).is_err()) {
        chosen = None;
        (package, inventory) = reader_paths(downloads)?;
    }
    Ok(CorpusLocation {
        destination: chosen.map(|p| p.display().to_string()),
        downloads: downloads.display().to_string(),
        package: package.display().to_string(),
        inventory: inventory.display().to_string(),
        package_exists: package.is_dir(),
        inventory_exists: named_inventory(&inventory).is_ok(),
    })
}

/// Проверка без Tauri, чтобы обе отказные ветки проверялись тестом.
///
/// Два условия, и второе не лишнее: окно узнает об описи заранее – при чтении
/// папки или из отчета сборки – а нажимают на кнопку позже, и между тем и
/// другим файл могли убрать.
pub(crate) fn named_inventory(path: &Path) -> Result<(), CommandError> {
    check_inventory_file(path, inventory_stem(path)?)
}

// Decide which package name is being requested before recovery can restore its files.
fn inventory_stem(path: &Path) -> Result<&str, CommandError> {
    path.file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_suffix(".html"))
        .filter(|name| aruna::editions::is_package_name(name))
        .ok_or(CommandError::NotInventory)
}

fn check_inventory_file(path: &Path, stem: &str) -> Result<(), CommandError> {
    let parent = path.parent();
    // Previously supported standalone inventories may be anywhere. New edition
    // files opened by the window always belong to their matching package.
    if parent.is_some_and(is_link)
        || (!matches!(stem, aruna::export::PACKAGE | aruna::export::LEGACY_PACKAGE)
            && parent.and_then(|p| p.file_name()).and_then(|n| n.to_str()) != Some(stem))
    {
        return Err(CommandError::NotInventory);
    }
    // Ссылка под именем описи – не опись: opener открыл бы то, на что она
    // указывает. Ядро опись ссылкой не пишет.
    if is_link(path) {
        return Err(CommandError::NotInventory);
    }
    if !path.is_file() {
        return Err(CommandError::InventoryGone);
    }
    Ok(())
}
