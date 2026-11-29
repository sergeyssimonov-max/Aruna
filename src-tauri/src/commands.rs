//! Команды окна и единая регистрация для IPC и генерации bindings.

use crate::build::{self, Building, PendingUpdates};
use crate::dto::{
    BuildFailure, BuildProgress, BuildReport, CommandError, CorpusLocation, CorpusOverview,
    CorpusStats, XmlSummary,
};
use crate::read::{is_link, named_package, read_overview, read_stats, read_xml_summary};
use aruna::error::ArunaError;
use std::path::{Path, PathBuf};

/// Ошибка команды – предложение, а не структура.
///
/// Разбирать в окне нечего ни у читающих команд, ни у открытия описи: отказ
/// показывается целиком, как он написан, и ветвиться по нему окну незачем.
/// Тегированная структура появляется там, где ветвление есть: у сборки, где
/// кодов двадцать девять (двадцать шесть у ядра, три у оболочки) и от них
/// зависит, предлагать ли повтор (`BuildFailure`).
/// Проводной вид при этом тот же, что был до specta: голая строка.
pub(super) fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[tauri::command]
#[specta::specta]
fn startup_font_check_failed(fonts: tauri::State<crate::FontResources>) -> bool {
    fonts.failed()
}

#[tauri::command(async)]
#[specta::specta]
fn corpus_location(app: tauri::AppHandle) -> Result<CorpusLocation, String> {
    let downloads = aruna::paths::downloads_dir().map_err(|_| said(CommandError::Downloads))?;
    use tauri::Manager as _;
    let chosen = app
        .path()
        .app_config_dir()
        .ok()
        .and_then(|dir| build::last_library(&dir));
    locate_reader(&downloads, chosen)
}

fn reader_paths(
    parent: &std::path::Path,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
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

fn locate_reader(
    downloads: &std::path::Path,
    chosen: Option<std::path::PathBuf>,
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
async fn open_inventory(app: tauri::AppHandle, path: String) -> Result<(), String> {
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

fn check_inventory_for_opening(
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
pub(super) fn named_inventory(path: &std::path::Path) -> Result<(), CommandError> {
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

#[tauri::command(async)]
#[specta::specta]
fn corpus_edition(path: String) -> Result<Option<String>, String> {
    let path = std::path::Path::new(&path);
    named_package(path).map_err(said)?;
    aruna::editions::installed_caption(path)
        .map_err(|_| "Не удалось прочитать сведения об издании.".to_owned())
}

#[tauri::command(async)]
#[specta::specta]
fn corpus_update(path: String, pending: tauri::State<'_, PendingUpdates>) -> Result<bool, String> {
    let path = std::path::Path::new(&path);
    named_package(path).map_err(said)?;
    let update = aruna::editions::check_update(path).map_err(|e| match e {
        aruna::error::ArunaError::Edition(issue) => issue.russian().to_owned(),
        _ => "Не удалось проверить новые издания на Zenodo. Сохраненная опись доступна.".into(),
    })?;
    let available = update.is_some();
    pending.remember(path.to_owned(), update);
    Ok(available)
}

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
fn corpus_stats(path: String) -> Result<CorpusStats, String> {
    let package = std::path::Path::new(&path);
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
fn corpus_xml(path: String) -> Result<XmlSummary, String> {
    let package = std::path::Path::new(&path);
    named_package(package).map_err(said)?;
    read_xml_summary(package).map_err(said)
}

#[tauri::command(async)]
#[specta::specta]
fn corpus_overview(path: String) -> Result<CorpusOverview, String> {
    let package = std::path::Path::new(&path);
    named_package(package).map_err(said)?;
    Ok(read_overview(package))
}

/// Собрать корпус и сказать, что вышло.
///
/// Ядро выбирает текущее издание TLHdig на Zenodo, как при сборке из консоли.
/// Команда не принимает путь к архиву. **Назначение выбирается:**
/// `destination` – папка, названная человеком, `null` – папка загрузок. Ядро
/// умело это с самого начала, `app::build_corpus_into`; окно до него не
/// дотягивалось. Путь приходит строкой и проверяется здесь: окно файловых ручек
/// не получает (§3 контракта).
///
/// Каждый пакет несет PDF всех документов. Каталог шрифтов берется у Tauri в
/// момент сборки и проверяется один раз, в `app::load_fonts` ядра (решение
/// владельца 18.10.2026, 4.3). Каталога ресурсов нет – ядро откажет
/// `font_missing`, как при отсутствующем файле.
///
/// Работа идет не в главном потоке. Сборка – это от шести секунд до двух
/// минут с PDF, а команда на главном потоке заморозила бы webview и заодно
/// все последующие вызовы, включая отмену.
#[tauri::command]
#[specta::specta]
async fn build_corpus(
    app: tauri::AppHandle,
    state: tauri::State<'_, Building>,
    destination: Option<String>,
) -> Result<BuildReport, BuildFailure> {
    build::start(app, state.inner(), destination, None).await
}

#[tauri::command]
#[specta::specta]
async fn build_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, Building>,
    path: String,
) -> Result<BuildReport, BuildFailure> {
    build::start(app, state.inner(), None, Some(path.into())).await
}

/// Попросить текущую сборку остановиться.
///
/// Именно попросить: отмена в ядре кооперативная и проверяется в безопасных
/// местах – между документами, между чанками загрузки – а запрос метаданных
/// Zenodo (до десяти секунд), пересчет MD5 архива и все, что идет после начала
/// публикации, не прерываются вовсе. Поэтому окно после нажатия говорит
/// «останавливаю» и меняет это на «остановлено» только по отказу с
/// `cancelled` – подтверждение приходит дважды, как требует §3 контракта.
///
/// Ничего не делает, если сборки нет: нажатие по уже закончившемуся прогону –
/// не ошибка.
#[tauri::command]
#[specta::specta]
fn cancel_build(state: tauri::State<'_, Building>) {
    state.stop();
}

/// Команды и события, объявленные один раз.
///
/// Отсюда и рантайм (`invoke_handler`, `mount_events`), и типы для окна: то же
/// объявление порождает `frontend/src/bindings.ts`, поэтому имя команды,
/// написание ее аргумента и форма ответа не могут разойтись между Rust и
/// TypeScript – раньше их держала внимательность и один файл образцов.
pub(super) fn contract() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(tauri_specta::collect_commands![
            startup_font_check_failed,
            corpus_location,
            corpus_stats,
            corpus_overview,
            corpus_edition,
            corpus_update,
            build_update,
            corpus_xml,
            open_inventory,
            build_corpus,
            cancel_build
        ])
        .events(tauri_specta::collect_events![BuildProgress])
}

#[cfg(test)]
#[path = "tests/package_commands.rs"]
mod tests;
