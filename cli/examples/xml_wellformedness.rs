//! Диагностика отказов при разборе нормализованного XML (§ 4.13 спецификации).
//!
//! ```text
//! cargo run --release --locked -p aruna --example xml_wellformedness -- /path/to.zip
//! ```
//!
//! Для каждого класса ошибок показываем место, контекст и принадлежность к
//! body. Исправление внутри body могло бы исказить транслитерацию. Диагностика
//! не исправляет исходники, не раскрывает сущности, DTD и XInclude.
//!
//! quick-xml и xmllint по-разному учитывают ошибки в значениях атрибутов.
//! Сравниваем показания каждого инструмента только с его собственным эталоном
//! для того же ZIP. Историю измерений см. в docs/XML-CONTRACT.md, § 2.

use aruna::export::{normalize_into, MAX_DOCUMENT};
use aruna::parse::{entry_name, is_manuscript_xml, looks_like_manuscript, HEADER_READ_LIMIT};
use quick_xml::errors::{Error, IllFormedError, SyntaxError};
use quick_xml::events::attributes::AttrError;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;

struct Reference {
    edition: &'static str,
    documents: usize,
    quick_xml: usize,
    xmllint: usize,
}

fn reference(md5: &str) -> Option<Reference> {
    match md5 {
        aruna::download::ZENODO_ZIP_MD5 => Some(Reference {
            edition: "Beta 0.3",
            documents: 23_936,
            quick_xml: 206,
            xmllint: 210,
        }),
        "a31a1ac9808ac77432466a910ed85969" => Some(Reference {
            edition: "Beta 0.4",
            documents: 24_130,
            quick_xml: 11,
            xmllint: 13,
        }),
        _ => None,
    }
}

/// One refusal: where it happened and what the bytes look like there.
struct Failure {
    document: String,
    class: &'static str,
    detail: String,
    line: usize,
    column: usize,
    /// Elements open at the point of failure, outermost first.
    path: Vec<String>,
    fragment: String,
}

