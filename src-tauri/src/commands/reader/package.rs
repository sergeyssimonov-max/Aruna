use super::dto::{Cth, CthNode, FragmentMeta, FragmentRef};
use super::{NO_PDF, XML_ERROR};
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
    path::{Path, PathBuf},
    sync::OnceLock,
};

const BAD_PACKAGE: &str = "Не удалось прочитать каталог библиотеки.";
const NOT_FOUND: &str = "Рукопись не найдена в этом издании.";
const STALE_KEY: &str = "Библиотека изменилась. Откройте ее заново и выберите рукопись.";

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
    by_cth: HashMap<Cth, usize>,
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

// Имя для диалога и содержимое для записи относятся к одной версии файла.
pub(super) struct PdfSnapshot {
    pub name: String,
    pub bytes: Vec<u8>,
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
    fn read(root: &Path) -> Result<Self, String> {
        let json = read_manifest(root).ok_or(BAD_PACKAGE)?;
        let mut package: Self = serde_json::from_str(&json).map_err(|_| BAD_PACKAGE)?;
        if root.file_name().and_then(|n| n.to_str()) != Some(&package.package)
            || package.run.id.is_empty()
        {
            return Err(BAD_PACKAGE.into());
        }
        for (pos, group) in package.groups.iter_mut().enumerate() {
            // Номер CTH входит в ключ рукописи. Две группы с одним
            // номером дали бы одинаковые ключи разным строкам дерева.
            if package.by_cth.insert(group.key()?, pos).is_some() {
                return Err(BAD_PACKAGE.into());
            }
            group.prepare();
        }
        Ok(package)
    }

    // Порядок внутри группы определен манифестом. Одна сигла может встречаться
    // трижды даже в одном CTH. Номер записи имеет смысл только в своей сборке.
    pub fn tree(&self) -> Result<Vec<CthNode>, String> {
        let mut tree = Vec::with_capacity(self.groups.len());
        for group in &self.groups {
            let cth = group.key()?;
            let mut fragments = Vec::with_capacity(group.documents.len());
            for (i, doc) in group.documents.iter().enumerate() {
                let id = format!("{}:{cth}:{i}@{}", self.run.id, doc.identity()?);
                fragments.push(doc.tree_item(id));
            }
            tree.push(CthNode {
                name: title(&cth),
                cth,
                fragments,
            });
        }
        Ok(tree)
    }

    pub fn find(&self, cth: &Cth, id: &str) -> Result<&Entry, String> {
        let (index, identity) = id
            .strip_prefix(&format!("{}:{cth}:", self.run.id))
            .and_then(|s| s.split_once('@'))
            .ok_or(NOT_FOUND)?;
        let index = index.parse::<usize>().map_err(|_| NOT_FOUND)?;
        let group = &self.groups[*self.by_cth.get(cth).ok_or(NOT_FOUND)?];
        let dir = naming::dir_component(&group.label);
        let entry = group.documents.get(index).ok_or(NOT_FOUND)?;
        if entry.identity()? != identity {
            return Err(STALE_KEY.into());
        }
        if entry.file.parent() != Some(Path::new(&dir))
            || entry.file.extension().is_none_or(|ext| ext != "xml")
        {
            return Err(BAD_PACKAGE.into());
        }
        Ok(entry)
    }
}

impl Group {
    fn prepare(&mut self) {
        // Пустое поле корпуса и прочерк означают одно и то же.
        for doc in &mut self.documents {
            doc.normalize_metadata();
        }
        self.distinguish();
        // Исходные пути из ZIP нужны только для различения одинаковых сигл.
        for doc in &mut self.documents {
            doc.source_entry = None;
        }
    }

