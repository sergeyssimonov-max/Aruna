//! Снимок одного издания. Структуры манифеста существуют только при чтении,
//! дерево и открытие рукописей используют один и тот же индекс групп.
use super::dto::{Cth, CthNode, FragmentMeta, FragmentRef};
use super::{fragments::Fragments, ReaderError, ReaderResult};
use crate::read::read_manifest;
use aruna::{
    cth_titles::{title_text, Catalog, Match},
    export::naming,
    parse::MISSING,
    presentation::other_spellings,
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[cfg(unix)]
mod cache;
mod details;
mod files;

pub(super) fn with_package<T>(
    root: &Path,
    read: impl FnOnce(&Package) -> ReaderResult<T>,
) -> ReaderResult<T> {
    crate::read::named_package(root).map_err(|_| ReaderError::Package)?;
    #[cfg(unix)]
    {
        static CACHE: cache::Cache = cache::Cache::new();
        CACHE.with(root, read)
    }
    #[cfg(not(unix))]
    read(&Package::read(root)?)
}

#[derive(Deserialize)]
struct Manifest {
    package: String,
    run: Run,
    groups: Vec<ManifestGroup>,
}

#[derive(Deserialize)]
struct Run {
    id: String,
}

#[derive(Deserialize)]
struct ManifestGroup {
    label: String,
    documents: Vec<Entry>,
}

pub(super) struct Package {
    run_id: String,
    groups: Vec<Group>,
    by_cth: HashMap<Cth, usize>,
    pub fragments: Fragments,
}

struct Group {
    cth: Cth,
    directory: PathBuf,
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
    // Явные поля позволяют serde пропустить title, href и вложенные
    // проверки PDF без буферизации всех неизвестных полей для flatten.
    lang: Option<String>,
    corpus: Option<String>,
    editor: Option<String>,
    year: Option<String>,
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

pub(super) fn title(cth: &Cth) -> String {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    match CATALOG
        .get_or_init(Catalog::compiled)
        .lookup(Some(&format!("CTH {cth}")))
    {
        Match::Exact(t) => title_text(t),
        Match::Parent { parent, title } => format!("{} (title of {parent})", title_text(title)),
        _ => String::new(),
    }
}

impl Package {
    fn read(root: &Path) -> ReaderResult<Self> {
        let json = read_manifest(root).ok_or(ReaderError::Package)?;
        let manifest: Manifest = serde_json::from_str(&json).map_err(|_| ReaderError::Package)?;
        // Все строки манифеста уже принадлежат записям. Освобождаем исходный
        // JSON до выделения индекса и подписей одинаковых сигл.
        drop(json);
        if root.file_name().and_then(|n| n.to_str()) != Some(&manifest.package)
            || manifest.run.id.is_empty()
        {
            return Err(ReaderError::Package);
        }
        let mut groups = Vec::with_capacity(manifest.groups.len());
        let mut by_cth = HashMap::with_capacity(manifest.groups.len());
        for ManifestGroup {
            label,
            mut documents,
        } in manifest.groups
        {
            let cth = parse_cth(&label)?;
            // Два одинаковых CTH дали бы одинаковые ключи разным строкам дерева.
            if by_cth.insert(cth.clone(), groups.len()).is_some() {
                return Err(ReaderError::Package);
            }
            details::prepare(&mut documents);
            groups.push(Group {
                cth,
                directory: naming::dir_component(&label).into(),
                documents,
            });
        }
        Ok(Self {
            run_id: manifest.run.id,
            groups,
            by_cth,
            fragments: Fragments::default(),
        })
    }

    pub fn tree(&self) -> ReaderResult<Vec<CthNode>> {
        // Один рабочий буфер на построение дерева. Не хранится в снимке
        // и не разделяется между параллельными запросами окна.
        let mut fields = Vec::new();
        self.groups
            .iter()
            .map(|group| group.node(&self.run_id, &mut fields))
            .collect()
    }

    pub fn find(&self, cth: &Cth, id: &str) -> ReaderResult<&Entry> {
        let index = *self.by_cth.get(cth).ok_or(ReaderError::NotFound)?;
        self.groups[index].find(&self.run_id, id)
    }
}

impl Group {
    // Не разбираем run.id и CTH по разделителям: это значения из манифеста.
    fn key_prefix(&self, run_id: &str) -> String {
        format!("{run_id}:{}:", self.cth)
    }

    fn node(&self, run_id: &str, fields: &mut Vec<u8>) -> ReaderResult<CthNode> {
        let prefix = self.key_prefix(run_id);
        let mut fragments = Vec::with_capacity(self.documents.len());
        for (i, doc) in self.documents.iter().enumerate() {
            let id = format!("{prefix}{i}@{}", doc.identity(fields)?);
            fragments.push(doc.tree_item(id));
        }
        Ok(CthNode {
            name: title(&self.cth),
            cth: self.cth.clone(),
            fragments,
        })
    }

    fn find(&self, run_id: &str, id: &str) -> ReaderResult<&Entry> {
        let (index, identity) = id
            .strip_prefix(&self.key_prefix(run_id))
            .and_then(|s| s.split_once('@'))
            .ok_or(ReaderError::NotFound)?;
        let index = index.parse::<usize>().map_err(|_| ReaderError::NotFound)?;
        let entry = self.documents.get(index).ok_or(ReaderError::NotFound)?;
        if entry.identity(&mut Vec::new())? != identity {
            return Err(ReaderError::StaleKey);
        }
        if entry.file.parent() != Some(self.directory.as_path())
            || entry.file.extension().is_none_or(|ext| ext != "xml")
        {
            return Err(ReaderError::Package);
        }
        Ok(entry)
    }
}

fn parse_cth(label: &str) -> ReaderResult<Cth> {
    if label == MISSING {
        return Ok(Cth::Code(MISSING.into()));
    }
    let code = label.strip_prefix("CTH ").ok_or(ReaderError::Package)?;
    if code.is_empty() || code.trim() != code || code.contains(char::is_control) {
        return Err(ReaderError::Package);
    }
    // parse_cth_num дает ключ сортировки, но потерял бы индекс группы.
    if code.bytes().all(|b| b.is_ascii_digit()) {
        return code
            .parse()
            .map(Cth::Number)
            .map_err(|_| ReaderError::Package);
    }
    Ok(Cth::Code(code.into()))
}

impl Entry {
    // Между выдачей дерева и следующим запросом пакет могут заменить
    // с тем же run.id. Совпадения позиции или одного XML недостаточно:
    // разные записи могут содержать одинаковый текст и вести к разным PDF.
    fn identity(&self, fields: &mut Vec<u8>) -> ReaderResult<String> {
        fields.clear();
        serde_json::to_writer(&mut *fields, &(&self.siglum, &self.file, &self.sha256))
            .map_err(|_| ReaderError::Package)?;
        Ok(aruna::sha256::sha256_hex(fields))
    }

    fn tree_item(&self, id: String) -> FragmentRef {
        let meta = self.meta();
        FragmentRef {
            id,
            label: self.siglum.clone(),
            detail: self.detail.clone(),
            fingerprint: self.sha256.clone(),
            editor_aliases: other_spellings(meta.editor.as_deref().unwrap_or_default()),
            lang: meta.lang,
            corpus: meta.corpus,
            editor: meta.editor,
            year: meta.year,
        }
    }

    pub fn meta(&self) -> FragmentMeta {
        FragmentMeta {
            lang: self.lang.clone(),
            corpus: self.corpus.clone(),
            editor: self.editor.clone(),
            year: self.year.clone(),
        }
    }
}
