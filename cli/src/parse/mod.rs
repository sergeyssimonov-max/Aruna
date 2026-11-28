//! Heuristic parser for TLHdig / AOxml manuscript documents.
//!
//! Tags and attributes are located with [`crate::xml_scan`]: no regex, no
//! full-DOM parse, only the header window. Missing fields → `—`.
//!
//! The work divides three ways, and the files follow the division:
//!
//! * this module owns the record, and the windows a document is read through —
//!   the decisions every field depends on;
//! * `fields` pulls one column each out of those windows;
//! * `classify` answers a different question entirely — whether an archive
//!   entry is a manuscript at all — and is the only part [`crate::archive`]
//!   consults before deciding to read an entry.

mod classify;

// The extractors are the parse's hot path, and measuring them one at a time is
// the only way to replace them one at a time. They are reachable from outside
// the crate only when `bench` is on, so the shipped library's surface is the
// same as it was: a private module caps what `pub` inside it can mean.
#[cfg(not(feature = "bench"))]
mod fields;
#[cfg(feature = "bench")]
pub mod fields;
#[cfg(test)]
mod fixtures;

pub use classify::{is_manuscript_xml, looks_like_manuscript};

use fields::{
    extract_corpus, extract_cth, extract_editor_and_year, extract_inv, extract_lang, extract_sigla,
};

use std::borrow::Cow;

use zip::result::ZipResult;

use crate::xml_scan::{find_close_tag, find_open_tag};

/// Placeholder for missing fields (en-dash per specification).
pub const MISSING: &str = "—";

/// One inventory row extracted from a manuscript XML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManuscriptRecord {
    /// Display title: sigla + CTH, e.g. `KBo 17.86+ · CTH 786`.
    pub title: String,
    /// Publication siglum only (for secondary sort within a CTH group).
    pub sigla: String,
    /// Catalogue group label, e.g. `CTH 547`. `None` if unknown.
    pub cth: Option<String>,
    /// Numeric CTH key for ordering (`547` from `CTH 547`); `u32::MAX` if missing.
    pub cth_num: u32,
    /// Author, transliterator or editor credited in the XML.
    pub authorship: String,
    /// Year recorded on the selected credit.
    pub year: String,
    /// Language codes the text uses, most-used first (`Hit`, `Hit, Hur`, …).
    pub lang: String,
    /// Museum / excavation inventory number (`AO:InvNr`), if any.
    pub inv: String,
    /// Edition series / corpus from path (`HFR`, `TLH`, `HAnn`, …).
    pub corpus: String,
}

/// Only the leading bytes of each XML are needed — AOHeader ends within a few KiB.
pub const HEADER_READ_LIMIT: usize = 16 * 1024;

/// Truncate `s` to at most `max` bytes on a UTF-8 char boundary (never panics).
pub fn truncate_on_char_boundary(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut i = max;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    &s[..i]
}

/// The name of an archive entry, read as its bytes say rather than as its flag
/// says.
///
/// `zip` decodes an entry name as CP437 unless bit 11 of the general purpose
/// flag claims UTF-8, and the corpus archive sets that bit on none of its
/// 26 910 entries. Sixteen of the names are UTF-8 all the same — `München 5.xml`,
/// `İzmir 1270+.xml`, `Çorum 2.xml`, `HT 1.I – II 16.xml` — and CP437 turns the
/// first of them into `Mu╠ênchen 5.xml`: characters the source does not have,
/// which is what specification 4.9.6 forbids. The entry name is the last resort
/// of the siglum chain (`fields::extract_sigla`), the one place a document
/// whose own `docID` cannot be read gets its package file named from — so
/// reading the name wrong is reading it wrong exactly where it is needed.
///
/// CP437 stays for an archive that really is CP437: `fallback` is the crate's
/// own decoding, and it is called only when the bytes are not UTF-8.
/// Measured 2026-09-16: no entry name in this corpus is anything but UTF-8, so
/// on the corpus `fallback` is never called.
///
/// Since `zip` 9 (#807, #789) the crate itself reads a name as UTF-8 first,
/// whatever the flag says, and decodes it on demand – `ZipFile::name` returns a
/// `ZipResult<Cow<str>>`. The paragraph above is the history of 2026-09-16;
/// Aruna keeps its own rule all the same, so the package does not depend on
/// which rule the library happens to follow (owner's decision of 2026-10-17).
pub fn entry_name<'a>(
    raw: &'a [u8],
    fallback: impl FnOnce() -> ZipResult<Cow<'a, str>>,
) -> ZipResult<Cow<'a, str>> {
    match std::str::from_utf8(raw) {
        Ok(name) => Ok(Cow::Borrowed(name)),
        Err(_) => fallback(),
    }
}