    // Различаем совпадения по корпусу, затем по имени исходного XML.
    // Порядковый номер нужен только в старом или неполном манифесте.
    fn distinguish(&mut self) {
        // Большинство сигл встречается один раз. Вектор нужен только
        // одноименным рукописям, в порядке исходного манифеста.
        let mut first = HashMap::with_capacity(self.documents.len());
        let mut duplicates = HashMap::new();
        for (index, doc) in self.documents.iter().enumerate() {
            let start = *first.entry(&doc.siglum).or_insert(index);
            if start != index {
                duplicates
                    .entry(start)
                    .or_insert_with(|| vec![start])
                    .push(index);
            }
        }
        for mut ids in duplicates.into_values() {
            // Сортируем только индексы для нумерации. Дерево сохраняет порядок
            // манифеста, а номер следует за содержимым даже при перестановке.
            ids.sort_unstable_by_key(|&i| {
                let doc = &self.documents[i];
                (&doc.sha256, &doc.source_entry, &doc.file)
            });
            self.assign_details(&ids);
        }
    }

    fn assign_details(&mut self, ids: &[usize]) {
        let mut corpus_counts = HashMap::new();
        for &i in ids {
            *corpus_counts.entry(&self.documents[i].corpus).or_insert(0) += 1;
        }
        let details: Vec<_> = ids
            .iter()
            .map(|&i| {
                let doc = &self.documents[i];
                doc.detail_for(corpus_counts[&doc.corpus] > 1)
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

    fn key(&self) -> Result<Cth, String> {
        if self.label == MISSING {
            return Ok(Cth::Code(MISSING.into()));
        }
        let code = self.label.strip_prefix("CTH ").ok_or(BAD_PACKAGE)?;
        if code.is_empty() || code.trim() != code || code.contains(char::is_control) {
            return Err(BAD_PACKAGE.into());
        }
        // parse_cth_num дает ключ сортировки, но потерял бы индекс группы.
        if code.bytes().all(|b| b.is_ascii_digit()) {
            return code
                .parse()
                .map(Cth::Number)
                .map_err(|_| BAD_PACKAGE.into());
        }
        Ok(Cth::Code(code.into()))
    }
}

impl Entry {
    // Между выдачей дерева и следующим запросом пакет могут заменить
    // с тем же run.id. Совпадения позиции или одного XML недостаточно:
    // разные записи могут содержать одинаковый текст и вести к разным PDF.
    fn identity(&self) -> Result<String, String> {
        let fields = serde_json::to_vec(&(&self.siglum, &self.file, &self.sha256))
            .map_err(|_| BAD_PACKAGE)?;
        Ok(aruna::sha256::sha256_hex(&fields))
    }

    fn normalize_metadata(&mut self) {
        for field in [
            &mut self.lang,
            &mut self.corpus,
            &mut self.editor,
            &mut self.year,
        ] {
            if field
                .as_deref()
                .is_some_and(|s| matches!(s.trim(), "" | MISSING))
            {
                *field = None;
            }
        }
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

    pub fn verified_xml(&self, root: &Path) -> Result<Vec<u8>, String> {
        let bytes = read_file(&root.join(&self.file)).ok_or(XML_ERROR)?;
        if aruna::sha256::sha256_hex(&bytes) != self.sha256 {
            return Err(XML_ERROR.into());
        }
        Ok(bytes)
    }

    fn detail_for(&self, same_corpus: bool) -> String {
        let corpus = self.corpus.as_deref();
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

    // Для кнопки достаточно проверить путь и размер. Сам PDF читаем при сохранении.
    pub fn has_pdf(&self, root: &Path) -> bool {
        self.pdf_path(root).is_some()
    }

    pub fn pdf_snapshot(&self, root: &Path) -> Result<PdfSnapshot, String> {
        let path = self.pdf_path(root).ok_or(NO_PDF)?;
        // После открытия листа XML мог измениться. Снова проверяем его
        // по той же записи манифеста, из которой взяли путь к PDF.
        self.verified_xml(root)?;
        let bytes = read_file(&path)
            .filter(|b| b.starts_with(b"%PDF-") && b.trim_ascii_end().ends_with(b"%%EOF"))
            .ok_or(NO_PDF)?;
        let name = path.file_name().and_then(|n| n.to_str()).ok_or(NO_PDF)?;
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
