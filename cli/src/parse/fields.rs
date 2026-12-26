//! One function per column of [`ManuscriptRecord`].
//!
//! Each `extract_*` here is given the windows [`super::parse_manuscript`] cut
//! and answers for its own field only: where to look, in what order, and what
//! counts as an answer. The fallbacks are the interesting part — TLHdig is a
//! corpus of hand-edited documents from several decades, and no field sits in
//! the same place in all 24 000 of them.
//!
//! [`ManuscriptRecord`]: super::ManuscriptRecord

use super::MISSING;
use crate::xml_scan::{
    attr_value, eq_ci, find_ci, find_close_tag, find_cth_number, find_open_tags,
    for_each_start_tag, for_each_start_tag_at, strip_tags_bytes, tag_text,
};
use std::collections::HashMap;
use std::path::Path;

/// Read bytes as UTF-8, or as nothing.
///
/// Every caller here is reading a tag or attribute that the corpus writes in
/// ASCII, and a document that manages invalid UTF-8 in one of them has no
/// answer to give for that field. Empty is that answer.
#[inline]
fn utf8(b: &[u8]) -> &str {
    std::str::from_utf8(b).unwrap_or("")
}

/// Publication siglum: `docID`, else `TxtPubl`, else `title`, else the filename.
///
/// The filename is the last resort rather than the first: it is always present,
/// so consulting it earlier would mask the documents that do carry a siglum.
pub fn extract_sigla(header: &str, xml: &str, path: &str) -> String {
    // `docID` and `TxtPubl` are looked for in the wider window as well: TLHdig
    // puts `<AO:TxtPubl>` in the body, beside the inventory number.
    if let Some(text) = text_of(header, b"docID")
        .or_else(|| text_of(xml, b"docID"))
        .filter(|text| !is_join_mark(text) && !carries_replacement(text))
    {
        return text;
    }
    if let Some(text) = text_of(header, b"TxtPubl").or_else(|| text_of(xml, b"TxtPubl")) {
        // `KBo 17.86 {€1}+KBo 15.62 {€2}` — the join marks belong to the
        // manuscript list, not to the siglum this row is filed under.
        let primary = text.split('{').next().unwrap_or(&text);
        let primary = normalize_ws(primary);
        if !primary.is_empty() && !is_join_mark(&primary) && !carries_replacement(&primary) {
            return primary;
        }
    }
    if let Some(text) = text_of(header, b"title").filter(|text| !carries_replacement(text)) {
        return text;
    }
    file_stem(path).unwrap_or_else(|| MISSING.to_string())
}

/// Whether a value is one of the corpus's join marks rather than a siglum.
///
/// TLHdig marks joined fragments with `{€1}`, `{€2}` … in the manuscript list.
/// Three documents carry such a mark in `docID`, where the siglum belongs, with
/// the opening brace lost somewhere upstream — and taking it at face value
/// published `€1}` and `€7}` as the names of manuscripts. Each of those
/// documents names itself properly elsewhere: `KBo 51.34` in `TxtPubl`, and
/// `KUB 54.65+` in the file name, which the chain above reaches once the mark
/// is refused.
///
/// `€` is what makes this recognisable, and it is safe to key on: no siglum in
/// the corpus contains it, and nothing else this field ever holds does either.
/// Named outright rather than matched by shape, like the artefacts
/// [`normalise_lang`] drops, so an unfamiliar but genuine siglum cannot be
/// swallowed by the same rule.
fn is_join_mark(text: &str) -> bool {
    text.contains('€')
}

/// Whether a value carries U+FFFD, the character a lossy read puts in place of
/// bytes that are not UTF-8.
///
/// The header window is decoded with replacement, so such a character is one
/// the source does not have — the release gate of 2026-09-13 got the package
/// file `KBo 55.173���.xml` from a `docID` holding `E9 FF FE`. A siglum made of
/// it names a file, a row and a PDF after something nobody wrote. The chain
/// goes on to what the source does say, and the archive entry's own name is
/// always there at its end. No siglum in the corpus contains the character.
fn carries_replacement(text: &str) -> bool {
    text.contains('\u{FFFD}')
}

/// Text of the first `<tag>`, whitespace collapsed, or `None` if it says nothing.
///
/// The three steps went together at every call site — read, normalise, discard
/// if blank — and writing them out each time is what made the fallback chains
/// above hard to see for what they are.
fn text_of(hay: &str, tag: &[u8]) -> Option<String> {
    let text = normalize_ws(&first_tag_text(hay, tag)?);
    (!text.is_empty()).then_some(text)
}

