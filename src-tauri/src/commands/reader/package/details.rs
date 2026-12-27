//! Подписи одноименных рукописей внутри одной группы. Порядок в дереве
//! задает манифест, порядок нумерации совпадений – сами записи.
use super::Entry;
use aruna::parse::MISSING;
use std::{collections::HashMap, path::Path};

pub(super) fn prepare(documents: &mut [Entry]) {
    // Пустое поле корпуса и прочерк означают одно и то же.
    for doc in documents.iter_mut() {
        doc.normalize_metadata();
    }
    for mut ids in homonyms(documents).into_values() {
        ids.sort_unstable_by_key(|&i| {
            let doc = &documents[i];
            (&doc.sha256, &doc.source_entry, &doc.file)
        });
        assign_details(documents, &ids);
    }
    // Исходные пути из ZIP нужны только для различения одинаковых сигл.
    for doc in documents {
        doc.source_entry = None;
    }
}

// Большинство сигл встречается один раз. Вектор нужен только для совпадений.
fn homonyms(documents: &[Entry]) -> HashMap<usize, Vec<usize>> {
    let mut first = HashMap::with_capacity(documents.len());
    let mut duplicates = HashMap::new();
    for (index, doc) in documents.iter().enumerate() {
        let start = *first.entry(&doc.siglum).or_insert(index);
        if start != index {
            duplicates
                .entry(start)
                .or_insert_with(|| vec![start])
                .push(index);
        }
    }
    duplicates
}

// Сначала различаем по корпусу, затем по имени исходного XML.
// Порядковый номер нужен только при совпадении или отсутствии обеих подписей.
fn assign_details(documents: &mut [Entry], ids: &[usize]) {
    let mut corpus_counts = HashMap::new();
    for &i in ids {
        *corpus_counts.entry(&documents[i].corpus).or_insert(0) += 1;
    }
    let details: Vec<_> = ids
        .iter()
        .map(|&i| {
            let doc = &documents[i];
            doc.detail_for(corpus_counts[&doc.corpus] > 1)
        })
        .collect();
    let mut repeats = HashMap::new();
    for detail in &details {
        *repeats.entry(detail).or_insert(0) += 1;
    }
    for (pos, (&i, detail)) in ids.iter().zip(&details).enumerate() {
        documents[i].detail = Some(if detail.is_empty() {
            format!("№ {}", pos + 1)
        } else if repeats[detail] > 1 {
            format!("{detail} · № {}", pos + 1)
        } else {
            detail.clone()
        });
    }
}

impl Entry {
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
}
