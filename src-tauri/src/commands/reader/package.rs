use super::dto::{CthNode, FragmentMeta, FragmentRef};
use crate::read::read_manifest;
use aruna::{
    cth_titles::{title_text, Catalog, Match},
    export::{naming, MAX_DOCUMENT},
    parse::MISSING,
    presentation::other_spellings,
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const BAD_PACKAGE: &str = "Не удалось прочитать каталог библиотеки.";
const NOT_FOUND: &str = "Рукопись не найдена в этом издании.";

#[cfg(unix)]
mod cache;

pub(super) fn with_package<T>(
    root: &Path,
    read: impl FnOnce(&Package) -> Result<T, String>,
) -> Result<T, String> {
    crate::read::named_package(root).map_err(|_| BAD_PACKAGE)?;
    #[cfg(unix)]
    {
        static CACHE: cache::Cache = cache::Cache::new();
        CACHE.with(root, read)
    }
    #[cfg(not(unix))]
    read(&Package::read(root)?)
}

#[derive(Deserialize)]
pub(super) struct Package {
    package: String,
    run: Run,
    groups: Vec<Group>,
    #[serde(skip)]
    by_cth: HashMap<u32, usize>,
    #[serde(skip)]
    pub fragments: super::fragments::Fragments,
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
    source_entry: Option<PathBuf>,
    #[serde(skip)]
    pub detail: Option<String>,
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
    fn read(root: &Path) -> Result<Self, String> {
        let json = read_manifest(root).ok_or(BAD_PACKAGE)?;
        let mut package: Self = serde_json::from_str(&json).map_err(|_| BAD_PACKAGE)?;
        if root.file_name().and_then(|n| n.to_str()) != Some(&package.package)
            || package.run.id.is_empty()
        {
            return Err(BAD_PACKAGE.into());
        }
        for (pos, group) in package.groups.iter_mut().enumerate() {
            // Для прямого запроса, как и раньше, выбираем первую подходящую группу.
            if let Ok(cth) = group.number() {
                package.by_cth.entry(cth).or_insert(pos);
            }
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
            group.distinguish();
            for doc in &mut group.documents {
                doc.source_entry = None;
            }
        }
        Ok(package)
    }

    // Порядок внутри группы определен манифестом. Одна сигла может встречаться
    // трижды даже в одном CTH. Номер записи имеет смысл только в своей сборке.
    pub fn tree(&self) -> Result<Vec<CthNode>, String> {
        let mut tree = Vec::with_capacity(self.groups.len());
        for group in &self.groups {
            let cth = group.number()?;
            let fragments = group
                .documents
                .iter()
                .enumerate()
                .map(|(i, doc)| {
                    let FragmentMeta {
                        lang,
                        corpus,
                        editor,
                        year,
                    } = doc.meta.clone();
                    let editor_aliases = other_spellings(editor.as_deref().unwrap_or_default());
                    FragmentRef {
                        id: format!("{}:{cth}:{i}", self.run.id),
                        label: doc.siglum.clone(),
                        detail: doc.detail.clone(),
                        fingerprint: doc.sha256.clone(),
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

    pub fn find(&self, cth: u32, id: &str) -> Result<&Entry, String> {
        let index = id
            .strip_prefix(&format!("{}:{cth}:", self.run.id))
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or(NOT_FOUND)?;
        let group = &self.groups[*self.by_cth.get(&cth).ok_or(NOT_FOUND)?];
        let dir = naming::dir_component(&group.label);
        let entry = group.documents.get(index).ok_or(NOT_FOUND)?;
        if entry.file.parent() != Some(Path::new(&dir))
            || entry.file.extension().is_none_or(|ext| ext != "xml")
        {
            return Err(BAD_PACKAGE.into());
        }
        Ok(entry)
    }
}

impl Group {
    // Различаем совпадения по корпусу, затем по имени исходного XML.
    // Порядковый номер нужен только в старом или неполном манифесте.
    fn distinguish(&mut self) {
        let mut by_label = HashMap::<&str, Vec<usize>>::new();
        for (index, doc) in self.documents.iter().enumerate() {
            by_label.entry(&doc.siglum).or_default().push(index);
        }
        let duplicates: Vec<_> = by_label.into_values().filter(|ids| ids.len() > 1).collect();
        for ids in duplicates {
            let mut counts = HashMap::new();
            for &i in &ids {
                *counts.entry(&self.documents[i].meta.corpus).or_insert(0) += 1;
            }
            let details: Vec<_> = ids
                .iter()
                .map(|&i| {
                    let doc = &self.documents[i];
                    doc.detail_for(counts[&doc.meta.corpus] > 1)
                })
                .collect();
            let mut repeats = HashMap::new();
            for detail in &details {
                *repeats.entry(detail).or_insert(0) += 1;
            }
            for (pos, (&i, detail)) in ids.iter().zip(&details).enumerate() {
                self.documents[i].detail = Some(if detail.is_empty() {
                    format!("№ {}", pos + 1)
                } else if repeats[detail] > 1 {
                    format!("{detail} · № {}", pos + 1)
                } else {
                    detail.clone()
                });
            }
        }
    }

    fn number(&self) -> Result<u32, String> {
        self.label
            .strip_prefix("CTH ")
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| BAD_PACKAGE.into())
    }
}

impl Entry {
    fn detail_for(&self, same_corpus: bool) -> String {
        let corpus = self.meta.corpus.as_deref();
        let source = self
            .source_entry
            .as_deref()
            .and_then(Path::file_stem)
            .and_then(|s| s.to_str())
            .filter(|s| *s != self.siglum && (same_corpus || corpus.is_none()));
        [corpus, source]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }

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
