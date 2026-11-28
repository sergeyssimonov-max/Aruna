//! Present a saved inventory in the current layout without writing to the package.

use super::{inventory, naming, validate, PdfState, Placed, MANIFEST};
use crate::editions::{self, resolve_installed_source};
use crate::html::{has_current_inventory_layout, render_reader};
use crate::parse::{parse_cth_num, ManuscriptRecord, MISSING};
use crate::presentation::CorpusPresentation;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct SavedInventory {
    package: String,
    inventory: String,
    source: Source,
    groups: Vec<SavedGroup>,
}

#[derive(Deserialize)]
struct Source {
    label: String,
    #[serde(flatten)]
    edition: editions::Source,
}

#[derive(Deserialize)]
struct SavedGroup {
    label: String,
    documents: Vec<SavedDocument>,
}

#[derive(Deserialize)]
struct SavedDocument {
    siglum: String,
    title: String,
    file: PathBuf,
    lang: String,
    corpus: String,
    editor: String,
    year: String,
    inv: String,
}

/// Return a browser view for a legacy package, with its links still resolved
/// from `directory_url`, the file URL of the original package directory.
/// `None` leaves the saved inventory available as it stands: it may already
/// use the current layout or lack enough information to reproduce every link.
pub fn reader_inventory_html(inventory: &Path, directory_url: &str) -> Option<String> {
    let root = inventory.parent()?;
    let package = root.file_name()?.to_str()?;
    let name = inventory.file_name()?.to_str()?;
    if !editions::is_package_name(package)
        || name != editions::inventory_name(root)
        || !fs::symlink_metadata(root).ok()?.is_dir()
        || !fs::symlink_metadata(inventory).ok()?.is_file()
    {
        return None;
    }

    let saved_html = validate::read_inventory(inventory).ok()?;
    if has_current_inventory_layout(&saved_html) {
        return None;
    }
    let manifest_path = root.join(MANIFEST);
    if !fs::symlink_metadata(&manifest_path).ok()?.is_file() {
        return None;
    }
    let text = validate::read_bounded(&manifest_path, validate::MAX_MANIFEST).ok()?;
    let saved: SavedInventory = serde_json::from_str(&text).ok()?;
    if saved.package != package || saved.inventory != name {
        return None;
    }
    saved.render(&saved_html, directory_url)
}

impl SavedInventory {
    fn render(self, saved_html: &str, directory_url: &str) -> Option<String> {
        let (outside, links) = inventory::links_by_row(saved_html);
        if !outside.is_empty() {
            return None;
        }
        let mut records = Vec::with_capacity(links.len());
        let mut placed = Vec::with_capacity(links.len());
        let mut pdfs = Vec::with_capacity(links.len());
        let mut links = links.into_iter();
        let group_count = self.groups.len();
        let edition = resolve_installed_source(Some(self.source.edition), &self.package).ok()?;

        for group in self.groups {
            let directory = naming::dir_component(&group.label);
            let cth = (group.label != MISSING).then_some(group.label);
            let cth_num = cth.as_deref().and_then(parse_cth_num).unwrap_or(u32::MAX);
            for document in group.documents {
                let row = links.next()?;
                pdfs.push(document.saved_link(&directory, &row)?);
                placed.push(Placed {
                    relative: document.file,
                    label: document.siglum.clone(),
                });
                records.push(ManuscriptRecord {
                    title: document.title,
                    sigla: document.siglum,
                    cth: cth.clone(),
                    cth_num,
                    authorship: document.editor,
                    year: document.year,
                    lang: document.lang,
                    inv: document.inv,
                    corpus: document.corpus,
                });
            }
        }
        let corpus = CorpusPresentation::linked(&records, &placed, &self.source.label)
            .with_pdfs(&placed, &pdfs);
        if links.next().is_some() || corpus.groups.len() != group_count {
            return None;
        }
        Some(render_reader(&corpus, edition.as_ref(), directory_url))
    }
}

