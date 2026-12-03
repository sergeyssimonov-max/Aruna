//! Формы содержимого читалки на границе Specta.
use aruna::pdf::layout::reading::{ReadingLine, Style};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Serialize, Type)]
pub(crate) struct CthNode {
    pub cth: u32,
    pub name: String,
    pub fragments: Vec<FragmentRef>,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FragmentRef {
    pub id: String,
    pub label: String,
    pub lang: Option<String>,
    pub corpus: Option<String>,
    pub editor: Option<String>,
    pub year: Option<String>,
    pub editor_aliases: Vec<&'static str>,
}

#[derive(Deserialize, Serialize, Type)]
pub(crate) struct FragmentMeta {
    pub lang: Option<String>,
    pub corpus: Option<String>,
    pub editor: Option<String>,
    pub year: Option<String>,
}

#[derive(Serialize, Type)]
pub(crate) struct FragmentKey {
    pub cth: u32,
    pub id: String,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FragmentDoc {
    pub key: FragmentKey,
    pub label: String,
    pub cth: u32,
    pub cth_name: String,
    pub pages: Vec<Page>,
    pub meta: FragmentMeta,
    pub pdf: bool,
}

#[derive(Serialize, Type)]
pub(crate) struct Page {
    pub side: Option<String>,
    pub lines: Vec<Line>,
}

#[derive(Serialize, Type)]
pub(crate) struct Line {
    pub n: Option<u32>,
    pub cuneiform: Option<String>,
    pub words: Vec<Vec<Part>>,
}

#[derive(Serialize, Type)]
pub(crate) struct Part {
    pub t: String,
    pub k: PartKind,
}

#[derive(Serialize, Type, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PartKind {
    Syl,
    Sum,
    Det,
    Lac,
}

impl From<Style> for PartKind {
    fn from(style: Style) -> Self {
        match style {
            Style::Syllable => Self::Syl,
            Style::Logogram => Self::Sum,
            Style::Determinative => Self::Det,
            Style::Damage => Self::Lac,
        }
    }
}

// Пробел в тексте разделяет слова, граница XML-элемента только меняет стиль.
fn words(runs: Vec<(Style, String)>) -> Vec<Vec<Part>> {
    let mut words = Vec::new();
    let mut word = Vec::new();
    for (kind, text) in runs {
        for (i, part) in text.split(char::is_whitespace).enumerate() {
            if i > 0 && !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            if !part.is_empty() {
                word.push(Part {
                    t: part.into(),
                    k: kind.into(),
                });
            }
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

pub(super) fn pages(lines: Vec<ReadingLine>) -> Vec<Page> {
    let mut pages: Vec<Page> = Vec::new();
    for mut line in lines {
        let mut n = None;
        let mut side = None;
        if let Some(label) = line.label {
            let (prefix, number) = label
                .rsplit_once(char::is_whitespace)
                .unwrap_or(("", &label));
            if number.starts_with(|c: char| c.is_ascii_digit()) {
                if !prefix.is_empty() {
                    side = Some(prefix.trim().to_owned());
                }
                n = number
                    .parse::<u32>()
                    .ok()
                    .filter(|v| v.to_string() == number);
            }
            // Не превращаем 1′ в 1 и не теряем нестандартную подпись.
            if n.is_none() {
                let exact = if side.is_some() { number } else { &label };
                line.runs.insert(0, (Style::Syllable, format!("{exact} ")));
            }
        }
        if pages
            .last()
            .is_none_or(|p| side.is_some() && side != p.side)
        {
            pages.push(Page {
                side,
                lines: Vec::new(),
            });
        }
        if let Some(page) = pages.last_mut() {
            page.lines.push(Line {
                n,
                cuneiform: line.cuneiform,
                words: words(line.runs),
            });
        }
    }
    pages
}
