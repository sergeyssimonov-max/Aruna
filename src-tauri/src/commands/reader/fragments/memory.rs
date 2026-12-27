//! Оценка буферов одного документа. Учет и уплотнение выполняются
//! до публикации результата, без блокировки кеша.
use super::{Content, Part, MAX_BYTES};
use std::mem::size_of_val;
use std::sync::Arc;

impl Content {
    // Учитываем емкость вложенных векторов, включая сноски, а не размер XML.
    pub(super) fn heap_bytes(&self) -> usize {
        fn storage<T>(v: &Vec<T>) -> usize {
            v.capacity() * std::mem::size_of::<T>()
        }
        fn parts(v: &Vec<Part>) -> usize {
            storage(v)
                + v.iter()
                    .map(|p| p.t.capacity() + p.note.as_ref().map_or(0, words))
                    .sum::<usize>()
        }
        fn words(v: &Vec<Vec<Part>>) -> usize {
            storage(v) + v.iter().map(parts).sum::<usize>()
        }
        let mut size = storage(&self.pages) + parts(&self.notes);
        for page in self.pages.iter() {
            size += page.side.as_ref().map_or(0, String::capacity) + storage(&page.lines);
            for line in &page.lines {
                size += line.label.as_ref().map_or(0, String::capacity)
                    + line.cuneiform.as_ref().map_or(0, String::capacity)
                    + line.cu_parts.as_ref().map_or(0, parts)
                    + words(&line.words);
            }
        }
        size
    }

    // В коротком слове часто занят один элемент из четырех выделенных.
    // Возвращаем запас только если это может помочь попасть в кеш.
    pub(super) fn cache_bytes(&mut self) -> usize {
        let size = self.heap_bytes();
        if size <= MAX_BYTES || self.minimum_line_bytes() > MAX_BYTES {
            return size;
        }
        self.compact();
        // shrink_to_fit не гарантирует, что емкость сравняется с длиной.
        self.heap_bytes()
    }

    // Нижняя граница без строковых буферов и сносок. Если даже сами
    // структуры не помещаются, уплотнять тысячи слов бессмысленно.
    fn minimum_line_bytes(&self) -> usize {
        self.pages
            .iter()
            .flat_map(|page| &page.lines)
            .map(|line| {
                size_of_val(line)
                    + size_of_val(line.words.as_slice())
                    + line
                        .words
                        .iter()
                        .map(|word| size_of_val(word.as_slice()))
                        .sum::<usize>()
            })
            .sum()
    }

    fn compact(&mut self) {
        if let Some(pages) = Arc::get_mut(&mut self.pages) {
            pages.shrink_to_fit();
            for page in pages {
                page.lines.shrink_to_fit();
                for line in &mut page.lines {
                    compact_words(&mut line.words);
                    if let Some(parts) = &mut line.cu_parts {
                        compact_parts(parts);
                    }
                }
            }
        }
        if let Some(notes) = Arc::get_mut(&mut self.notes) {
            compact_parts(notes);
        }
    }
}

fn compact_words(words: &mut Vec<Vec<Part>>) {
    words.shrink_to_fit();
    words.iter_mut().for_each(compact_parts);
}

fn compact_parts(parts: &mut Vec<Part>) {
    parts.shrink_to_fit();
    for part in parts {
        part.t.shrink_to_fit();
        if let Some(note) = &mut part.note {
            compact_words(note);
        }
    }
}
