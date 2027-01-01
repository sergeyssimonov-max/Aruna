//! XML prologue normalisation for package export (`docs/XML-CONTRACT.md` §3.2).
//!
//! The exporter calls [`verify::compare`] before writing each document.
//! The two passes share the permitted changes and scan the prologue independently.

use super::verify::{self, DECLARATION};
use crate::xml_scan::find_exact;

/// Write a canonical UTF-8 declaration, dropping any leading BOM, original
/// declaration and `xml-stylesheet` instructions from the prologue.
///
/// Keep other leading processing instructions in order, each followed by a
/// newline. Copy everything after this run of instructions and XML whitespace
/// byte for byte, including text under `xml:space="preserve"`.
pub fn normalize_document(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 40);
    normalize_into(bytes, &mut out);
    out
}

/// Append the result of [`normalize_document`] to `out`. The caller clears the
/// buffer between manuscripts to reuse its allocation.
pub fn normalize_into(bytes: &[u8], out: &mut Vec<u8>) {
    let mut body = bytes;
    if let Some(rest) = body.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        body = rest;
    }

    out.reserve(bytes.len() + DECLARATION.len());
    out.extend_from_slice(DECLARATION);

    // Leading processing instructions and whitespace are what this walks; the
    // first thing that is neither ends the prologue and is copied untouched.
    let mut i = leading_whitespace(body);
    loop {
        let rest = &body[i..];
        let Some(end) = processing_instruction_end(rest) else {
            break;
        };
        let pi = &rest[..end];
        if !is_dropped_instruction(pi) {
            out.extend_from_slice(pi);
            out.push(b'\n');
        }
        i += end;
        i += leading_whitespace(&body[i..]);
    }

    out.extend_from_slice(&body[i..]);
}

/// How many leading bytes are XML whitespace.
fn leading_whitespace(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        .unwrap_or(bytes.len())
}

/// The length of a processing instruction at the start of `bytes`, if there is one.
fn processing_instruction_end(bytes: &[u8]) -> Option<usize> {
    if !bytes.starts_with(b"<?") {
        return None;
    }
    let close = find_exact(bytes, b"?>")?;
    Some(close + 2)
}

/// Match only the instruction target against the shared permit list.
fn is_dropped_instruction(pi: &[u8]) -> bool {
    let target = pi
        .get(2..)
        .map(|rest| {
            let end = rest
                .iter()
                .position(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'?'))
                .unwrap_or(rest.len());
            &rest[..end]
        })
        .unwrap_or(b"");
    verify::is_dropped(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stylesheet_instruction_goes_and_a_declaration_arrives() {
        let source = br#"<?xml-stylesheet href="HPMxml.css" type="text/css"?><AOxml><a/></AOxml>"#;
        let out = normalize_document(source);
        let text = String::from_utf8(out).expect("utf-8");

        assert!(text.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
        assert!(
            !text.contains("xml-stylesheet"),
            "the dangling reference survived"
        );
        assert!(
            text.contains("<AOxml><a/></AOxml>"),
            "the document itself was altered"
        );
    }

    #[test]
    fn a_document_that_already_declares_itself_is_not_declared_twice() {
        let source = b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<AOxml/>";
        let text = String::from_utf8(normalize_document(source)).expect("utf-8");
        assert_eq!(text.matches("<?xml version").count(), 1);
        assert!(text.ends_with("<AOxml/>"));
    }

    /// Instructions that are neither of the two named ones belong to the
    /// document and stay in it.
    #[test]
    fn an_unfamiliar_instruction_is_left_alone() {
        let source = b"<?some-tool note=\"keep me\"?><AOxml/>";
        let text = String::from_utf8(normalize_document(source)).expect("utf-8");
        assert!(text.contains("<?some-tool note=\"keep me\"?>"));
    }

    /// The body is scholarly text under `xml:space="preserve"`; the normaliser
    /// must not touch a byte of it.
    #[test]
    fn the_markup_after_the_prologue_is_untouched() {
        let body = "<AOxml xml:space=\"preserve\"><w>  a  </w>\n<w>𒀀</w></AOxml>";
        let source = format!("<?xml-stylesheet href=\"x.css\"?>{body}");
        let text = String::from_utf8(normalize_document(source.as_bytes())).expect("utf-8");
        assert!(text.ends_with(body), "the body changed: {text:?}");
    }

    #[test]
    fn a_byte_order_mark_does_not_end_up_inside_the_declaration() {
        let mut source = vec![0xEF, 0xBB, 0xBF];
        source.extend_from_slice(b"<AOxml/>");
        let out = normalize_document(&source);
        assert!(out.starts_with(b"<?xml version"));
        assert!(!out.windows(3).any(|w| w == [0xEF, 0xBB, 0xBF]));
    }
}
