use super::dto::{CthNode, FragmentMeta, FragmentRef};
use crate::read::{named_package, read_manifest};
use aruna::{
    cth_titles::{title_text, Catalog, Match},
    export::{naming, MAX_DOCUMENT},
    parse::MISSING,
    presentation::other_spellings,
};
use serde::Deserialize;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const BAD_PACKAGE: &str = "Не удалось прочитать каталог библиотеки.";
const NOT_FOUND: &str = "Рукопись не найдена в этом издании.";

#[derive(Deserialize)]
pub(super) struct Package {
    package: String,
    run: Run,
    groups: Vec<Group>,
}
#[derive(Deserialize)]
struct Run {
    id: String,
}
#[derive(Deserialize)]
struct Group {
    label: String,
    documents: Vec<Entry>,
}
#[derive(Deserialize)]
pub(super) struct Entry {
    pub siglum: String,
    pub file: PathBuf,
    pub sha256: String,
    pdf: Option<Pdf>,
    #[serde(flatten)]
    pub meta: FragmentMeta,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Pdf {
    Ready(PathBuf),
    Refused {
        #[serde(rename = "refused")]
        _reason: String,
    },
}

pub(super) fn title(cth: u32) -> String {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    match CATALOG
        .get_or_init(Catalog::compiled)
        .lookup(Some(&cth.to_string()))
    {
        Match::Exact(t) | Match::Parent { title: t, .. } => title_text(t),
        _ => String::new(),
    }
}

impl Package {
    pub fn read(root: &Path) -> Result<Self, String> {
        named_package(root).map_err(|_| BAD_PACKAGE)?;
        let json = read_manifest(root).ok_or(BAD_PACKAGE)?;
        let mut package: Self = serde_json::from_str(&json).map_err(|_| BAD_PACKAGE)?;
        if root.file_name().and_then(|n| n.to_str()) != Some(&package.package)
            || package.run.id.is_empty()
        {
            return Err(BAD_PACKAGE.into());
        }
        for group in &mut package.groups {
            for doc in &mut group.documents {
                let m = &mut doc.meta;
                for field in [&mut m.lang, &mut m.corpus, &mut m.editor, &mut m.year] {
                    if field
                        .as_deref()
                        .is_some_and(|s| matches!(s.trim(), "" | MISSING))
                    {
                        *field = None;
                    }
                }
            }
        }
        Ok(package)
    }

    // Порядок внутри группы определен манифестом. Одна сигла может встречаться
    // трижды даже в одном CTH. Номер записи имеет смысл только в своей сборке.
    pub fn tree(self) -> Result<Vec<CthNode>, String> {
        let mut tree = Vec::with_capacity(self.groups.len());
        for group in self.groups {
            let cth = group.number()?;
            let fragments = group
                .documents
                .into_iter()
                .enumerate()
                .map(|(i, doc)| {
                    let FragmentMeta {
                        lang,
                        corpus,
                        editor,
                        year,
                    } = doc.meta;
                    let editor_aliases = other_spellings(editor.as_deref().unwrap_or_default());
                    FragmentRef {
                        id: format!("{}:{cth}:{i}", self.run.id),
                        label: doc.siglum,
                        lang,
                        corpus,
                        editor,
                        year,
                        editor_aliases,
                    }
                })
                .collect();
            tree.push(CthNode {
                cth,
                name: title(cth),
                fragments,
            });
        }
        Ok(tree)
    }

    pub fn find(self, cth: u32, id: &str) -> Result<Entry, String> {
        let index = id
            .strip_prefix(&format!("{}:{cth}:", self.run.id))
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or(NOT_FOUND)?;
        let group = self
            .groups
            .into_iter()
            .find(|g| g.number() == Ok(cth))
            .ok_or(NOT_FOUND)?;
        let dir = naming::dir_component(&group.label);
        let entry = group.documents.into_iter().nth(index).ok_or(NOT_FOUND)?;
        if entry.file.parent() != Some(Path::new(&dir))
            || entry.file.extension().is_none_or(|ext| ext != "xml")
        {
            return Err(BAD_PACKAGE.into());
        }
        Ok(entry)
    }
}

impl Group {
    fn number(&self) -> Result<u32, String> {
        self.label
            .strip_prefix("CTH ")
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| BAD_PACKAGE.into())
    }
}

impl Entry {
    pub fn pdf_path(&self, root: &Path) -> Option<PathBuf> {
        let Pdf::Ready(path) = self.pdf.as_ref()? else {
            return None;
        };
        if *path != naming::pdf_path(&self.file) {
            return None;
        }
        let pdf = root.join(path);
        regular(&pdf).then_some(pdf)
    }
}

fn regular(file: &Path) -> bool {
    file.parent()
        .and_then(|dir| dir.symlink_metadata().ok())
        .is_some_and(|m| m.is_dir())
        && file
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_DOCUMENT)
}
pub(super) fn read_file(path: &Path) -> Option<Vec<u8>> {
    if !regular(path) {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_DOCUMENT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= MAX_DOCUMENT).then_some(bytes)
}