impl Failure {
    /// Whether the failure is inside the transliteration rather than the header.
    ///
    /// `AOxml` holds `AOHeader` and `body`; everything a reader of the edition
    /// would call content is under the second. A repair in the header rewrites
    /// bookkeeping, a repair under `body` rewrites the text.
    fn in_content(&self) -> bool {
        self.path.iter().any(|name| name == "body")
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let zip = archive().ok_or("pass a ZIP path or set ARUNA_ZIP")?;
    let before = aruna::md5::md5_file(&zip)?;
    let file = std::fs::File::open(&zip)?;
    let mut corpus = zip::ZipArchive::new(std::io::BufReader::new(file))?;
    if corpus.len() > aruna::archive::MAX_ENTRIES {
        return Err("too many ZIP entries".into());
    }
    let mut documents = 0usize;
    let mut failures = Vec::new();
    let mut source = Vec::new();
    let mut normalised = Vec::new();
    for i in 0..corpus.len() {
        let entry = corpus
            .by_index(i)
            .map_err(|err| format!("entry {i}: {err}"))?;
        let name = entry_name(entry.name_raw(), || entry.name())
            .map_err(|err| format!("entry {i}: {err}"))?;
        if !is_manuscript_xml(&name) {
            continue;
        }
        let name = name.into_owned();
        source.clear();
        entry
            .take(MAX_DOCUMENT + 1)
            .read_to_end(&mut source)
            .map_err(|err| format!("{name}: {err}"))?;
        if source.len() as u64 > MAX_DOCUMENT {
            return Err(format!("{name}: exceeds {MAX_DOCUMENT} bytes").into());
        }
        let head = String::from_utf8_lossy(&source[..source.len().min(HEADER_READ_LIMIT)]);
        if !looks_like_manuscript(&head) {
            continue;
        }
        normalised.clear();
        normalize_into(&source, &mut normalised);
        documents += 1;
        classify(&name, &normalised, &mut failures);
    }

    if aruna::md5::md5_file(&zip)? != before {
        return Err("ZIP changed during inspection".into());
    }
    if documents == 0 {
        return Err("no manuscripts in ZIP".into());
    }
    let expected = reference(&before);
    let refused = report(&zip, documents, &failures, &before, expected.as_ref());
    if let Some(r) = expected {
        if (documents, refused) != (r.documents, r.quick_xml) {
            return Err(format!(
                "{}: unexpected document or quick-xml refusal count",
                r.edition
            )
            .into());
        }
    }
    Ok(())
}

/// Run the parser over one document, recording every refusal it produces.
///
/// Two kinds of refusal, and the difference matters for what can be counted.
/// A reader-level error ends the document: the parser's state is no longer
/// trustworthy and everything after it would be invented. An attribute error
/// does not — `Attributes` is a lazy iterator sitting on top of a tag the
/// reader has already read whole, so the scan continues and a document can
/// yield many. Both are recorded; the summary counts documents, not refusals.
fn classify(document: &str, bytes: &[u8], out: &mut Vec<Failure>) {
    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut path: Vec<String> = Vec::new();

    loop {
        let start = reader.buffer_position() as usize;
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) => return,
            Ok(event) => {
                if let Event::Start(ref tag) | Event::Empty(ref tag) = event {
                    for attribute in tag.attributes() {
                        if let Err(err) = attribute {
                            let (class, offset) = attr_class(&err);
                            out.push(failure(
                                document,
                                class,
                                err.to_string(),
                                bytes,
                                // `AttrError` counts from the first byte after
                                // `<`, so the tag's own offset plus one puts the
                                // column on the defect rather than on the tag.
                                start + 1 + offset,
                                &path,
                            ));
                        }
                    }
                }
                match event {
                    Event::Start(tag) => {
                        path.push(tag.name().into_inner().to_owned());
                    }
                    Event::End(_) => {
                        path.pop();
                    }
                    _ => {}
                }
            }
            Err(err) => {
                let at = reader.error_position() as usize;
                out.push(failure(
                    document,
                    error_class(&err),
                    err.to_string(),
                    bytes,
                    at,
                    &path,
                ));
                return;
            }
        }
    }
}

/// The class of a reader-level refusal.
///
/// Matched variant by variant on purpose. Formatting the error and cutting the
/// payload off the front would group by message text, which changes with the
/// crate version and with the document's own names.
fn error_class(err: &Error) -> &'static str {
    match err {
        Error::Syntax(SyntaxError::UnclosedTag) => "tag not closed before end of input",
        Error::Syntax(SyntaxError::UnclosedComment) => "comment not closed",
        Error::Syntax(SyntaxError::UnclosedCData) => "CDATA not closed",
        Error::Syntax(SyntaxError::UnclosedXmlDecl) => "declaration not closed",
        Error::Syntax(SyntaxError::UnclosedDoctype) => "doctype not closed",
        Error::Syntax(SyntaxError::InvalidBangMarkup) => "malformed <! markup",
        Error::Syntax(_) => "other syntax error",
        Error::IllFormed(IllFormedError::MismatchedEndTag { .. }) => {
            "end tag closes another element"
        }
        Error::IllFormed(IllFormedError::UnmatchedEndTag(_)) => "end tag with nothing open",
        Error::IllFormed(IllFormedError::MissingEndTag(_)) => "element never closed",
        Error::IllFormed(IllFormedError::DoubleHyphenInComment) => "double hyphen inside comment",
        Error::IllFormed(IllFormedError::MissingDeclVersion(_)) => "declaration without version",
        Error::IllFormed(_) => "other ill-formed document",
        Error::Encoding(_) => "encoding refused",
        Error::Io(_) => "read error",
        _ => "other",
    }
}

