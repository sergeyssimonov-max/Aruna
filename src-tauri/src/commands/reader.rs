//! Читалка получает ключ из дерева. Пути к XML и PDF выбирает только манифест.
mod dto;
mod fragments;
mod package;

use aruna::{document::Document, error::ArunaError, pdf::layout::reading};
use dto::{Cth, CthNode, FragmentDoc, FragmentKey};
use package::{with_package, Entry, Package};
use std::path::{Path, PathBuf};
use tauri_plugin_dialog::DialogExt;

// Текст ошибки нужен только на границе IPC. Внутри снимка и кеша
// передаем причину отказа, не выделяя строку для каждого ожидающего.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
enum ReaderError {
    #[error("Не удалось прочитать каталог библиотеки.")]
    Package,
    #[error("Рукопись не найдена в этом издании.")]
    NotFound,
    #[error("Библиотека изменилась. Откройте ее заново и выберите рукопись.")]
    StaleKey,
    #[error("Не удалось прочитать разметку этой рукописи.")]
    Xml,
    #[error("Для этой рукописи нет готового PDF.")]
    NoPdf,
    #[error("Не удалось сохранить PDF.")]
    Save,
    #[error("Выберите место за пределами библиотеки.")]
    InsideLibrary,
}

type ReaderResult<T> = Result<T, ReaderError>;

// Файловое чтение, разбор и ожидание другого запроса в OnceLock
// не должны занимать потоки, обслуживающие асинхронные команды окна.
async fn blocking<T: Send + 'static>(
    failure: ReaderError,
    work: impl FnOnce() -> ReaderResult<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .unwrap_or(Err(failure))
        .map_err(|error| error.to_string())
}

#[tauri::command]
#[specta::specta]
pub(super) async fn corpus_tree(pkg: String) -> Result<Vec<CthNode>, String> {
    blocking(ReaderError::Package, move || {
        with_package(Path::new(&pkg), Package::tree)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub(super) async fn corpus_fragment(
    pkg: String,
    cth: Cth,
    id: String,
) -> Result<FragmentDoc, String> {
    blocking(ReaderError::Xml, move || {
        let root = Path::new(&pkg);
        with_package(root, |package| {
            let entry = package.find(&cth, &id)?;
            read_fragment(root, &package.fragments, entry, cth, id)
        })
    })
    .await
}

fn read_fragment(
    root: &Path,
    cache: &fragments::Fragments,
    entry: &Entry,
    cth: Cth,
    id: String,
) -> ReaderResult<FragmentDoc> {
    let bytes = entry.verified_xml(root)?;
    let content = cache.read(&entry.sha256, &bytes)?;
    Ok(FragmentDoc {
        key: FragmentKey {
            cth: cth.clone(),
            id,
        },
        cth_name: package::title(&cth),
        cth,
        notes: content.notes.clone(),
        pages: content.pages.clone(),
        pdf: entry.has_pdf(root),
        label: entry.siglum.clone(),
        detail: entry.detail.clone(),
        meta: entry.meta(),
    })
}

#[tauri::command]
#[specta::specta]
pub(super) async fn save_pdf(
    pkg: String,
    cth: Cth,
    id: String,
    app: tauri::AppHandle,
) -> Result<(), String> {
    // Диалог может оставаться открытым долго. Не занимаем рабочий
    // поток асинхронных команд, пока читатель выбирает файл.
    blocking(ReaderError::Save, move || {
        save_with(Path::new(&pkg), cth, &id, |name| {
            app.dialog()
                .file()
                .add_filter("PDF", &["pdf"])
                .set_file_name(name)
                .blocking_save_file()
                .map(|f| f.into_path().map_err(|_| ReaderError::Save))
                .transpose()
        })
    })
    .await
}

fn save_with(
    root: &Path,
    cth: Cth,
    id: &str,
    choose: impl FnOnce(&str) -> ReaderResult<Option<PathBuf>>,
) -> ReaderResult<()> {
    // Пока читатель выбирает место, библиотеку могут пересобрать.
    let pdf = with_package(root, |package| package.find(&cth, id)?.pdf_snapshot(root))?;
    let Some(target) = choose(&pdf.name)? else {
        return Ok(());
    };
    let parent = target
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .ok_or(ReaderError::Save)?;
    if parent.starts_with(root.canonicalize().map_err(|_| ReaderError::Save)?) {
        return Err(ReaderError::InsideLibrary);
    }
    aruna::paths::write_atomic(&target, &pdf.bytes).map_err(|error| {
        // Исходный PDF остается в библиотеке, поэтому второй файл для
        // восстановления после неудачной замены здесь не нужен.
        if let ArunaError::Replace { scratch, .. } = error {
            let _ = std::fs::remove_file(scratch);
        }
        ReaderError::Save
    })
}

#[cfg(test)]
mod tests;
