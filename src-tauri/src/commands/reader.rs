//! Читалка получает ключ из дерева. Пути к XML и PDF выбирает только манифест.
mod dto;
mod package;

use aruna::{document::Document, error::ArunaError, pdf::layout::reading, sha256::sha256_hex};
use dto::{CthNode, FragmentDoc, FragmentKey};
use package::{with_package, Entry, Package};
use std::path::{Path, PathBuf};
use tauri_plugin_dialog::DialogExt;

const XML_ERROR: &str = "Не удалось прочитать разметку этой рукописи.";
const NO_PDF: &str = "Для этой рукописи нет готового PDF.";
const SAVE_ERROR: &str = "Не удалось сохранить PDF.";

#[tauri::command(async)]
#[specta::specta]
pub(super) fn corpus_tree(pkg: String) -> Result<Vec<CthNode>, String> {
    with_package(Path::new(&pkg), Package::tree)
}

#[tauri::command(async)]
#[specta::specta]
pub(super) fn corpus_fragment(pkg: String, cth: u32, id: String) -> Result<FragmentDoc, String> {
    let root = Path::new(&pkg);
    with_package(root, |package| {
        let entry = package.find(cth, &id)?;
        read_fragment(root, entry, cth, id)
    })
}

fn read_fragment(root: &Path, entry: &Entry, cth: u32, id: String) -> Result<FragmentDoc, String> {
    let bytes = package::read_file(&root.join(&entry.file)).ok_or(XML_ERROR)?;
    if sha256_hex(&bytes) != entry.sha256 {
        return Err(XML_ERROR.into());
    }
    let doc = Document::read(&bytes).map_err(|_| XML_ERROR)?;
    let manuscript = reading::manuscript(&doc);
    let pages = dto::pages(manuscript.lines);
    if pages.is_empty() {
        return Err(XML_ERROR.into());
    }
    Ok(FragmentDoc {
        key: FragmentKey { cth, id },
        cth,
        cth_name: package::title(cth),
        notes: dto::parts(manuscript.notes),
        pages,
        pdf: entry.pdf_path(root).is_some(),
        label: entry.siglum.clone(),
        detail: entry.detail.clone(),
        meta: entry.meta.clone(),
    })
}

#[tauri::command(async)]
#[specta::specta]
pub(super) fn save_pdf(
    pkg: String,
    cth: u32,
    id: String,
    app: tauri::AppHandle,
) -> Result<(), String> {
    save_with(Path::new(&pkg), cth, &id, |name| {
        app.dialog()
            .file()
            .add_filter("PDF", &["pdf"])
            .set_file_name(name)
            .blocking_save_file()
            .map(|f| f.into_path().map_err(|_| SAVE_ERROR.to_owned()))
            .transpose()
    })
}

// Снимок до диалога: пока читатель выбирает место, библиотеку могут пересобрать.
fn save_with(
    root: &Path,
    cth: u32,
    id: &str,
    choose: impl FnOnce(&str) -> Result<Option<PathBuf>, String>,
) -> Result<(), String> {
    let (pdf, bytes) = with_package(root, |package| {
        let pdf = package.find(cth, id)?.pdf_path(root).ok_or(NO_PDF)?;
        let bytes = package::read_file(&pdf)
            .filter(|b| b.starts_with(b"%PDF-"))
            .ok_or(NO_PDF)?;
        Ok((pdf, bytes))
    })?;
    let name = pdf.file_name().and_then(|n| n.to_str()).ok_or(NO_PDF)?;
    let Some(target) = choose(name)? else {
        return Ok(());
    };
    let parent = target
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .ok_or(SAVE_ERROR)?;
    if parent.starts_with(root.canonicalize().map_err(|_| SAVE_ERROR)?) {
        return Err("Выберите место за пределами библиотеки.".into());
    }
    aruna::paths::write_atomic(&target, &bytes).map_err(|error| {
        // Исходный PDF остается в библиотеке, поэтому второй файл для
        // восстановления после неудачной замены здесь не нужен.
        if let ArunaError::Replace { scratch, .. } = error {
            let _ = std::fs::remove_file(scratch);
        }
        SAVE_ERROR.into()
    })
}

#[cfg(test)]
mod tests;
