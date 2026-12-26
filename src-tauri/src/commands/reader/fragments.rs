//! Кеш принадлежит одному снимку манифеста. В нем только результат разбора
//! проверенных байтов. Путь, реквизиты и наличие PDF определяются при каждом запросе.
use super::{
    dto::{self, Page, Part},
    reading, Document, XML_ERROR,
};
use std::sync::{Arc, Mutex, OnceLock};

// Две панели и по два недавних перехода. Общий предел остался прежним.
const SLOTS: usize = 6;
const BUDGET: usize = 16 * 1024 * 1024;
const MAX_BYTES: usize = 4 * 1024 * 1024;

pub(super) struct Content {
    pub pages: Arc<Vec<Page>>,
    pub notes: Arc<Vec<Part>>,
}

impl Content {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let doc = Document::read(bytes).map_err(|_| XML_ERROR)?;
        let manuscript = reading::manuscript(&doc);
        let pages = dto::pages(manuscript.lines);
        if pages.is_empty() {
            return Err(XML_ERROR.into());
        }
        Ok(Self {
            pages: Arc::new(pages),
            notes: Arc::new(dto::parts(manuscript.notes)),
        })
    }

    // Учитываем емкость вложенных векторов, включая сноски, а не размер XML.
    fn heap_bytes(&self) -> usize {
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
    // Возвращаем запас только у кандидатов, которые иначе не попадут в кеш.
    fn cache_bytes(&mut self) -> usize {
        let size = self.heap_bytes();
        if size <= MAX_BYTES {
            return size;
        }
        // Если даже сами строки и слова превышают лимит, перераспределять
        // их буферы ради кеша бессмысленно.
        let minimum = self
            .pages
            .iter()
            .flat_map(|p| &p.lines)
            .map(|line| {
                std::mem::size_of_val(line)
                    + std::mem::size_of_val(line.words.as_slice())
                    + line
                        .words
                        .iter()
                        .map(|w| std::mem::size_of_val(w.as_slice()))
                        .sum::<usize>()
            })
            .sum::<usize>();
        if minimum > MAX_BYTES {
            return size;
        }
        fn compact(parts: &mut Vec<Part>) {
            parts.shrink_to_fit();
            for part in parts {
                part.t.shrink_to_fit();
                if let Some(note) = &mut part.note {
                    note.shrink_to_fit();
                    note.iter_mut().for_each(compact);
                }
            }
        }
        if let Some(pages) = Arc::get_mut(&mut self.pages) {
            pages.shrink_to_fit();
            for page in pages {
                page.lines.shrink_to_fit();
                for line in &mut page.lines {
                    line.words.shrink_to_fit();
                    line.words.iter_mut().for_each(compact);
                    if let Some(parts) = &mut line.cu_parts {
                        compact(parts);
                    }
                }
            }
        }
        if let Some(notes) = Arc::get_mut(&mut self.notes) {
            compact(notes);
        }
        self.heap_bytes()
    }
}

type Shared = Arc<OnceLock<Result<Arc<Content>, String>>>;

struct Slot {
    digest: String,
    value: Shared,
    bytes: Option<usize>,
}

#[derive(Default)]
pub(super) struct Fragments(Mutex<Vec<Slot>>);

impl Fragments {
    pub fn read(&self, digest: &str, bytes: &[u8]) -> Result<Arc<Content>, String> {
        let value = {
            let mut slots = self.0.lock().map_err(|_| XML_ERROR)?;
            let slot = if let Some(i) = slots.iter().position(|s| s.digest == digest) {
                slots.remove(i)
            } else {
                // Незавершенные запросы ограничиваем отдельно от готовых документов.
                if slots.iter().filter(|s| s.bytes.is_none()).count() >= SLOTS {
                    if let Some(i) = slots.iter().position(|s| s.bytes.is_none()) {
                        slots.remove(i);
                    }
                }
                Slot {
                    digest: digest.into(),
                    value: Shared::default(),
                    bytes: None,
                }
            };
            let value = Arc::clone(&slot.value);
            slots.push(slot);
            value
        };
        value
            .get_or_init(|| {
                let mut result = Content::parse(bytes);
                let size = result.as_mut().ok().map(Content::cache_bytes);
                self.finish(&value, size)?;
                result.map(Arc::new)
            })
            .clone()
    }

