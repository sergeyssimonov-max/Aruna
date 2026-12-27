//! Доступ к файлам уже выбранной записи. Снимок каталога не гарантирует
//! неизменность XML или PDF на диске.
use super::{Entry, Pdf};
use crate::commands::reader::{ReaderError, ReaderResult};
use aruna::export::{naming, MAX_DOCUMENT};
use std::path::{Path, PathBuf};

// Имя для диалога и содержимое для записи относятся к одной версии файла.
pub(in crate::commands::reader) struct PdfSnapshot {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl Entry {
    pub fn verified_xml(&self, root: &Path) -> ReaderResult<Vec<u8>> {
        let bytes = read_file(&root.join(&self.file)).ok_or(ReaderError::Xml)?;
        if aruna::sha256::sha256_hex(&bytes) != self.sha256 {
            return Err(ReaderError::Xml);
        }
        Ok(bytes)
    }

    // Для кнопки достаточно проверить путь и размер. Сам PDF читаем при сохранении.
    pub fn has_pdf(&self, root: &Path) -> bool {
        self.pdf_path(root).is_some()
    }

    pub fn pdf_snapshot(&self, root: &Path) -> ReaderResult<PdfSnapshot> {
        let path = self.pdf_path(root).ok_or(ReaderError::NoPdf)?;
        // После открытия листа XML мог измениться. Снова проверяем его
        // по той же записи манифеста, из которой взяли путь к PDF.
        self.verified_xml(root)?;
        let bytes = read_file(&path)
            .filter(|b| b.starts_with(b"%PDF-") && b.trim_ascii_end().ends_with(b"%%EOF"))
            .ok_or(ReaderError::NoPdf)?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(ReaderError::NoPdf)?;
        Ok(PdfSnapshot {
            name: name.to_owned(),
            bytes,
        })
    }

    fn pdf_path(&self, root: &Path) -> Option<PathBuf> {
        let Pdf::Ready(path) = self.pdf.as_ref()? else {
            return None;
        };
        if *path != naming::pdf_path(&self.file) {
            return None;
        }
        let pdf = root.join(path);
        if !parent_is_directory(&pdf) {
            return None;
        }
        crate::read::regular_size(&pdf, MAX_DOCUMENT)?;
        Some(pdf)
    }
}

// Не переходим по символической ссылке вместо каталога группы CTH.
fn parent_is_directory(file: &Path) -> bool {
    file.parent()
        .and_then(|dir| dir.symlink_metadata().ok())
        .is_some_and(|m| m.is_dir())
}

fn read_file(path: &Path) -> Option<Vec<u8>> {
    if !parent_is_directory(path) {
        return None;
    }
    crate::read::read_regular(path, MAX_DOCUMENT)
}
