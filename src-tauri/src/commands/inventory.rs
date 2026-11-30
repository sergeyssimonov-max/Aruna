//! Расположение библиотеки, восстановление пакета и открытие описи.

#[cfg(doc)]
use super::read::{corpus_stats, corpus_xml};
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
    if chosen.is_some() && !(named_package(&package).is_ok() && named_inventory(&inventory).is_ok())
    {
        chosen = None;
        (package, inventory) = reader_paths(downloads)?;
    }
    Ok(CorpusLocation {
        destination: chosen.map(|p| p.display().to_string()),
        downloads: downloads.display().to_string(),
        package: package.display().to_string(),
        inventory: inventory.display().to_string(),
        package_exists: package.is_dir(),
        inventory_exists: inventory.is_file(),
    })
}

/// Открыть опись тем, чем читатель обычно открывает HTML.
///
/// Открыть можно ровно один файл – опись, чье имя объявлено ядром; лежать она
/// при этом может где угодно, потому что «Собрать в папку…» кладет ее туда,
/// куда указал человек. Путь приходит от окна, как у [`corpus_stats`] и
/// [`corpus_xml`]: из [`corpus_location`] или из `BuildReport` той сборки,
/// которая его и написала.
// Комментарии ниже намеренно обычные, а не доксрока: доксроки команд specta
// переносит в `bindings.ts`, и объяснение, адресованное этому файлу, уехало бы
// в продукт – то же правило, что у `corpus_stats` про поток.
//
// **Почему это команда оболочки, а не вызов плагина из окна.** До 07.09.2026
// окно звало `openPath` плагина `opener` напрямую, и кнопка не работала ни в
// одной выпущенной сборке. Разрешение `opener:allow-open-path` включает
// команду, но не наполняет ее область путей – так и написано в самом плагине:
// «enables the open_path command without any pre-configured scope». Область
// осталась пустой, `is_path_allowed` вернул `false` обоими своими условиями, и
// на экран легло `Not allowed to open path …`. Наполнить область было нечем:
// область, разрешающая любой путь – это отмена области, а не ее настройка.
//
// Граница, которую область должна была дать, стоит здесь и уже. Rust-сторона
// плагина области не строит вовсе: `Scope::new` во всем плагине встречается
// только в `commands.rs`.
//
// `async` по той же причине, что у соседей: открытие запускает стороннюю
// программу, а синхронная команда осталась бы на главном потоке и подвесила бы
// окно на ее запуск, что запрещает 4.9.7.
#[tauri::command]
#[specta::specta]
pub(super) async fn open_inventory(app: tauri::AppHandle, path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || open_inventory_from_disk(&app, &path))
        .await
        .map_err(|_| said(CommandError::Opening))?
}

fn open_inventory_from_disk(app: &tauri::AppHandle, path: &str) -> Result<(), String> {
    use tauri::Manager as _;
    use tauri_plugin_opener::OpenerExt as _;

    let inventory = Path::new(path);
    let chosen = app
        .path()
        .app_config_dir()
        .ok()
        .and_then(|dir| build::last_library(&dir));
    let downloads = aruna::paths::downloads_dir().ok();
    check_inventory_for_opening(inventory, chosen.as_deref(), downloads.as_deref())?;
    let opener = app.opener();
    let view = app
        .path()
        .app_cache_dir()
        .ok()
        .and_then(|cache| crate::reader_inventory::prepare(inventory, &cache));
    if let Some(view) = view.as_deref().and_then(Path::to_str) {
        if opener.open_path(view, None::<&str>).is_ok() {
            return Ok(());
        }
    }
    opener
        .open_path(path, None::<&str>)
        .map_err(|_| said(CommandError::Opening))
}

pub(super) fn check_inventory_for_opening(
    inventory: &Path,
    chosen: Option<&Path>,
    downloads: Option<&Path>,
) -> Result<(), String> {
    // Only inspect the configured library parent. IPC also accepts standalone
    // inventories, whose location must not authorize recovery in another folder.
    let stem = inventory_stem(inventory).map_err(said)?;
    if let Some(package) = inventory
        .parent()
        .filter(|p| p.file_name() == Some(stem.as_ref()))
    {
        let parent = package
            .parent()
            .ok_or_else(|| said(CommandError::NotInventory))?;
        if let Some(root) = configured_library_root(parent, [chosen, downloads]) {
            reader_paths(&root)?;
        }
    }
    check_inventory_file(inventory, stem).map_err(said)
}

// An exact match keeps the configured spelling. For an alias, recovery must
// use the very directory we compared, even if the alias is later redirected.
fn configured_library_root(parent: &Path, configured: [Option<&Path>; 2]) -> Option<PathBuf> {
    if configured.contains(&Some(parent)) {
        return Some(parent.to_owned());
    }
    let resolved = parent.canonicalize().ok()?;
    for root in configured.into_iter().flatten() {
        if root.canonicalize().is_ok_and(|path| path == resolved) {
            return Some(resolved);
        }
    }
    None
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
