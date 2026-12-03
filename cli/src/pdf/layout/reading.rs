//! Interactive reading uses the same markup and editorial signs as the PDF.
//! Keep the original line labels, word styles and cuneiform separate until IPC.
use super::{markup, resolve, Builder, Document, Event, Item, Piece, Where, SECTION};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Syllable,
    Logogram,
    Determinative,
    Damage,
}

#[derive(Default)]
pub struct ReadingLine {
    pub label: Option<String>,
    pub cuneiform: Option<String>,
    pub runs: Vec<(Style, String)>,
}

fn plain(pieces: Vec<Piece>) -> String {
    let mut out = String::new();
    for piece in pieces {
        match piece {
            Piece::Text(t) | Piece::Sup(t) | Piece::Sub(t) => out.push_str(&t),
            Piece::Tab => out.push(' '),
            Piece::Note(paragraphs) => {
                out.push_str(" (");
                out.push_str(
                    &paragraphs
                        .into_iter()
                        .map(plain)
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                out.push_str(") ");
            }
        }
    }
    out
}

fn displayed(value: &str, place: Where) -> Option<String> {
    let mut builder = Builder::new(place, None);
    builder.fragment(value, place);
    let s = builder
        .sections()
        .into_iter()
        .flatten()
        .map(plain)
        .collect::<Vec<_>>()
        .join(" ");
    (!s.is_empty()).then_some(s)
}

fn style(name: &str, outer: Style) -> Style {
    match name {
        "d" | "det" | "Det" => Style::Determinative,
        "sGr" | "aGr" | "SumGRAM" | "AkkGRAM" => Style::Logogram,
        "gap" | "del_in" | "del_fin" | "laes_in" | "laes_fin" | "ras_in" | "ras_fin" => {
            Style::Damage
        }
        _ => outer,
    }
}

// Keep erasures unresolved until the whole line has been read. A style
// boundary may lie between ras_in and ras_fin.
#[derive(Default)]
struct Pending {
    line: ReadingLine,
    spans: Vec<(Style, Vec<Item>)>,
}

impl Pending {
    fn finish(mut self, builder: Builder<'_>) -> Option<ReadingLine> {
        for (kind, items) in self.spans {
            let text = plain(resolve(items, &builder.empty)).replace(SECTION, " ");
            if !text.is_empty() {
                self.line.runs.push((kind, text));
            }
        }
        (self.line.label.is_some()
            || self.line.cuneiform.is_some()
            || self.line.runs.iter().any(|(_, s)| !s.trim().is_empty()))
        .then_some(self.line)
    }
}

pub fn lines(doc: &Document<'_>) -> Vec<ReadingLine> {
    let events = markup::events(doc);
    let mut out = Vec::new();
    let mut current = Pending::default();
    let mut builder = Builder::new(Where::Body, None);
    let mut stack = Vec::new();
    let mut in_text = false;
    let mut metadata = false;
    for event in &events {
        let outer = stack.last().copied().unwrap_or(Style::Syllable);
        match event {
            Event::Start(tag) => {
                stack.push(style(&tag.local, outer));
                match tag.local.as_ref() {
                    "text" => in_text = true,
                    "Manuscripts" => metadata = true,
                    "lb" | "l" if in_text => {
                        out.extend(current.finish(builder));
                        builder = Builder::new(Where::Body, None);
                        current = Pending::default();
                        current.line.label = tag
                            .attribute("lnr")
                            .and_then(|v| displayed(v, Where::Value));
                        current.line.cuneiform =
                            tag.attribute("cu").and_then(|v| displayed(v, Where::Cu));
                        continue;
                    }
                    _ => {}
                }
            }
            Event::End(name) => {
                stack.pop();
                if name == "Manuscripts" {
                    metadata = false;
                }
                if name == "text" {
                    in_text = false;
                }
                continue;
            }
            Event::Text(_) => {}
        }
        if !in_text || metadata {
            continue;
        }
        let kind = stack.last().copied().unwrap_or(outer);
        builder.event(event);
        // Most tags contribute no text. Keep the normal single-line buffer
        // until an editorial marker explicitly starts another line or section.
        if let [section] = builder.sections.as_mut_slice() {
            if let [items] = section.as_mut_slice() {
                if !items.is_empty() {
                    current.spans.push((kind, std::mem::take(items)));
                }
                continue;
            }
        }
        let sections = std::mem::replace(&mut builder.sections, vec![vec![Vec::new()]]);
        for (i, items) in sections.into_iter().flatten().enumerate() {
            if i > 0 {
                current
                    .spans
                    .push((kind, vec![Item::Piece(Piece::Text(" ".into()))]));
            }
            if !items.is_empty() {
                current.spans.push((kind, items));
            }
        }
    }
    out.extend(current.finish(builder));
    out
}