/// The same answer as [`text_of`], from an element already located.
///
/// Split out so a caller that found the element itself does not have to search
/// for it again to read it.
fn text_of_span(raw: &[u8]) -> Option<String> {
    let stripped = strip_tags_bytes(raw);
    let text = normalize_ws(String::from_utf8_lossy(&stripped).trim());
    (!text.is_empty()).then_some(text)
}

/// The file's own name, without extension or surrounding space.
fn file_stem(path: &str) -> Option<String> {
    let stem = Path::new(path).file_stem()?.to_str()?.trim();
    (!stem.is_empty()).then(|| stem.to_string())
}

/// Catalogue number: the path first, then `<cth>` attributes, then loose text.
///
/// The path wins because the archive is laid out by catalogue number
/// (`CTH 786_XML_HFR/…`), so it is the one statement of the number that is
/// there for every document.
pub fn extract_cth(header: &str, xml: &str, path: &str) -> Option<String> {
    if let Some(n) = find_cth_number(path.as_bytes()) {
        return Some(format!("CTH {}", utf8(n)));
    }
    // <cth neu="CTH 786" …>
    let from_attribute = first_in_start_tags(header, |local, attrs| {
        if !eq_ci(local, b"cth") {
            return None;
        }
        [b"neu".as_slice(), b"alt", b"n"]
            .iter()
            .filter_map(|key| attr_value(attrs, key))
            .find_map(|value| match find_cth_number(value) {
                Some(number) => Some(format!("CTH {}", utf8(number))),
                // The attribute may hold the bare number instead.
                None if value.first().is_some_and(u8::is_ascii_digit) => {
                    Some(format!("CTH {}", utf8(value)))
                }
                None => None,
            })
    });
    if from_attribute.is_some() {
        return from_attribute;
    }
    if let Some(n) = find_cth_number(header.as_bytes()) {
        return Some(format!("CTH {}", utf8(n)));
    }
    let early = xml.as_bytes().get(..4096.min(xml.len())).unwrap_or(b"");
    find_cth_number(early).map(|n| format!("CTH {}", utf8(n)))
}

/// Credits for the text itself, in order of preference. The AOxml tags
/// `uebern` and `trlst` credit the adoption and preparation of transliterations.
/// Annotations, proofreading, validation and catalogue work remain in the XML.
const EDITOR_ROLE_PRIORITY: &[&[u8]] = &[
    b"author",
    b"uebern",
    b"trlst",
    b"transliteration",
    b"editor",
];

/// The author or editor, and the year recorded on that very element.
/// Creation and revision dates describe the electronic record, so a credit
/// without its own date keeps a blank year.
pub fn extract_editor_and_year(header: &str) -> (Option<String>, Option<String>) {
    let mut best: Option<Credit> = None;
    let bytes = header.as_bytes();
    for_each_start_tag_at(bytes, |local, attrs, content| {
        if let Some(candidate) = Credit::read(bytes, local, attrs, content) {
            if candidate.beats(best.as_ref()) {
                best = Some(candidate);
            }
        }
        false
    });

    match best {
        Some(credit) => (Some(credit.name), credit.year),
        None => (None, None),
    }
}

struct Credit {
    /// Index into [`EDITOR_ROLE_PRIORITY`], with the preferred role first.
    rank: usize,
    name: String,
    year: Option<String>,
}

impl Credit {
    fn read(header: &[u8], local: &[u8], attrs: &[u8], content: usize) -> Option<Self> {
        let rank = EDITOR_ROLE_PRIORITY
            .iter()
            .position(|role| eq_ci(local, role))?;
        let attributes: [&[u8]; 2] = if eq_ci(local, b"author") {
            [b"author", b"editor"]
        } else {
            [b"editor", b"author"]
        };
        // On `uebern`, `src=` names the source of the transliteration.
        let name = attributes
            .iter()
            .filter_map(|key| attr_value(attrs, key))
            .map(|value| normalize_ws(utf8(value)))
            .find(|name| is_person(name))
            .or_else(|| {
                if attrs.ends_with(b"/") {
                    return None;
                }
                let end = find_close_tag(header, content, local)?;
                text_of_span(&header[content..end]).filter(|name| is_person(name))
            })?;
        Some(Self {
            rank,
            name,
            year: attr_value(attrs, b"date").and_then(year_from_date_value),
        })
    }