/// The class of an attribute-level refusal, and where inside the tag it is.
fn attr_class(err: &AttrError) -> (&'static str, usize) {
    match err {
        AttrError::ExpectedName(at) => ("attribute without a name", *at),
        AttrError::ExpectedEq(at) => ("attribute name not followed by =", *at),
        AttrError::ExpectedValue(at) => ("attribute without a value", *at),
        AttrError::ExpectedQuote(at, _) => ("attribute value not quoted", *at),
        AttrError::UnquotedValue(at) => ("attribute value unquoted", *at),
        AttrError::Duplicated(at, _) => ("attribute given twice", *at),
    }
}

fn failure(
    document: &str,
    class: &'static str,
    detail: String,
    bytes: &[u8],
    at: usize,
    path: &[String],
) -> Failure {
    let (line, column) = position(bytes, at);
    Failure {
        document: document.to_string(),
        class,
        detail,
        line,
        column,
        path: path.to_vec(),
        fragment: fragment(bytes, at),
    }
}

/// Line and column of a byte offset, counted in one pass.
///
/// Columns are counted in characters rather than bytes: the corpus is dense
/// with cuneiform, and a byte column would be three or four times the number a
/// person opening the file in an editor sees.
fn position(bytes: &[u8], at: usize) -> (usize, usize) {
    let at = at.min(bytes.len());
    let line = 1 + memchr::memchr_iter(b'\n', &bytes[..at]).count();
    let start = memchr::memrchr(b'\n', &bytes[..at]).map_or(0, |i| i + 1);
    let column = 1 + String::from_utf8_lossy(&bytes[start..at]).chars().count();
    (line, column)
}

/// The bytes around a refusal, on one line and safe to print.
fn fragment(bytes: &[u8], at: usize) -> String {
    const BEFORE: usize = 45;
    const AFTER: usize = 55;
    let at = at.min(bytes.len());
    let from = at.saturating_sub(BEFORE);
    let to = (at + AFTER).min(bytes.len());
    let mut out = String::new();
    if from > 0 {
        out.push('…');
    }
    for ch in String::from_utf8_lossy(&bytes[from..to]).chars() {
        match ch {
            '\n' | '\r' | '\t' => out.push(' '),
            ch if (ch as u32) < 0x20 => out.push('·'),
            ch => out.push(ch),
        }
    }
    if to < bytes.len() {
        out.push('…');
    }
    out
}

