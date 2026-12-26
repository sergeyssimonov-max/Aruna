//! Команды проверки издания, сборки и отмены.

use super::said;
use crate::build::{self, Building, PendingUpdates};
use crate::dto::{BuildFailure, BuildReport};
use crate::read::named_package;

#[tauri::command(async)]
#[specta::specta]
pub(super) fn corpus_update(
    path: String,
    pending: tauri::State<'_, PendingUpdates>,
) -> Result<bool, String> {
    let path = std::path::Path::new(&path);
    named_package(path).map_err(said)?;
    let update = aruna::editions::check_update(path).map_err(|e| match e {
        aruna::error::ArunaError::Edition(issue) => issue.russian().to_owned(),
        _ => "Не удалось проверить новые издания на Zenodo – сохраненную библиотеку можно читать без сети.".into(),
    })?;
    let available = update.is_some();
    pending.remember(path.to_owned(), update);
    Ok(available)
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
pub(super) async fn build_corpus(
    app: tauri::AppHandle,
    state: tauri::State<'_, Building>,
    destination: Option<String>,
) -> Result<BuildReport, BuildFailure> {
    build::start(app, state.inner(), destination, None).await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn build_update(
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
pub(super) fn cancel_build(state: tauri::State<'_, Building>) {
    state.stop();
}