    /// Keep the first credit of a given role unless only the later one is dated.
    fn beats(&self, current: Option<&Self>) -> bool {
        current.is_none_or(|best| {
            self.rank < best.rank
                || (self.rank == best.rank && best.year.is_none() && self.year.is_some())
        })
    }
}

fn is_person(name: &str) -> bool {
    !name.is_empty()
        && !["auto", "system", "hfr"]
            .iter()
            .any(|marker| name.eq_ignore_ascii_case(marker))
}

/// A bare year or the leading year of an ISO-style date or timestamp.
fn year_from_date_value(raw: &[u8]) -> Option<String> {
    let value = utf8(raw).trim();
    let year = value.get(..4)?;
    let number = year.parse::<u32>().ok()?;
    (year.bytes().all(|byte| byte.is_ascii_digit())
        && (1900..=2100).contains(&number)
        && matches!(value.as_bytes().get(4), None | Some(b'-')))
    .then(|| year.to_owned())
}

/// Museum / excavation inventory number.
///
/// Searched in the header first, then in the wider window, because TLHdig keeps
/// it outside the header: `<AO:InvNr>` sits in `<AO:Manuscripts>` in the body.
/// Looking only at the header therefore found it in no document at all, and
/// every one of the 24 000 records carried the missing-value dash — while the
/// numbers are what makes a manuscript findable by its museum id in search.
pub fn extract_inv(header: &str, window: &str) -> String {
    /// The spellings this element is written with, in the order they are
    /// preferred. `invNr` is not among them: the tag match is case-insensitive,
    /// so it is the same question as `InvNr` asked a second time.
    const NAMES: [&[u8]; 2] = [b"InvNr", b"inv"];

    // One walk per window instead of one per spelling. Locating a tag means
    // walking every tag in the haystack, and this extractor was doing that six
    // times for a field only 11.6 % of the corpus carries — which made it 65 %
    // of the parse, measured. The order of the answers is unchanged: the first
    // element of the preferred spelling wins, and only if it says nothing does
    // the next spelling get a turn.
    for hay in [header, window] {
        let bytes = hay.as_bytes();
        let mut found = [None; NAMES.len()];
        find_open_tags(bytes, &NAMES, &mut found);

        for (name, open) in NAMES.iter().zip(found) {
            let Some((_, content)) = open else { continue };
            let Some(close) = find_close_tag(bytes, content, name) else {
                continue;
            };
            if let Some(text) = text_of_span(&bytes[content..close]) {
                return text;
            }
        }
    }
    MISSING.to_string()
}