/// Parse a single XML document given its archive-relative path and raw text.
///
/// Bibliographic fields use the AOHeader or the leading bytes, depending on
/// the field. Language annotations use the complete text.
pub fn parse_manuscript(path: &str, xml: &str) -> ManuscriptRecord {
    parse_with_languages(path, Windows::of(xml), xml)
}

/// The two views used for leading metadata.
///
/// Named because they are the one thing the whole parse shares: each extractor
/// is handed this same pair and decides for itself which half answers its
/// question. While they were two locals inside [`parse_manuscript`] that was
/// true but invisible, and there was no way to measure cutting them apart from
/// reading them — which is the difference between a parse stage that can be
/// optimised locally and one that can only be timed as a whole.
///
/// Copy, and borrowed from the document: nothing here owns anything.
#[derive(Clone, Copy, Debug)]
pub struct Windows<'a> {
    /// The `AOHeader` / `teiHeader` block, or the leading bytes of a document
    /// that has neither.
    pub header: &'a str,
    /// The leading bytes of the document, up to [`HEADER_READ_LIMIT`].
    pub window: &'a str,
}

impl<'a> Windows<'a> {
    /// Cut the windows a document is read through.
    ///
    /// Bibliographic fields use the leading bytes. Language annotations in
    /// the body are read separately.
    pub fn of(xml: &'a str) -> Self {
        let window = truncate_on_char_boundary(xml, HEADER_READ_LIMIT);
        Windows {
            header: extract_header_slice(window),
            window,
        }
    }
}

/// Parse a document fragment whose windows have already been cut.
/// Language annotations are limited to the bytes supplied in that window.
///
/// The half of [`parse_manuscript`] that reads. Separate so that a benchmark
/// can hand it windows prepared once and time the reading alone, and so a
/// future single-pass extractor can replace this body without any caller
/// noticing.
pub fn parse_windows(path: &str, windows: Windows<'_>) -> ManuscriptRecord {
    parse_with_languages(path, windows, windows.window)
}

fn parse_with_languages(path: &str, windows: Windows<'_>, xml: &str) -> ManuscriptRecord {
    let Windows { header, window } = windows;

    let sigla = extract_sigla(header, window, path);
    let cth = extract_cth(header, window, path);
    let (authorship, year) = extract_editor_and_year(header);

    let cth_num = cth
        .as_ref()
        .and_then(|c| parse_cth_num(c))
        .unwrap_or(u32::MAX);

    ManuscriptRecord {
        title: format_title(&sigla, &cth),
        sigla: if sigla.is_empty() {
            MISSING.to_string()
        } else {
            sigla
        },
        cth,
        cth_num,
        authorship: authorship.unwrap_or_else(|| MISSING.to_string()),
        year: year.unwrap_or_else(|| MISSING.to_string()),
        lang: extract_lang(xml),
        inv: extract_inv(header, window),
        corpus: extract_corpus(path),
    }
}

