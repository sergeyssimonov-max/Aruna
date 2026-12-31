//! Формы содержимого читалки на границе Specta.
use aruna::pdf::layout::{
    reading::{ReadingLine, Style},
    Piece,
};
use serde::{Deserialize, Serialize};
use specta::Type;

// Обычные группы остаются числами в IPC и сохраненных сеансах.
// Индекс – часть обозначения, а не дробь: 547.1 и 547.10 различны.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Deserialize, Serialize, Type)]
#[serde(untagged)]
pub(crate) enum Cth {
    Number(u32),
    Code(String),
}

impl std::fmt::Display for Cth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{n}"),
            Self::Code(code) => f.write_str(code),
        }
    }
}

#[derive(Serialize, Type)]
pub(crate) struct CthNode {
    pub cth: Cth,
    pub name: String,
    pub fragments: Vec<FragmentRef>,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FragmentRef {
    pub id: String,
    pub label: String,
    #[specta(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub lang: Option<String>,
    pub corpus: Option<String>,
    pub editor: Option<String>,
    pub year: Option<String>,
    #[specta(optional)]
    pub fingerprint: String,
    pub editor_aliases: Vec<&'static str>,
}

#[derive(Serialize, Type)]
pub(crate) struct FragmentMeta {
    pub lang: Option<String>,
    pub corpus: Option<String>,
    pub editor: Option<String>,
    pub year: Option<String>,
}

#[derive(Serialize, Type)]
pub(crate) struct FragmentKey {
    pub cth: Cth,
    pub id: String,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FragmentDoc {
    pub key: FragmentKey,
    pub label: String,
    #[specta(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub cth: Cth,
    pub cth_name: String,
    #[specta(optional)]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: std::sync::Arc<Vec<Part>>,
    pub pages: std::sync::Arc<Vec<Page>>,
    pub meta: FragmentMeta,
    pub pdf: bool,
}

#[derive(Serialize, Type)]
pub(crate) struct Page {
    pub side: Option<String>,
    pub lines: Vec<Line>,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Line {
    #[specta(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[specta(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cu_parts: Option<Vec<Part>>,
    pub n: Option<u32>,
    pub cuneiform: Option<String>,
    pub words: Vec<Vec<Part>>,
}

#[derive(Serialize, Type)]
pub(crate) struct Part {
    pub t: String,
    pub k: PartKind,
    #[specta(optional)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<Vec<Vec<Part>>>,
}

#[derive(Serialize, Type, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PartKind {
    Syl,
    Sum,
    Det,
    Lac,
    Sup,
    Sub,
    Note,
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

impl Part {
    fn from_piece(style: Style, piece: Piece) -> Self {
        let (k, t) = match piece {
            Piece::Text(t) => (style.into(), t),
            Piece::Sup(t) => (PartKind::Sup, t),
            Piece::Sub(t) => (PartKind::Sub, t),
            Piece::Tab => (style.into(), " ".into()),
            Piece::Note(paragraphs) => {
                let parts: Vec<Vec<Part>> = paragraphs.into_iter().map(parts).collect();
                let mut t = String::new();
                for (i, paragraph) in parts.iter().enumerate() {
                    if i > 0 {
                        t.push('\n');
                    }
                    t.extend(paragraph.iter().map(|part| part.t.as_str()));
                }
                return Self {
                    k: PartKind::Note,
                    t,
                    note: Some(parts),
                };
            }
        };
        Self { t, k, note: None }
    }
}

pub(super) fn parts(pieces: Vec<Piece>) -> Vec<Part> {
    pieces
        .into_iter()
        .map(|p| Part::from_piece(Style::Syllable, p))
        .collect()
}

fn plain(parts: &[Part]) -> String {
    parts.iter().map(|p| p.t.as_str()).collect()
}

// Сноска привязана к месту в слове. Пробелы внутри нее не делят слово.
fn words(runs: Vec<(Style, Piece)>) -> Vec<Vec<Part>> {
    let mut words = Vec::new();
    let mut word = Vec::new();
    for (kind, piece) in runs {
        let part = Part::from_piece(kind, piece);
        // Обычный фрагмент без пробелов уже владеет нужной строкой.
        // Сноска остается целой, даже когда в ней несколько абзацев.
        if part.note.is_some() || (!part.t.is_empty() && !part.t.contains(char::is_whitespace)) {
            word.push(part);
            continue;
        }
        for (i, text) in part.t.split(char::is_whitespace).enumerate() {
            if i > 0 && !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            if !text.is_empty() {
                word.push(Part {
                    t: text.into(),
                    k: part.k,
                    note: None,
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
    for line in lines {
        let mut exact_label = None;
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
                exact_label = Some(exact.to_owned());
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
            let cu = parts(line.cuneiform);
            page.lines.push(Line {
                n,
                label: exact_label,
                cuneiform: (!cu.is_empty()).then(|| plain(&cu)),
                cu_parts: cu.iter().any(|p| p.k != PartKind::Syl).then_some(cu),
                words: words(line.runs),
            });
        }
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_keep_notes_styles_and_unicode_boundaries() {
        let series = words(vec![
            (Style::Syllable, Piece::Text(String::new())),
            (Style::Syllable, Piece::Text("an".into())),
            (Style::Logogram, Piece::Text("TA\u{2003}  DU".into())),
            (
                Style::Syllable,
                Piece::Note(vec![
                    vec![Piece::Text("a b".into())],
                    vec![],
                    vec![Piece::Text("c".into())],
                ]),
            ),
            (Style::Syllable, Piece::Tab),
        ]);
        assert_eq!(series.len(), 2);
        assert_eq!(plain(&series[0]), "anTA");
        assert!(series[0][1].k == PartKind::Sum);
        assert_eq!(plain(&series[1]), "DUa b\n\nc");
        assert_eq!(series[1][1].note.as_ref().unwrap().len(), 3);
    }
}