/// Count language annotations on all start tags, including word-level tags.
/// The shared scanner skips comments and CDATA. Rank by frequency, then code.
pub fn extract_lang(xml: &str) -> String {
    let mut counts = HashMap::<&str, usize>::new();
    for_each_start_tag(xml.as_bytes(), |_, attrs| {
        // Большинство тегов не содержат языка. Сначала отсеиваем их,
        // затем проверяем полное имя атрибута, как для остальных полей.
        if memchr::memchr2(b'l', b'L', attrs).is_none() {
            return false;
        }
        if let Some(value) = attr_value(attrs, b"lg") {
            let code = utf8(value);
            if code.len() <= 8 {
                let folded = normalise_lang(code);
                if folded != MISSING {
                    *counts.entry(folded).or_default() += 1;
                }
            }
        }
        false
    });
    if counts.is_empty() {
        return MISSING.to_string();
    }

    let mut ranked: Vec<_> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    ranked
        .into_iter()
        .map(|(code, _)| code)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Fold the spelling variants used across TLHdig into one code per language.
///
/// Every entry here is a reading of what the corpus wrote, never a guess about
/// what it meant. `Hattian` is the language `Hat` spelled out — the corpus uses
/// both, and listing them side by side would show one language twice in the
/// same row, which is what surfaced when the column began naming all of them.
///
/// Codes left alone on purpose, because folding them would be an inference
/// rather than a reading: `Lu` (one line, in a manuscript from a Luwian volume,
/// so probably `Luw` — but one occurrence is not evidence enough to merge two
/// languages), and `Lin`, which appears on words rather than lines and whose
/// meaning is not recoverable from the data. Both are shown as the corpus
/// writes them.
fn normalise_lang(code: &str) -> &str {
    match code {
        "Hit" | "Hitt" => "Hit",
        "Hur" | "Hurr" => "Hur",
        "Akk" | "Akkd" => "Akk",
        "Hat" | "Hattian" => "Hat",
        // `ign` is the corpus saying "not identified". `5f_` is not a language
        // at all: it sits where one belongs on 100 lines whose cuneiform is
        // empty or unreadable, an artefact of data entry. `w` is a slip of the
        // same kind — the element's own name typed into its attribute — and
        // occurs exactly once in the corpus, on a `<w>` inside a Hittite line of
        // `CTH 606_XML_HFR/KBo 38.5.xml`; it reached the table as a language and
        // that row read `Hit, Hat, w`. Named outright rather than matched by
        // shape, so a real code that is new to us can never be swallowed by the
        // same rule.
        "ign" | "5f_" | "w" | "" => MISSING,
        other => other,
    }
}

/// Series token from a path segment like `CTH 786_XML_HFR/…`.
pub fn extract_corpus(path: &str) -> String {
    let mut from = 0;
    while let Some(rel) = find_ci(&path.as_bytes()[from..], b"_XML_") {
        let start = from + rel + 5;
        let corpus = path
            .get(start..)
            .and_then(|rest| rest.split(['/', '\\']).next())
            .unwrap_or("")
            .trim();
        if !corpus.is_empty() {
            return corpus.to_string();
        }
        from = start;
    }
    MISSING.to_string()
}

/// First start tag `pick` has an answer for.
///
/// `for_each_start_tag` reports every tag and asks whether to stop, which left
/// each caller carrying a mutable `found` and remembering to return `true`.
/// This says what those callers meant: the first answer, then stop.
fn first_in_start_tags<T>(hay: &str, mut pick: impl FnMut(&[u8], &[u8]) -> Option<T>) -> Option<T> {
    let mut found = None;
    for_each_start_tag(hay.as_bytes(), |local, attrs| {
        found = pick(local, attrs);
        found.is_some()
    });
    found
}

/// Text of the first `<local>` element, tags stripped, or `None` if it is blank.
fn first_tag_text(hay: &str, local: &[u8]) -> Option<String> {
    let raw = tag_text(hay.as_bytes(), local)?;
    let stripped = strip_tags_bytes(raw);
    let s = String::from_utf8_lossy(&stripped);
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

/// Collapse every run of whitespace to one space — the corpus indents freely.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every language the text uses, and the one it mostly is first.
    /// **`lg=` в комментарии – не язык документа.**
    ///
    /// Считалось сырым поиском подстроки, и редакторское замечание вида
    /// `<!-- lg="Akk" под вопросом -->` попадало в счет наравне с разметкой.
    /// Корпус такие комментарии содержит, а язык уходит в опись и в манифест,
    /// то есть надсчет виден читателю.
    #[test]
    fn a_language_mentioned_in_a_comment_is_not_counted() {
        let xml = r#"<body><!-- lg="Akk" lg="Akk" lg="Akk" под вопросом --><l lg="Hit"/></body>"#;
        assert_eq!(extract_lang(xml), "Hit");

        // Незакрытый комментарий тянется до конца окна.
        let open = r#"<body><l lg="Hit"/><!-- lg="Akk" lg="Akk""#;
        assert_eq!(extract_lang(open), "Hit");
    }

    #[test]
    fn languages_are_listed_with_the_dominant_one_first() {
        let xml = r#"<body><l lg="Hit"/><l lg="Hit"/><l lg="Akk"/></body>"#;
        assert_eq!(extract_lang(xml), "Hit, Akk");

        // The order follows the text, not the alphabet.
        let hurrian = r#"<body><l lg="Hur"/><l lg="Hur"/><l lg="Hit"/></body>"#;
        assert_eq!(extract_lang(hurrian), "Hur, Hit");
    }

    /// A single-language manuscript reads exactly as it did before — which is
    /// 93% of this corpus.
    #[test]
    fn language_after_a_quoted_comparison_is_counted() {
        assert_eq!(
            extract_lang(r#"<w m="a > b" LG='Hattian'/><w lg="Hit"/>"#),
            "Hat, Hit"
        );
    }

    #[test]
    fn one_language_is_still_one_word() {
        assert_eq!(
            extract_lang(r#"<body><l lg="Hit"/><l lg="Hit"/></body>"#),
            "Hit"
        );
    }

    /// Spelling variants are one language, not two entries side by side.
    ///
    /// The corpus really does write `Hat` and `Hattian` in one manuscript, and
    /// listing both was the first thing this column got wrong.
    #[test]
    fn variants_fold_before_they_are_listed() {
        assert_eq!(extract_lang(r#"<l lg="Hit"/><l lg="Hitt"/>"#), "Hit");
        assert_eq!(
            extract_lang(r#"<l lg="Akk"/><l lg="Akkd"/><l lg="Hit"/>"#),
            "Akk, Hit"
        );
        assert_eq!(
            extract_lang(r#"<l lg="Hat"/><l lg="Hattian"/><l lg="Hit"/>"#),
            "Hat, Hit"
        );
    }

    /// `5f_` is not a language: it stands where one belongs on lines with no
    /// readable cuneiform. It must not reach the table as though it were.
    #[test]
    fn the_data_entry_artefact_is_not_a_language() {
        assert_eq!(extract_lang(r#"<l lg="5f_"/>"#), MISSING);
        assert_eq!(extract_lang(r#"<l lg="5f_"/><l lg="Hit"/>"#), "Hit");
    }

    /// `w` is the element's own name typed into its attribute. One document
    /// does it, and that row read `Hit, Hat, w`.
    #[test]
    fn the_element_name_typed_into_its_attribute_is_not_a_language() {
        assert_eq!(extract_lang(r#"<w lg="w"/>"#), MISSING);
        assert_eq!(
            extract_lang(r#"<lb lg="Hit"/><lb lg="Hat"/><w lg="w"/>"#),
            "Hat, Hit",
            "dropping the slip must not disturb the languages named beside it"
        );
    }

    /// Codes we cannot resolve are shown as written rather than guessed at.
    #[test]
    fn unresolved_codes_are_passed_through_unchanged() {
        assert_eq!(extract_lang(r#"<l lg="Lu"/>"#), "Lu");
        assert_eq!(extract_lang(r#"<l lg="Lin"/>"#), "Lin");
        assert_eq!(extract_lang(r#"<l lg="Sum"/><l lg="Pal"/>"#), "Pal, Sum");
    }

    /// A tie must not depend on hash order, or the catalog would differ
    /// between runs of the same parser over the same archive.
    #[test]
    fn equal_counts_are_ordered_by_the_code_itself() {
        let xml = r#"<l lg="Luw"/><l lg="Hat"/><l lg="Akk"/>"#;
        assert_eq!(extract_lang(xml), "Akk, Hat, Luw");
        // Same input, opposite document order: same answer.
        let other = r#"<l lg="Akk"/><l lg="Luw"/><l lg="Hat"/>"#;
        assert_eq!(extract_lang(other), "Akk, Hat, Luw");
    }

    #[test]
    fn language_accepts_single_quotes_and_folds_variants() {
        assert_eq!(extract_lang("<l lg='Hitt'/>"), "Hit");
        assert_eq!(extract_lang(r#"<l lg="Akkd"/>"#), "Akk");
        assert_eq!(extract_lang(r#"<l lg="ign"/>"#), MISSING);
        assert_eq!(extract_lang("<body/>"), MISSING);
    }

    /// `ign` means "not identified" and is dropped, but dropping it must not
    /// hide the languages that *are* named beside it.
    #[test]
    fn unidentified_lines_do_not_erase_the_identified_ones() {
        assert_eq!(
            extract_lang(r#"<l lg="ign"/><l lg="ign"/><l lg="Hit"/>"#),
            "Hit"
        );
    }

    /// `lg=` must be a whole attribute name, not the tail of another one.
    #[test]
    fn language_ignores_attributes_merely_ending_in_lg() {
        assert_eq!(extract_lang(r#"<l flg="Hit"/>"#), MISSING);
        assert_eq!(extract_lang(r#"<l flg="Hit"/><l lg="Akk"/>"#), "Akk");
    }

    #[test]
    fn corpus_comes_from_the_xml_path_segment() {
        assert_eq!(extract_corpus("TLH/CTH 786_XML_HFR/KBo 17.86+.xml"), "HFR");
        assert_eq!(extract_corpus("a/b_xml_TLH/c.xml"), "TLH");
        assert_eq!(extract_corpus("no/marker/here.xml"), MISSING);
    }
}