impl SavedDocument {
    /// Use the existing row's choice of XML or PDF. If its destination cannot
    /// be reproduced from the manifest, keep the original inventory instead.
    fn saved_link(&self, directory: &str, links: &[&str]) -> Option<PdfState> {
        let [link] = links else { return None };
        if self.file.parent()? != Path::new(directory) || self.file.extension()? != "xml" {
            return None;
        }
        let pdf = naming::pdf_path(&self.file);
        if *link == naming::href(&self.file) {
            Some(PdfState::Refused(String::new()))
        } else if *link == naming::href(&pdf) {
            Some(PdfState::Built(pdf))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PDF: &str = "./CTH%201/KBo%203.22.pdf";
    const XML: &str = "./CTH%202/544%252Ff.xml";
    const BASE: &str = "file:///Volumes/Library%20%26%20Notes/TLHdig_Beta_0.3/";

    fn legacy_inventory(dir: &Path, first_link: &str) -> PathBuf {
        let root = dir.join(super::super::LEGACY_PACKAGE);
        fs::create_dir(&root).unwrap();
        let name = crate::paths::LEGACY_INVENTORY;
        let manifest = json!({
            "package": super::super::LEGACY_PACKAGE,
            "inventory": name,
            "source": {
                "label": crate::SOURCE_LABEL,
                "archive_md5": crate::download::ZENODO_ZIP_MD5,
            },
            "groups": [
                {
                    "label": "CTH 1",
                    "documents": [{
                        "siglum": "KBo 3.22", "title": "KBo 3.22 · CTH 1",
                        "file": "CTH 1/KBo 3.22.xml", "lang": "Hit", "corpus": "HAnn",
                        "editor": "Lewis & Co.", "year": "2025", "inv": "—",
                    }],
                },
                {
                    "label": "CTH 2",
                    "documents": [{
                        "siglum": "544/f", "title": "544/f · CTH 2",
                        "file": "CTH 2/544%2Ff.xml", "lang": "Hit", "corpus": "TLH",
                        "editor": "—", "year": "2016", "inv": "—",
                    }],
                },
            ],
        });
        fs::write(root.join(MANIFEST), manifest.to_string()).unwrap();
        let path = root.join(name);
        fs::write(
            &path,
            format!(
                "<table id=\"inv\"><tr><td class=\"num\">1</td><td><a href=\"{first_link}\">KBo 3.22</a></td></tr>\
                 <tr><td class=\"num\">2</td><td><a href=\"{XML}\">544/f</a></td></tr></table>"
            ),
        )
        .unwrap();
        path
    }

    #[test]
    fn old_inventory_opens_with_the_current_layout_and_its_original_links() {
        let dir = tempfile::tempdir().unwrap();
        let inventory = legacy_inventory(dir.path(), PDF);
        let original = fs::read(&inventory).unwrap();
        let path = inventory.parent().unwrap().join(MANIFEST);
        let manifest = fs::read(&path).unwrap();

        let view = reader_inventory_html(&inventory, BASE).expect("reader view");
        assert!(has_current_inventory_layout(&view));
        assert!(view.contains("Beta Version 0.3 (2026-05-21)"));
        assert!(view.contains("Corpus creators: Gerfrid Müller"));
        assert!(view.contains("<span class=\"count\">Manuscripts: 2</span>"));
        assert!(view.contains(&format!("<base href=\"{BASE}\"/>")));
        assert_eq!(view.matches("<table aria-label=").count(), 2);
        assert_eq!(inventory::hrefs(&view), [BASE, PDF, XML]);
        assert!(view.contains("Lewis &amp; Co."));
        assert!(view.contains("year in the saved inventory"));
        assert_eq!(fs::read(&inventory).unwrap(), original);
        assert_eq!(fs::read(&path).unwrap(), manifest);

        // An export with the same styles and the previous label needs the
        // same reader treatment as an inventory with the old table layout.
        let previous = view
            .replace(&format!("<base href=\"{BASE}\"/>"), "")
            .replace("Manuscripts: 2", "TLHdig documents: 2");
        fs::write(&inventory, previous).unwrap();
        assert_eq!(
            reader_inventory_html(&inventory, BASE).as_deref(),
            Some(view.as_str())
        );
    }

    #[test]
    fn link_mismatches_leave_the_original_inventory_available() {
        let dir = tempfile::tempdir().unwrap();
        let inventory = legacy_inventory(dir.path(), XML);
        assert!(reader_inventory_html(&inventory, BASE).is_none());
    }

    #[test]
    fn the_current_inventory_and_a_standalone_file_need_no_reader_view() {
        let dir = tempfile::tempdir().unwrap();
        let html = crate::html::render_html(&[], "edition", "");
        assert!(has_current_inventory_layout(&html));
        assert!(!html.contains("<base "));
        let inventory = legacy_inventory(dir.path(), PDF);
        fs::write(&inventory, &html).unwrap();
        assert!(reader_inventory_html(&inventory, BASE).is_none());
        let standalone = dir.path().join(crate::paths::LEGACY_INVENTORY);
        fs::write(&standalone, "<html>saved separately</html>").unwrap();
        assert!(reader_inventory_html(&standalone, BASE).is_none());
    }
}
