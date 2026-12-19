//! Кеш принадлежит одному снимку манифеста. В нем только результат разбора
//! проверенных байтов. Путь, реквизиты и наличие PDF определяются при каждом запросе.
use super::{
    dto::{self, Page, Part},
    reading, Document, XML_ERROR,
};
use std::sync::{Arc, Mutex, OnceLock};

const SLOTS: usize = 4;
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
}

struct Slot {
    digest: String,
    value: OnceLock<Result<Arc<Content>, String>>,
}
#[derive(Default)]
pub(super) struct Fragments(Mutex<Vec<Arc<Slot>>>);

impl Fragments {
    pub fn read(&self, digest: &str, bytes: &[u8]) -> Result<Arc<Content>, String> {
        let (slot, retired) = {
            let mut slots = self.0.lock().map_err(|_| XML_ERROR)?;
            let slot = if let Some(i) = slots.iter().position(|s| s.digest == digest) {
                slots.remove(i)
            } else {
                Arc::new(Slot {
                    digest: digest.into(),
                    value: OnceLock::new(),
                })
            };
            slots.push(Arc::clone(&slot));
            let retired = (slots.len() > SLOTS).then(|| slots.remove(0));
            (slot, retired)
        };
        drop(retired);
        slot.value
            .get_or_init(|| {
                let result = Content::parse(bytes).map(Arc::new);
                if !matches!(&result, Ok(c) if c.heap_bytes() <= MAX_BYTES) {
                    self.0
                        .lock()
                        .map_err(|_| XML_ERROR)?
                        .retain(|s| !Arc::ptr_eq(s, &slot));
                }
                result
            })
            .clone()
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
        for key in ["c", "d", "a", "e"] {
            cache.read(key, XML).unwrap();
        }
        assert!(Arc::ptr_eq(&a, &cache.read("a", XML).unwrap()));
        assert!(!Arc::ptr_eq(&b, &cache.read("b", XML).unwrap()));
    }
}