    fn finish(&self, value: &Shared, size: Option<usize>) -> Result<(), String> {
        // Освобождаем вытесненные документы после снятия блокировки.
        let mut retired = Vec::new();
        let mut slots = self.0.lock().map_err(|_| XML_ERROR)?;
        let Some(i) = slots.iter().position(|s| Arc::ptr_eq(&s.value, value)) else {
            return Ok(());
        };
        let Some(bytes) = size.filter(|&n| n <= MAX_BYTES) else {
            slots.remove(i);
            return Ok(());
        };
        slots[i].bytes = Some(bytes);
        let mut total: usize = slots.iter().filter_map(|s| s.bytes).sum();
        let mut count = slots.iter().filter(|s| s.bytes.is_some()).count();
        while count > SLOTS || total > BUDGET {
            let Some((i, n)) = slots
                .iter()
                .enumerate()
                .find_map(|(i, s)| s.bytes.map(|n| (i, n)))
            else {
                break;
            };
            retired.push(slots.remove(i));
            count -= 1;
            total -= n;
        }
        drop(slots);
        drop(retired);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const XML: &[u8] = include_bytes!("../../../../cli/fixtures/xml/valid/typical.xml");

    #[test]
    fn oversized_manuscript_opens_but_is_not_cached() {
        // Короткие строки занимают в разобранном виде больше места, чем в XML.
        let lines = r#"<lb lnr="1"/>a b "#.repeat(32_768);
        let xml = format!("<AOxml><text>{lines}</text></AOxml>");
        assert!(xml.len() < MAX_BYTES);
        let cache = Fragments::default();
        let first = cache.read("large", xml.as_bytes()).unwrap();
        assert!(first.heap_bytes() > MAX_BYTES);
        let second = cache.read("large", xml.as_bytes()).unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn concurrent_reads_share_one_result() {
        let cache = Fragments::default();
        std::thread::scope(|scope| {
            let other = scope.spawn(|| cache.read("a", XML).unwrap());
            let first = cache.read("a", XML).unwrap();
            assert!(Arc::ptr_eq(&first, &other.join().unwrap()));
        });
    }

    #[test]
    fn failed_reads_are_retried_and_least_recent_entry_expires() {
        let cache = Fragments::default();
        assert!(cache.read("a", b"").is_err());
        let a = cache.read("a", XML).unwrap();
        let b = cache.read("b", XML).unwrap();
        for key in ["c", "d", "e", "f", "a", "g"] {
            cache.read(key, XML).unwrap();
        }
        assert!(Arc::ptr_eq(&a, &cache.read("a", XML).unwrap()));
        assert!(!Arc::ptr_eq(&b, &cache.read("b", XML).unwrap()));
    }

    #[test]
    fn two_panels_reuse_three_positions_each() {
        let cache = Fragments::default();
        let keys = ["a", "b", "c", "d", "e", "f"];
        let initial = keys.map(|key| cache.read(key, XML).unwrap());
        assert!(cache.read("bad", b"").is_err());
        for i in [3, 2, 1, 0, 2, 3, 4, 5] {
            assert!(Arc::ptr_eq(&initial[i], &cache.read(keys[i], XML).unwrap()));
        }
    }

    #[test]
    fn spare_capacity_is_released_before_admission() {
        let mut content = Content::parse(XML).unwrap();
        let pages = Arc::get_mut(&mut content.pages).unwrap();
        pages.reserve(MAX_BYTES / std::mem::size_of::<Page>() + 1);
        assert!(content.heap_bytes() > MAX_BYTES);
        let retained = content.cache_bytes();
        assert!(retained <= MAX_BYTES);
        assert_eq!(content.heap_bytes(), retained);
    }

    #[test]
    fn budget_expires_oldest_ready_entry_only_when_exceeded() {
        let cache = Fragments::default();
        for key in ["a", "b", "c", "d", "e"] {
            let value = Shared::default();
            cache.0.lock().unwrap().push(Slot {
                digest: key.into(),
                value: value.clone(),
                bytes: None,
            });
            cache
                .finish(&value, Some(if key == "e" { 1 } else { MAX_BYTES }))
                .unwrap();
            if key == "d" {
                assert_eq!(cache.0.lock().unwrap().len(), 4);
            }
        }
        let slots = cache.0.lock().unwrap();
        assert_eq!(
            slots.iter().map(|s| s.digest.as_str()).collect::<Vec<_>>(),
            ["b", "c", "d", "e"]
        );
    }
}