/// Parse `CTH 547` / `CTH 12.1` → integer major number for sort (547 / 12).
#[inline]
pub fn parse_cth_num(cth: &str) -> Option<u32> {
    let b = cth.as_bytes();
    // skip non-digits
    let mut i = 0usize;
    while i < b.len() && !b[i].is_ascii_digit() {
        i += 1;
    }
    if i >= b.len() {
        return None;
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    std::str::from_utf8(&b[start..i]).ok()?.parse().ok()
}

/// Sort key label for grouping (stable display).
#[inline]
pub fn group_label(rec: &ManuscriptRecord) -> &str {
    rec.cth.as_deref().unwrap_or(MISSING)
}

/// The CTH groups, as consecutive runs of records sharing a label.
///
/// A group is a run rather than a bucket because the records arrive sorted
/// from [`crate::order::sort_records`], and both outputs — the HTML and the
/// site's catalog — must list manuscripts in that one order. Collecting into a
/// map would lose it.
///
/// Both writers used to carry their own copy of this loop.
pub fn group_runs(records: &[ManuscriptRecord]) -> impl Iterator<Item = &[ManuscriptRecord]> {
    let mut start = 0;
    std::iter::from_fn(move || {
        if start >= records.len() {
            return None;
        }
        let label = group_label(&records[start]);
        let mut end = start + 1;
        while end < records.len() && group_label(&records[end]) == label {
            end += 1;
        }
        let run = &records[start..end];
        start = end;
        Some(run)
    })
}

fn format_title(sigla: &str, cth: &Option<String>) -> String {
    match cth {
        Some(c) if !sigla.is_empty() && sigla != MISSING => format!("{sigla} · {c}"),
        Some(c) => c.clone(),
        None if !sigla.is_empty() && sigla != MISSING => sigla.to_string(),
        None => MISSING.to_string(),
    }
}

/// How much of a malformed document to treat as its header.
const HEADER_FALLBACK_LIMIT: usize = 8 * 1024;

/// Prefer the AOHeader / teiHeader block; otherwise the first 8 KiB.
fn extract_header_slice(xml: &str) -> &str {
    for tag in [b"AOHeader".as_slice(), b"teiHeader"] {
        if let Some(header) = header_block(xml, tag) {
            return header;
        }
    }
    truncate_on_char_boundary(xml, HEADER_FALLBACK_LIMIT)
}

/// Text between `<tag>` and `</tag>`.
///
/// The content start sits just past an ASCII `>` and the close tag on an ASCII
/// `<`, so both are character boundaries. Only the malformed-input fallback ends
/// at an arbitrary byte offset, which is why it goes through
/// [`truncate_on_char_boundary`] — slicing there directly used to panic on
/// cuneiform.
fn header_block<'a>(xml: &'a str, tag: &[u8]) -> Option<&'a str> {
    let (_, content) = find_open_tag(xml.as_bytes(), tag)?;
    match find_close_tag(xml.as_bytes(), content, tag) {
        Some(close) => xml.get(content..close),
        None => Some(truncate_on_char_boundary(
            xml.get(content..)?,
            HEADER_FALLBACK_LIMIT,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::SAMPLE_FULL;
    use super::*;

    /// **Имя записи архива читается по своим байтам, а не по чужому флагу.**
    ///
    /// Заслон 13.09.2026, позиция 5, попутная находка 16.09.2026: в архиве
    /// корпуса флага UTF-8 нет ни у одной из 26 910 записей, и `zip` читает
    /// имена как CP437. Шестнадцать имен от этого получают знаки, которых в
    /// источнике нет, – а имя записи и есть последнее звено цепочки сиглы.
    ///
    /// Второй случай – настоящая CP437, где запасное чтение и нужно: байт
    /// `0x9A` там значит «Ü» и никакой последовательностью UTF-8 не является.
    #[test]
    fn an_entry_name_is_read_as_its_bytes_say() {
        // `München 5.xml`, как его пишет macOS: `u` и знак умлаута отдельно.
        let raw = "CTH 570_XML_HDivT/Mu\u{308}nchen 5.xml".as_bytes();
        assert_eq!(
            entry_name(raw, || Ok("CTH 570_XML_HDivT/Mu╠ênchen 5.xml".into())).expect("name"),
            "CTH 570_XML_HDivT/Mu\u{308}nchen 5.xml"
        );

        let cp437 = b"CTH 570/M\x9aNCHEN.XML";
        assert_eq!(
            entry_name(cp437, || Ok("CTH 570/MÜNCHEN.XML".into())).expect("name"),
            "CTH 570/MÜNCHEN.XML",
            "байты не UTF-8 – запасное чтение крейта"
        );
    }

    /// **Расшифровка крейта зовется только для байтов, которые не UTF-8.**
    ///
    /// С `zip` 9 (#807, #789) имя записи расшифровывается по требованию, и
    /// `entry_name` получает эту расшифровку как замыкание. Байты UTF-8 его не
    /// вызывают вовсе – здесь оно паникует, – а байты не UTF-8 получают ровно
    /// то, что оно вернуло.
    #[test]
    fn the_crate_decoding_is_called_only_for_bytes_that_are_not_utf8() {
        let utf8 = "CTH 570_XML_HDivT/Mu\u{308}nchen 5.xml".as_bytes();
        assert_eq!(
            entry_name(utf8, || panic!("байты UTF-8 вызвали запасное чтение")).expect("name"),
            "CTH 570_XML_HDivT/Mu\u{308}nchen 5.xml"
        );

        let not_utf8 = b"M\x81nchen.xml";
        assert_eq!(
            entry_name(not_utf8, || Ok("München.xml".into())).expect("name"),
            "München.xml"
        );
    }

    /// TLHdig keeps the inventory number outside the header — `<AO:InvNr>` sits
    /// in `<AO:Manuscripts>` in the body. Searching the header alone found it in
    /// no document at all, so every record in the corpus carried the dash and
    /// museum numbers vanished from search.
    #[test]
    fn inventory_number_is_found_outside_the_header() {
        let xml = r#"<AOxml xmlns:AO="http://hethiter.net/ns/AO/1.0">
<AOHeader><docID>KBo 3.22</docID></AOHeader>
<AO:Manuscripts> <AO:TxtPubl>KBo 3.22</AO:TxtPubl> <AO:InvNr>VAT 7479</AO:InvNr> </AO:Manuscripts>
<body>…</body></AOxml>"#;
        let rec = parse_manuscript("CTH 1_XML_HAnn/KBo 3.22.xml", xml);
        assert_eq!(rec.inv, "VAT 7479");
    }

    /// A `docID` holding one of the corpus's join marks is not a siglum, and
    /// three documents hold exactly that. The document names itself properly
    /// elsewhere; the chain has to get there.
    #[test]
    fn a_join_mark_where_the_siglum_belongs_is_refused() {
        // `CTH 413_XML_BESRIT/KBo 51.34.xml`, which published `€1}`.
        let with_txtpubl = r"<AOxml><AOHeader><docID>€1}</docID></AOHeader>
<AO:Manuscripts><AO:TxtPubl>KBo 51.34</AO:TxtPubl></AO:Manuscripts></AOxml>";
        assert_eq!(
            parse_manuscript("CTH 413_XML_BESRIT/KBo 51.34.xml", with_txtpubl).sigla,
            "KBo 51.34"
        );

        // `CTH 757_XML_BESRIT/KUB 54.65+.xml`, which has no TxtPubl at all and
        // published `€7}` — the file name was right there.
        let bare = r"<AOxml><AOHeader><docID>€7}</docID></AOHeader></AOxml>";
        assert_eq!(
            parse_manuscript("CTH 757_XML_BESRIT/KUB 54.65+.xml", bare).sigla,
            "KUB 54.65+"
        );
    }

    /// The refusal is for the mark alone. A siglum is taken as written, and the
    /// join marks a manuscript list carries are trimmed as they always were.
    #[test]
    fn an_ordinary_siglum_is_untouched_by_the_join_mark_rule() {
        let xml = r"<AOxml><AOHeader><docID>KBo 17.86+</docID></AOHeader></AOxml>";
        assert_eq!(
            parse_manuscript("CTH 786_XML_HFR/x.xml", xml).sigla,
            "KBo 17.86+"
        );

        let joined = r"<AOxml><AOHeader><docID></docID></AOHeader>
<AO:Manuscripts><AO:TxtPubl>KBo 17.86 {€1}+KBo 15.62 {€2}</AO:TxtPubl></AO:Manuscripts></AOxml>";
        assert_eq!(
            parse_manuscript("CTH 786_XML_HFR/x.xml", joined).sigla,
            "KBo 17.86"
        );
    }

    /// The header still wins when it carries one, and a document without the
    /// tag anywhere reports the missing-value dash rather than empty text.
    #[test]
    fn inventory_number_prefers_the_header_and_tolerates_absence() {
        let in_header = r"<AOxml><AOHeader><docID>X</docID><InvNr>Bo 1234</InvNr></AOHeader>
<AO:Manuscripts><AO:InvNr>VAT 9999</AO:InvNr></AO:Manuscripts></AOxml>";
        assert_eq!(
            parse_manuscript("CTH 1_XML/X.xml", in_header).inv,
            "Bo 1234"
        );

        let absent = r"<AOxml><AOHeader><docID>X</docID></AOHeader><body>t</body></AOxml>";
        assert_eq!(parse_manuscript("CTH 1_XML/X.xml", absent).inv, MISSING);
    }

    #[test]
    fn parses_full_aoxml_with_uebern() {
        let r = parse_manuscript("TLH/CTH 786_XML_HFR/KBo 17.86+.xml", SAMPLE_FULL);
        assert_eq!(r.title, "KBo 17.86+ · CTH 786");
        assert_eq!(r.authorship, "FB");
        assert_eq!(r.year, "2017");
    }

    #[test]
    fn missing_fields_become_dash() {
        let xml = r"<root><note>nothing useful</note></root>";
        let r = parse_manuscript("orphan/unknown.xml", xml);
        assert_eq!(r.title, "unknown");
        assert_eq!(r.authorship, MISSING);
        assert_eq!(r.year, MISSING);
    }

    #[test]
    fn completely_empty_xml() {
        let r = parse_manuscript("x/y/z.xml", "");
        assert_eq!(r.title, "z");
        assert_eq!(r.authorship, MISSING);
        assert_eq!(r.year, MISSING);
    }

    #[test]
    fn malformed_unclosed_tags_still_yield_sigla() {
        let xml = r#"<AOxml><AOHeader><docID>KUB 23.117<docID><meta>
        <creation-date date="2021-09-27T15:06:47"/>
        </meta>"#;
        let r = parse_manuscript("CTH 17_XML_HAnn/KUB 23.117.xml", xml);
        assert!(r.title.contains("CTH 17") || r.title.contains("KUB"));
        assert_eq!(r.year, MISSING);
    }

    #[test]
    fn cth_from_neu_attribute() {
        let xml = r#"<AOxml><AOHeader><docID>KBo 55.173</docID>
        <neu><cth editor="SM" date="2019-08-08" alt="CTH 500" neu="CTH 786"/></neu>
        </AOHeader></AOxml>"#;
        let r = parse_manuscript("other/KBo 55.173.xml", xml);
        assert_eq!(r.title, "KBo 55.173 · CTH 786");
        assert_eq!(r.authorship, MISSING);
        assert_eq!(r.year, MISSING);
    }

    #[test]
    fn full_name_editor() {
        let xml = r#"<AOxml><AOHeader><docID>ABoT 1.54</docID>
        <editor editor="James Burgin" date="2024-11-12T18:48:28.002Z"/>
        </AOHeader></AOxml>"#;
        let r = parse_manuscript("CTH 249_XML_PTAC/ABoT 1.54.xml", xml);
        assert_eq!(r.authorship, "James Burgin");
        assert_eq!(r.year, "2024");
        assert!(r.title.contains("CTH 249"));
    }

    #[test]
    fn tei_like_header() {
        let xml = r#"<?xml version="1.0"?>
        <TEI><teiHeader>
          <titleStmt><title>Bo 1234</title>
          <author date="2018">Elisabeth Rieken</author>
          <respStmt><name>Daniel Schwemer</name></respStmt>
          </titleStmt>
          <publicationStmt><date>2019</date></publicationStmt>
        </teiHeader></TEI>"#;
        let r = parse_manuscript("CTH 100_XML_X/Bo 1234.xml", xml);
        assert!(r.title.starts_with("Bo 1234"));
        assert_eq!(r.authorship, "Elisabeth Rieken");
        assert_eq!(r.year, "2018");
    }

    #[test]
    fn skips_auto_editor() {
        let xml = r#"<AOHeader><docID>X 1</docID>
        <author author="auto" date="2020-01-01"/>
        <editor editor="system" date="2022-01-01"/>
        <kor editor="SG" date="2021-05-05"/>
        </AOHeader>"#;
        let r = parse_manuscript("CTH 1_XML/X 1.xml", xml);
        assert_eq!(r.authorship, MISSING);
        assert_eq!(r.year, MISSING);
    }

    #[test]
    fn unicode_filename_and_sigla() {
        let xml = r#"<AOHeader><docID>İK 174-66</docID>
        <creation-date date="2023-07-26T16:24:53"/>
        </AOHeader>"#;
        let r = parse_manuscript("CTH 222_XML_TLH/İÇK 174-66.xml", xml);
        assert!(r.title.contains("İK 174-66"));
        assert!(r.title.contains("CTH 222"));
        assert_eq!(r.year, MISSING);
    }

    /// The newer TLH files name the person in `author=`, on an `<author>`
    /// element that has no text of its own. Reading only `editor=` left 549
    /// manuscripts of this shape with a dash where the document said
    /// "Daniel Schwemer".
    #[test]
    fn the_editor_may_be_named_in_an_author_attribute() {
        let xml = r#"<AOxml><AOHeader><docID>KBo 71.260</docID><meta>
        <creation-date date="2026-05-11"/>
        <author date="2026-05-11" author="Daniel Schwemer"/>
        </meta></AOHeader></AOxml>"#;
        let r = parse_manuscript("CTH 694_XML_TLH/KBo 71.260.xml", xml);
        assert_eq!(r.authorship, "Daniel Schwemer");
        assert_eq!(r.year, "2026", "the date beside the name, not another one");
    }

    #[test]
    fn an_author_outranks_transliteration_and_proofreading() {
        let xml = r#"<AOHeader><docID>CHDS 5.159</docID><meta>
        <creation-date date="2019-01-24T17:42:40.245892118"/>
        <annot editor="KR" date="2026-07-27"/>
        <author date="2023-11-10" author="Oğuz Soysal"/>
        <uebern editor="FB" date="2017-03-28" src="MZ"/>
        <kor editor="CS" date="2026-10-22"/>
        </meta></AOHeader>"#;
        let r = parse_manuscript("CTH 625_XML_HFR/CHDS 5.159.xml", xml);
        assert_eq!(r.authorship, "Oğuz Soysal");
        assert_eq!(r.year, "2023");
    }

    #[test]
    fn an_undated_author_keeps_the_year_blank() {
        let xml = r#"<AOHeader><docID>X</docID>
        <creation-date date="2016-04-15T16:55:36.58"/>
        <author/>
        <author date="20191" author="Oğuz Soysal"/>
        <author date="2020"/>
        <trlst editor="TS" date="2019-01-01"/>
        <kor editor="CS" date="2026-10-22"/>
        </AOHeader>"#;
        let r = parse_manuscript("CTH 1_XML/X.xml", xml);
        assert_eq!(r.authorship, "Oğuz Soysal");
        assert_eq!(r.year, MISSING);
    }

    /// `src=` sits beside `editor=` on `<uebern>` and says where the
    /// transliteration was taken over from — not who did it. Taking it would
    /// credit 27% of the corpus to publication sigla like `MZ`.
    #[test]
    fn the_source_of_a_takeover_is_not_its_editor() {
        let xml = r#"<AOHeader><docID>X</docID>
        <uebern editor="" date="2017-03-28" src="MZ"/>
        </AOHeader>"#;
        assert_eq!(parse_manuscript("CTH 1_XML/X.xml", xml).authorship, MISSING);
    }

    #[test]
    fn trlst_role_preferred_over_annot() {
        let xml = r#"<AOHeader><docID>KBo 29.170</docID>
        <annot editor="XX" date="2022-01-01"/>
        <trlst editor="TS" date="2016-11-24"/>
        </AOHeader>"#;
        let r = parse_manuscript("CTH 692_XML_HFR/KBo 29.170.xml", xml);
        assert_eq!(r.authorship, "TS");
        assert_eq!(r.year, "2016");
    }

    /// Regression: an unclosed `<AOHeader>` makes the header fallback cut the
    /// window at a fixed byte offset. When that offset lands inside a multi-byte
    /// character (cuneiform is 4 bytes), slicing must not panic.
    #[test]
    fn unclosed_header_with_cuneiform_at_cut_offset() {
        const OPEN: &str = "<AOHeader>";
        let mut xml = String::from(OPEN);
        xml.push_str(&"x".repeat(8192 - 2));
        xml.push_str(&"𒀀".repeat(64));
        assert!(!xml.is_char_boundary(OPEN.len() + 8192));

        let r = parse_manuscript("CTH 5_XML_HFR/broken.xml", &xml);
        assert_eq!(r.title, "broken · CTH 5");
    }

    #[test]
    fn large_body_does_not_break_header_parse() {
        let mut xml = String::from(SAMPLE_FULL);
        xml.push_str(&"x".repeat(500_000));
        let r = parse_manuscript("CTH 786_XML_HFR/KBo 17.86+.xml", &xml);
        assert_eq!(r.authorship, "FB");
        assert_eq!(r.year, "2017");
    }

    /// Cutting the windows and reading them are the same parse, whichever way
    /// it is entered. The split exists to be measured through, not to be a
    /// second behaviour.
    #[test]
    fn parsing_through_the_windows_gives_the_same_record() {
        for (path, xml) in [
            ("CTH 786_XML_HFR/KBo 17.86+.xml", SAMPLE_FULL),
            (
                "orphan/unknown.xml",
                "<root><note>nothing useful</note></root>",
            ),
            ("x/y/z.xml", ""),
        ] {
            assert_eq!(
                parse_manuscript(path, xml),
                parse_windows(path, Windows::of(xml)),
                "{path} parsed differently through the two entry points"
            );
        }
    }

    /// The windows are what the whole parse shares, so what they are is worth
    /// stating: a header block when the document has one, and the leading bytes
    /// either way.
    #[test]
    fn the_windows_are_the_header_block_and_the_leading_bytes() {
        let xml = "<AOxml><AOHeader><docID>KBo 1.1</docID></AOHeader><body>rest</body></AOxml>";
        let w = Windows::of(xml);
        assert_eq!(w.header, "<docID>KBo 1.1</docID>");
        assert_eq!(w.window, xml, "a short document is its own window");

        // No header block: the fallback is the leading bytes, and the window is
        // still the whole of a short document.
        let bare = "<root><note>nothing</note></root>";
        let w = Windows::of(bare);
        assert_eq!(w.header, bare);
        assert_eq!(w.window, bare);

        // A body past the read limit is not in the window at all.
        let long = format!(
            "<AOxml><AOHeader><docID>X</docID></AOHeader>{}",
            "y".repeat(HEADER_READ_LIMIT * 2)
        );
        let w = Windows::of(&long);
        assert!(w.window.len() <= HEADER_READ_LIMIT);
        assert_eq!(w.header, "<docID>X</docID>");
    }

    /// The inventory number is read in one walk now, and the order it prefers
    /// spellings in is the part a single walk could quietly have changed.
    ///
    /// `InvNr` outranks `inv` by name, not by position: an `inv` earlier in the
    /// document must still lose to an `InvNr` later in it. And a preferred
    /// element that says nothing hands the turn on rather than ending the
    /// search — which is why the two are tried in order rather than taken from
    /// whichever tag appeared first.
    #[test]
    fn the_inventory_number_prefers_its_spelling_over_its_position() {
        // `inv` comes first in the document; `InvNr` still wins.
        let ordered = r"<AOxml><AOHeader><docID>X</docID></AOHeader>
<body><inv>early</inv><InvNr>VAT 7479</InvNr></body></AOxml>";
        assert_eq!(parse_manuscript("CTH 1_XML/X.xml", ordered).inv, "VAT 7479");

        // An empty preferred element passes the turn to the next spelling.
        let empty_first = r"<AOxml><AOHeader><docID>X</docID></AOHeader>
<body><InvNr>   </InvNr><inv>Bo 1234</inv></body></AOxml>";
        assert_eq!(
            parse_manuscript("CTH 1_XML/X.xml", empty_first).inv,
            "Bo 1234"
        );

        // Only the first element of a spelling is consulted, as before.
        let repeated = r"<AOxml><AOHeader><docID>X</docID></AOHeader>
<body><InvNr>first</InvNr><InvNr>second</InvNr></body></AOxml>";
        assert_eq!(parse_manuscript("CTH 1_XML/X.xml", repeated).inv, "first");

        // The spelling is matched without regard to case, which is why `invNr`
        // is no longer searched for separately.
        let cased = r"<AOxml><AOHeader><docID>X</docID><invNR>Bo 99</invNR></AOHeader></AOxml>";
        assert_eq!(parse_manuscript("CTH 1_XML/X.xml", cased).inv, "Bo 99");
    }
}
