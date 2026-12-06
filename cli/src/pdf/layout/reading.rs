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
    pub cuneiform: Vec<Piece>,
    pub runs: Vec<(Style, Piece)>,
}

// Разметку внутри cu и lnr разбирает тот же Builder, что готовит PDF.
// Границы параграфов сносок сохраняются в Piece::Note.
fn displayed(value: &str, place: Where) -> Vec<Piece> {
    let mut builder = Builder::new(place, None);
    builder.fragment(value, place);
    let mut out = Vec::new();
    for line in builder.sections().into_iter().flatten() {
        if !out.is_empty() {
            out.push(Piece::Text(" ".into()));
        }
        out.extend(line);
    }
    out
}

fn label(value: &str) -> Option<String> {
    let mut words = Vec::new();
    let parts = displayed(value, Where::Value);
    for piece in &parts {
        piece.texts(&mut words);
    }
    let text = words.concat();
    (!text.is_empty()).then_some(text)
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
            for mut piece in resolve(items, &builder.empty) {
                if let Piece::Text(t) = &mut piece {
                    if t.contains(SECTION) {
                        *t = t.replace(SECTION, " ");
                    }
                }
                self.line.runs.push((kind, piece));
            }
        }
        (self.line.label.is_some()
            || !self.line.cuneiform.is_empty()
            || self.line.runs.iter().any(|(_, p)| match p {
                Piece::Text(t) => !t.trim().is_empty(),
                Piece::Tab => false,
                _ => true,
            }))
        .then_some(self.line)
    }
}

pub struct Manuscript {
    pub notes: Vec<Piece>,
    pub lines: Vec<ReadingLine>,
}

