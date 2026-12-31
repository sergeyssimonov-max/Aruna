//! Кеш принадлежит одному снимку манифеста. В нем только результат разбора
//! проверенных байтов. Путь, реквизиты и наличие PDF определяются при каждом запросе.
mod memory;

use super::{
    dto::{self, Page, Part},
    reading, Document, ReaderError, ReaderResult,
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
    fn parse(bytes: Vec<u8>) -> ReaderResult<Self> {
        let doc = Document::read(&bytes).map_err(|_| ReaderError::Xml)?;
        let manuscript = reading::manuscript(&doc);
        // Модель уже владеет текстом. Освобождаем разбор и исходный XML
        // до построения страниц и учета их размера в кеше.
        drop(doc);
        drop(bytes);
        let pages = dto::pages(manuscript.lines);
        if pages.is_empty() {
            return Err(ReaderError::Xml);
        }
        Ok(Self {
            pages: Arc::new(pages),
            notes: Arc::new(dto::parts(manuscript.notes)),
        })
    }
}

type Shared = Arc<OnceLock<ReaderResult<Arc<Content>>>>;

struct Slot {
    digest: String,
    value: Shared,
    // До завершения разбора место учитывается только в лимите активных запросов.
    bytes: Option<usize>,
}

#[derive(Default)]
pub(super) struct Fragments {
    slots: Mutex<Slots>,
}

impl Fragments {
    pub fn read(&self, digest: &str, bytes: Vec<u8>) -> ReaderResult<Arc<Content>> {
        let value = self
            .slots
            .lock()
            .map_err(|_| ReaderError::Xml)?
            .acquire(digest);
        // Ждем чужой результат или разбираем XML сами, не удерживая блокировку.
        value
            .get_or_init(|| {
                let mut result = Content::parse(bytes);
                let size = result.as_mut().ok().map(Content::cache_bytes);
                let retired = self
                    .slots
                    .lock()
                    .map_err(|_| ReaderError::Xml)?
                    .finish(&value, size);
                // Последняя ссылка на большой документ может исчезнуть здесь,
                // когда остальные запросы уже могут обращаться к кешу.
                drop(retired);
                result.map(Arc::new)
            })
            .clone()
    }
}

// Порядок от самого давнего обращения к последнему. Разбор может
// завершиться в другом порядке, поэтому finish не переставляет записи.
#[derive(Default)]
struct Slots {
    entries: Vec<Slot>,
}

impl Slots {
    fn acquire(&mut self, digest: &str) -> Shared {
        let slot = match self.entries.iter().position(|s| s.digest == digest) {
            Some(i) => self.entries.remove(i),
            None => {
                self.make_room_for_pending();
                Slot {
                    digest: digest.into(),
                    value: Shared::default(),
                    bytes: None,
                }
            }
        };
        let value = Arc::clone(&slot.value);
        self.entries.push(slot);
        value
    }

    // Всплеск запросов не должен вытеснять уже открытые рукописи.
    fn make_room_for_pending(&mut self) {
        let pending = self.entries.iter().filter(|s| s.bytes.is_none()).count();
        if pending >= SLOTS {
            if let Some(i) = self.entries.iter().position(|s| s.bytes.is_none()) {
                self.entries.remove(i);
            }
        }
    }

    fn finish(&mut self, value: &Shared, size: Option<usize>) -> Vec<Slot> {
        // По тому же хешу уже мог начаться новый разбор. Запоздалый
        // результат возвращается вызвавшему коду, но не попадает в кеш.
        let Some(i) = self
            .entries
            .iter()
            .position(|s| Arc::ptr_eq(&s.value, value))
        else {
            return Vec::new();
        };
        let Some(bytes) = size.filter(|&n| n <= MAX_BYTES) else {
            self.entries.remove(i);
            return Vec::new();
        };
        self.entries[i].bytes = Some(bytes);
        self.evict_excess()
    }