fn report(
    zip: &std::path::Path,
    documents: usize,
    failures: &[Failure],
    before: &str,
    expected: Option<&Reference>,
) -> usize {
    // Documents per class, and documents overall: a document with an attribute
    // error and a tag mismatch is one document in each of two classes and one
    // document in the total, which is why both are counted over names.
    let mut by_class: BTreeMap<&'static str, Vec<&Failure>> = BTreeMap::new();
    for failure in failures {
        by_class.entry(failure.class).or_default().push(failure);
    }
    let refused: std::collections::BTreeSet<&str> =
        failures.iter().map(|f| f.document.as_str()).collect();
    let in_content: std::collections::BTreeSet<&str> = failures
        .iter()
        .filter(|f| f.in_content())
        .map(|f| f.document.as_str())
        .collect();

    println!();
    println!("archive:            {}", zip.display());
    println!("documents parsed:   {documents}");
    println!("documents refused:  {}", refused.len());
    if let Some(r) = expected {
        println!(
            "{} reference: {} documents, {} refused by quick-xml",
            r.edition, r.documents, r.quick_xml
        );
        println!("xmllint (independent historical count): {}", r.xmllint);
    } else {
        println!("no reference for this source digest");
    }
    println!("refusals in total:  {}", failures.len());
    println!("classes:            {}", by_class.len());
    println!(
        "refused inside body:{:>4}   ← a silent repair here changes the transliteration",
        in_content.len()
    );
    println!();

    // The first refusal in a document is the one worth counting. Everything
    // after it is the parser walking through wreckage: an attribute value whose
    // quote never closes swallows the next few hundred bytes, and every tag
    // inside them is reported again. 3 763 refusals in one class come from far
    // fewer defects, and a repair rule has to be written against the first.
    let mut first: Vec<&Failure> = Vec::new();
    {
        let mut seen: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
        for failure in failures {
            if seen.insert(failure.document.as_str()) {
                first.push(failure);
            }
        }
    }
    let mut roots: BTreeMap<&'static str, Vec<&Failure>> = BTreeMap::new();
    for failure in &first {
        roots.entry(failure.class).or_default().push(failure);
    }

    println!("=== root causes: the first refusal in each document ===");
    println!();
    for (class, group) in &roots {
        println!("{:<38} {:>4} documents", class, group.len());
    }
    println!();
    for (class, group) in &roots {
        println!("--- {class} ---");
        for example in group.iter().take(4) {
            println!("    {}", example.document);
            println!(
                "      line {}, column {}, inside <{}>",
                example.line,
                example.column,
                example.path.last().map_or("\u{2014}", String::as_str)
            );
            println!("      {}", example.detail);
            println!("      {}", example.fragment);
        }
        println!();
    }

    println!("=== classes, by documents ===");
    println!();
    for (class, group) in &by_class {
        let names: std::collections::BTreeSet<&str> =
            group.iter().map(|f| f.document.as_str()).collect();
        let content = group.iter().filter(|f| f.in_content()).count();
        println!(
            "{:<38} {:>4} documents, {:>4} refusals, {} inside body",
            class,
            names.len(),
            group.len(),
            content
        );
        for example in group.iter().take(3) {
            println!("    {}", example.document);
            println!(
                "      line {}, column {}, inside <{}>",
                example.line,
                example.column,
                example.path.last().map_or("—", String::as_str)
            );
            println!("      {}", example.detail);
            println!("      {}", example.fragment);
        }
        println!();
    }

    println!("=== every refusal, class then document ===");
    println!();
    for (class, group) in &by_class {
        for failure in group {
            println!(
                "{class}\t{}\t{}:{}\t{}\t{}",
                failure.document,
                failure.line,
                failure.column,
                if failure.in_content() {
                    "body"
                } else {
                    "header"
                },
                failure.fragment
            );
        }
    }
    println!();

    println!("source digest:      {before} (unchanged)");
    refused.len()
}

/// The archive, wherever this run keeps it.
///
/// An explicit argument wins, because that is how every other example in this
/// crate is invoked. Then `ARUNA_ZIP` and `ARUNA_FIXTURE_ZIP`, the pair the
/// binary and the test suite honour — the second is what CI sets, since there
/// the 71 MiB download lives outside the checkout. Then the fixture. No path is
/// written into the code.
fn archive() -> Option<PathBuf> {
    if let Some(given) = std::env::args_os().nth(1) {
        return Some(PathBuf::from(given));
    }
    for name in ["ARUNA_ZIP", "ARUNA_FIXTURE_ZIP"] {
        if let Some(named) = std::env::var_os(name) {
            return Some(PathBuf::from(named));
        }
    }
    let default = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/TLHbasisONLINE25_1_ZENODO_Beta_03.zip");
    default.is_file().then_some(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_belong_to_the_archived_edition_not_the_filename() {
        for (record, expected) in [
            (
                include_str!("../resources/editions/20328284.json"),
                ("Beta 0.3", 23_936, 206, 210),
            ),
            (
                include_str!("../resources/editions/24373727.json"),
                ("Beta 0.4", 24_130, 11, 13),
            ),
        ] {
            let metadata: serde_json::Value = serde_json::from_str(record).unwrap();
            let checksum = metadata["files"][0]["checksum"].as_str().unwrap();
            let r = reference(checksum.strip_prefix("md5:").unwrap()).unwrap();
            assert_eq!((r.edition, r.documents, r.quick_xml, r.xmllint), expected);
        }
        assert!(reference("00000000000000000000000000000000").is_none());
    }
}