pub fn manuscript(doc: &Document<'_>) -> Manuscript {
    let mut heading = Builder::new(Where::Body, None);
    let events = markup::events(doc);
    let mut out = Vec::new();
    let mut current = Pending::default();
    let mut builder = Builder::new(Where::Body, None);
    let mut stack = Vec::new();
    let mut in_text = false;
    let mut in_transliteration = false;
    let mut saw_line = false;
    let mut metadata = false;
    for event in &events {
        let outer = stack.last().copied().unwrap_or(Style::Syllable);
        match event {
            Event::Start(tag) => {
                stack.push(style(&tag.local, outer));
                match tag.local.as_ref() {
                    // У ряда рукописей (KBo 44.17) строки продолжаются
                    // после </text>, внутри того же раздела транслитерации.
                    "div1" => in_transliteration = tag.attribute("type") == Some("transliteration"),
                    "text" => in_text = true,
                    "Manuscripts" if !saw_line => metadata = true,
                    // Повторный блок может содержать саму транслитерацию
                    // (KBo 64.205). Не смешиваем ее с предыдущей строкой.
                    "Manuscripts" | "lb" | "l" if in_text || in_transliteration => {
                        saw_line = true;
                        out.extend(current.finish(builder));
                        builder = Builder::new(Where::Body, None);
                        current = Pending::default();
                        current.line.label = tag.attribute("lnr").and_then(label);
                        current.line.cuneiform = tag
                            .attribute("cu")
                            .map(|v| displayed(v, Where::Cu))
                            .unwrap_or_default();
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
                if name == "div1" {
                    in_transliteration = false;
                    saw_line = false;
                }
                continue;
            }
            Event::Text(_) => {}
        }
        if metadata && matches!(event, Event::Start(tag) if tag.local == "note") {
            // Примечания к рукописи относятся ко всему тексту. Если поместить
            // их в строку до первого lb, в читалке появится лишняя страница.
            heading.event(event);
        }
        if !(in_text || in_transliteration) || metadata {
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
    Manuscript {
        notes: heading.sections().into_iter().flatten().flatten().collect(),
        lines: out,
    }
}

pub fn lines(doc: &Document<'_>) -> Vec<ReadingLine> {
    manuscript(doc).lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(xml: &str) -> Vec<ReadingLine> {
        lines(&Document::read(xml.as_bytes()).unwrap())
    }

    fn text(line: &ReadingLine) -> String {
        let mut texts = Vec::new();
        for (_, part) in &line.runs {
            part.texts(&mut texts);
        }
        texts.concat()
    }

    #[test]
    fn labels_and_cuneiform_belong_to_their_own_line() {
        let page = read(
            r#"<doc>header<text><Manuscripts>catalogue</Manuscripts><lb lnr="Vs. 1′" cu="𒀀"/>a-na<l lnr="2" cu=""/>nu<lb/><lb lnr="3"/></text>footer</doc>"#,
        );
        assert_eq!(page.len(), 3);
        assert_eq!(page[0].label.as_deref(), Some("Vs. 1′"));
        assert_eq!(page[0].cuneiform, [Piece::Text("𒀀".into())]);
        assert_eq!(text(&page[0]), "a-na");
        assert_eq!(page[1].label.as_deref(), Some("2"));
        assert!(page[1].cuneiform.is_empty());
        assert_eq!(text(&page[1]), "nu");
        assert_eq!(page[2].label.as_deref(), Some("3"));
        assert!(page[2].runs.is_empty());
    }

    #[test]
    fn continuation_lines_and_embedded_manuscript_text_stay_in_order() {
        let lines = read(
            r#"<doc><div1 type="transliteration"><text><lb lnr="1"/>A<Manuscripts><InvNr>Rs. 2</InvNr> <aGr>QA</aGr><corr c="?"/>-TI</Manuscripts></text><lb lnr="3" cu="𒀀"/>B<corr c="!"/></div1>footer</doc>"#,
        );
        assert_eq!(lines.len(), 3);
        assert_eq!(text(&lines[0]), "A");
        assert_eq!(text(&lines[1]), "Rs. 2 QA?-TI");
        assert_eq!(text(&lines[2]), "B!");
        assert_eq!(lines[2].label.as_deref(), Some("3"));
        assert_eq!(lines[2].cuneiform, [Piece::Text("𒀀".into())]);
    }

    #[test]
    fn erasures_span_styles_and_empty_erasures_are_named() {
        let page = read(
            "<text><lb/><ras_in/><det>m</det><sGr><w>URU</w></sGr><ras_fin/>-ni<lb/><ras_in/><ras_fin/></text>",
        );
        assert_eq!(page.len(), 2);
        assert_eq!(text(&page[0]), "⟦mURU⟧-ni");
        let styles: Vec<_> = page[0].runs.iter().map(|(kind, _)| *kind).collect();
        use Style::*;
        assert!(styles == [Damage, Determinative, Logogram, Damage, Syllable]);
        assert_eq!(text(&page[1]).trim(), "(Rasur)");
    }

    #[test]
    fn inline_notes_tabs_and_sections_keep_the_text_separated() {
        let page = read(
            r#"<text xmlns:text="urn:test"><lb/>a<text:tab/>b<note c="𒀀 &amp; x"/><del_in/>c<del_fin/><parsep/>d</text>"#,
        );
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].label, None);
        assert!(matches!(page[0].runs[1].1, Piece::Tab));
        assert_eq!(
            page[0].runs[3].1,
            Piece::Note(vec![vec![Piece::Text("𒀀 & x".into())]])
        );
        assert_eq!(text(&page[0]), "ab𒀀 & x[c] d");
    }

    #[test]
    fn manuscript_notes_keep_paragraphs_and_do_not_create_a_reading_line() {
        let xml = r#"<doc xmlns:AO="urn:ao">
            <AO:Manuscripts>
              <AO:InvNr>Ignored catalogue text</AO:InvNr>
              <note c="&lt;P_f_Footnote&gt;First&lt;corr c='?'/&gt;&lt;/P_f_Footnote&gt;&lt;P_f_Footnote&gt;Second&lt;subscr c='2'/&gt;&lt;/P_f_Footnote&gt;"/>
            </AO:Manuscripts>
            <div1 type="transliteration"><text><lb lnr="1"/>a-na<note c="Inline"/></text></div1>
            <div1 type="translation"><lb lnr="2"/>Not a transliteration<note c="Not a manuscript note"/></div1>
        </doc>"#;
        let document = Document::read(xml.as_bytes()).unwrap();
        let reading = manuscript(&document);

        assert_eq!(
            reading.notes,
            [Piece::Note(vec![
                vec![Piece::Text("First".into()), Piece::Sup("?".into())],
                vec![Piece::Text("Second".into()), Piece::Sub("2".into())],
            ])]
        );
        assert_eq!(reading.lines.len(), 1);
        assert_eq!(reading.lines[0].label.as_deref(), Some("1"));
        assert_eq!(
            reading.lines[0].runs.last().map(|(_, p)| p),
            Some(&Piece::Note(vec![vec![Piece::Text("Inline".into())]]))
        );
        assert_eq!(text(&reading.lines[0]), "a-naInline");
    }

    #[test]
    fn line_attributes_keep_scientific_marks_and_join_separate_pieces() {
        let page = read(
            r#"<text><lb lnr="Vs. I&lt;parsep/&gt;2′" cu="𒀀&lt;corr c='?'/&gt;&lt;subscr c='2'/&gt;&lt;gap t='line' c='…'/&gt;𒁹"/>nu</text>"#,
        );

        assert_eq!(page.len(), 1);
        assert_eq!(page[0].label.as_deref(), Some("Vs. I 2′"));
        assert_eq!(
            page[0].cuneiform,
            [
                Piece::Text("𒀀".into()),
                Piece::Sup("?".into()),
                Piece::Sub("2".into()),
                Piece::Text(" ".into()),
                Piece::Text("…".into()),
                Piece::Text(" ".into()),
                Piece::Text("𒁹".into()),
            ]
        );
        assert_eq!(text(&page[0]), "nu");
    }

    #[test]
    fn gaps_and_paragraph_numbers_keep_their_text_between_words() {
        let page = read(
            r#"<text xmlns:AO="urn:ao"><lb lnr="1"/>A<gap t="line" c="…"/>B<AO:ParagrNr c="§ 2"/>C<gap c="&lt;parsep/&gt;"/>D<lb lnr="2"/>E</text>"#,
        );
        assert_eq!(page.len(), 2);
        assert_eq!(page[0].label.as_deref(), Some("1"));
        assert_eq!(text(&page[0]), "A … B § 2 C D");
        assert_eq!(page[1].label.as_deref(), Some("2"));
        assert_eq!(text(&page[1]), "E");
    }

    #[test]
    fn determinatives_logograms_and_damage_keep_their_style_across_wrappers() {
        use Style::*;
        let page = read(
            r#"<text><lb/><d>D</d><det>m</det><Det>f</Det><sGr>URU</sGr><aGr><w>QA</w></aGr><SumGRAM>LUGAL</SumGRAM><AkkGRAM>EN</AkkGRAM><laes_in/>a<laes_fin/><gap c="…"/></text>"#,
        );

        assert_eq!(page.len(), 1);
        let expected = [
            (Determinative, "D"),
            (Determinative, "m"),
            (Determinative, "f"),
            (Logogram, "URU"),
            (Logogram, "QA"),
            (Logogram, "LUGAL"),
            (Logogram, "EN"),
            (Damage, "⸢"),
            (Syllable, "a"),
            (Damage, "⸣"),
            (Damage, "…"),
        ];
        assert_eq!(page[0].runs.len(), expected.len());
        for ((style, piece), (expected_style, expected_text)) in page[0].runs.iter().zip(expected) {
            assert!(*style == expected_style, "{expected_text}");
            assert!(matches!(piece, Piece::Text(t) if t == expected_text));
        }
    }

    #[test]
    fn empty_editorial_lines_are_skipped_but_notes_and_signs_are_retained() {
        let page = read(
            r#"<text xmlns:text="urn:test"><lb lnr=" "/> <text:tab/><lb/><note c="Witness note"/><lb cu="𒀀"/><lb lnr="4"/>a</text>"#,
        );

        assert_eq!(page.len(), 3);
        assert!(page[0].label.is_none());
        assert_eq!(page[0].runs.len(), 1);
        assert_eq!(
            page[0].runs[0].1,
            Piece::Note(vec![vec![Piece::Text("Witness note".into())]])
        );
        assert!(page[1].runs.is_empty());
        assert_eq!(page[1].cuneiform, [Piece::Text("𒀀".into())]);
        assert_eq!(page[2].label.as_deref(), Some("4"));
        assert_eq!(text(&page[2]), "a");
    }
}