    fn evict_excess(&mut self) -> Vec<Slot> {
        let mut retired = Vec::new();
        let ready = self.entries.iter().filter_map(|s| s.bytes);
        let mut count = ready.clone().count();
        let mut total: usize = ready.sum();
        while count > SLOTS || total > BUDGET {
            let Some((i, bytes)) = self
                .entries
                .iter()
                .enumerate()
                .find_map(|(i, s)| s.bytes.map(|bytes| (i, bytes)))
            else {
                break;
            };
            retired.push(self.entries.remove(i));
            count -= 1;
            total -= bytes;
        }
        retired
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
        let first = cache.read("large", xml.as_bytes().to_vec()).unwrap();
        assert!(first.heap_bytes() > MAX_BYTES);
        let second = cache.read("large", xml.as_bytes().to_vec()).unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn concurrent_reads_share_one_result() {
        let cache = Fragments::default();
        std::thread::scope(|scope| {
            let other = scope.spawn(|| cache.read("a", XML.to_vec()).unwrap());
            let first = cache.read("a", XML.to_vec()).unwrap();
            assert!(Arc::ptr_eq(&first, &other.join().unwrap()));
        });
    }

    #[test]
    fn failed_reads_are_retried_and_least_recent_entry_expires() {
        let cache = Fragments::default();
        assert!(cache.read("a", Vec::new()).is_err());
        let a = cache.read("a", XML.to_vec()).unwrap();
        let b = cache.read("b", XML.to_vec()).unwrap();
        for key in ["c", "d", "e", "f", "a", "g"] {
            cache.read(key, XML.to_vec()).unwrap();
        }
        assert!(Arc::ptr_eq(&a, &cache.read("a", XML.to_vec()).unwrap()));
        assert!(!Arc::ptr_eq(&b, &cache.read("b", XML.to_vec()).unwrap()));
    }

    #[test]
    fn two_panels_reuse_three_positions_each() {
        let cache = Fragments::default();
        let keys = ["a", "b", "c", "d", "e", "f"];
        let initial = keys.map(|key| cache.read(key, XML.to_vec()).unwrap());
        assert!(cache.read("bad", Vec::new()).is_err());
        for i in [3, 2, 1, 0, 2, 3, 4, 5] {
            assert!(Arc::ptr_eq(
                &initial[i],
                &cache.read(keys[i], XML.to_vec()).unwrap()
            ));
        }
    }

    #[test]
    fn spare_capacity_is_released_before_admission() {
        let mut content = Content::parse(XML.to_vec()).unwrap();
        let pages = Arc::get_mut(&mut content.pages).unwrap();
        pages.reserve(MAX_BYTES / std::mem::size_of::<Page>() + 1);
        assert!(content.heap_bytes() > MAX_BYTES);
        let retained = content.cache_bytes();
        assert!(retained <= MAX_BYTES);
        assert_eq!(content.heap_bytes(), retained);
    }

    #[test]
    fn budget_expires_oldest_ready_entry_only_when_exceeded() {
        let mut slots = Slots::default();
        for key in ["a", "b", "c", "d"] {
            let value = slots.acquire(key);
            assert!(slots.finish(&value, Some(MAX_BYTES)).is_empty());
        }
        let extra = slots.acquire("e");
        let retired = slots.finish(&extra, Some(1));
        assert_eq!(retired.len(), 1);
        assert_eq!(retired[0].digest, "a");
        assert_eq!(
            slots
                .entries
                .iter()
                .map(|s| s.digest.as_str())
                .collect::<Vec<_>>(),
            ["b", "c", "d", "e"]
        );
    }

    #[test]
    fn late_completion_cannot_replace_a_new_request_for_the_same_digest() {
        let mut slots = Slots::default();
        let ready = slots.acquire("ready");
        slots.finish(&ready, Some(1));
        let old = slots.acquire("slow");
        for i in 0..SLOTS {
            slots.acquire(&i.to_string());
        }
        let new = slots.acquire("slow");
        assert!(!Arc::ptr_eq(&old, &new));
        slots.finish(&old, None);
        assert!(Arc::ptr_eq(&new, &slots.acquire("slow")));
        assert!(Arc::ptr_eq(&ready, &slots.acquire("ready")));
        assert_eq!(slots.entries.len(), SLOTS + 1);
    }

    #[test]
    fn compaction_preserves_nested_note_text() {
        let mut content = Content::parse(XML.to_vec()).unwrap();
        let mut text = String::with_capacity(MAX_BYTES + 1);
        text.push_str("Ḫattuša");
        let note = Part {
            k: dto::PartKind::Note,
            t: "1".into(),
            note: Some(vec![vec![Part {
                k: dto::PartKind::Syl,
                t: text,
                note: None,
            }]]),
        };
        content.notes = Arc::new(vec![note]);
        assert!(content.heap_bytes() > MAX_BYTES);
        assert!(content.cache_bytes() <= MAX_BYTES);
        assert_eq!(content.notes[0].note.as_ref().unwrap()[0][0].t, "Ḫattuša");
    }
}
