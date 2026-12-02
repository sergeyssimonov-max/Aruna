//! Markup as one stream of events, for the body of a document and for the
//! markup the corpus carries as text: a note's `c` and a line's `cu`
//! (`XML-CONTRACT.md` §4, "What a page shows"). The rules of display read the
//! stream and nothing else, so a tag shows the same in the body and in a note.
//!
//! The text of an attribute is read by the parser of the documents, as a
//! fragment inside a root that binds the two prefixes the corpus writes. A
//! fragment that parser will not read – crossed tags, a tag cut short – goes
//! to a lenient reader: a tag is `<`, a name, anything but `<` up to an unquoted `>`;
//! both readers skip complete comments and processing instructions and keep the surrounding text.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::document::{Document, Element, Kind};

/// The names of the markup the corpus writes in its notes and `cu`, which it
/// also writes between `〈` and `〉` (U+2329, U+232A): 84 in the notes and 4
/// in `cu` as measured on TLHdig Beta 0.3, 4 more the owner added on
/// 2026-10-27, and `ras_x` and `SP_f_AO_3a_CORR` from Beta 0.4.
/// Other names between those brackets remain text, as in the emendation
/// `ku-〈e〉-da`.
pub const VOCABULARY: [&str; 92] = [
    "AO-LIT",
    "AO:LIT",
    "AO:Lit",
    "AO:SIGN",
    "Akk",
    "AkkGRAM",
    "Hit",
    "Hittite",
    "LIT",
    "Numeral",
    "P_f_",
    "P_f_AO_3a_Exemplar",
    "P_f_AO_3a_Fußnote",
    "P_f_AO_3a_Textline-Akk",
    "P_f_AO_3a_Textline-Hit",
    "P_f_Endnote",
    "P_f_Footnote",
    "P_f_Footnote_20_Text",
    "P_f_Standard",
    "P_f_Text_20_body",
    "P_f_sdfootnote",
    "Pal",
    "SP___AO_3a_--italic",
    "SP_f_AO_3a_--index",
    "SP_f_AO_3a_--italic",
    "SP_f_AO_3a_--subscr",
    "SP_f_AO_3a_--superscr",
    "SP_f_AO_3a_-Hittite",
    "SP_f_AO_3a_-LIT",
    "SP_f_AO_3a_-LineNrExpl",
    "SP_f_AO_3a_-Text-Gap",
    "SP_f_AO_3a_AkkGRAM",
    "SP_f_AO_3a_Akkadian",
    "SP_f_AO_3a_Akkgram",
    "SP_f_AO_3a_CORR",
    "SP_f_AO_3a_Det",
    "SP_f_AO_3a_Determ",
    "SP_f_AO_3a_DocSigl",
    "SP_f_AO_3a_Hattian",
    "SP_f_AO_3a_Hittite",
    "SP_f_AO_3a_Hurrian",
    "SP_f_AO_3a_InvNr",
    "SP_f_AO_3a_LIT",
    "SP_f_AO_3a_Luwian",
    "SP_f_AO_3a_MaterLect",
    "SP_f_AO_3a_Numeral",
    "SP_f_AO_3a_Palaic",
    "SP_f_AO_3a_SIGN",
    "SP_f_AO_3a_SumGRAM",
    "SP_f_AO_3a_Sumerian",
    "SP_f_AO_3a_Sumgram",
    "SP_f_AO_3a_TabSep",
    "SP_f_AO_3a_TxtPubl",
    "SP_f_AO_3a_corr",
    "SP_f_AO_3a_editor",
    "SP_f_AO_3a_italic",
    "SP_f_AO_3a_numeral",
    "SP_f_AO_3a_sGr",
    "SP_f_AO_3a_subscr",
    "SP_f_AO_3a_sumGRAM",
    "SP_f_AO_3a_Ḫittite",
    "SP_f_AOxx_3a_Notizen",
    "SP_f_Default_20_Paragraph_20_Font",
    "SP_f_Endnote_20_Symbol",
    "SP_f_Footnote_20_Symbol",
    "Sum",
    "aGr",
    "c",
    "corr",
    "d",
    "del_fin",
    "del_in",
    "hit",
    "laes_fin",
    "laes_in",
    "lit",
    "materlect",
    "num",
    "ras_X",
    "ras_fin",
    "ras_in",
    "ras_x",
    "sG",
    "sGr",
    "space",
    "subscr",
    "text:a",
    "text:change",
    "text:tab",
    "w",
    "wsep",
    "wsepc=\"\u{12039}\"",
];

/// A start tag: the name as written, the attributes by local name, and the
/// text of an element whose one child is a text node.
#[derive(Clone, Debug, PartialEq)]
pub struct Tag<'a> {
    pub prefix: Option<Cow<'a, str>>,
    pub local: Cow<'a, str>,
    pub attributes: Vec<(Cow<'a, str>, Cow<'a, str>)>,
    pub sole_text: Option<Cow<'a, str>>,
}

impl Tag<'_> {
    /// The value of the attribute of this local name.
    pub fn attribute(&self, local: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(k, _)| k == local)
            .map(|(_, v)| v.as_ref())
    }

    fn into_fragment_tag(self) -> Tag<'static> {
        Tag {
            prefix: self.prefix.map(|p| Cow::Owned(p.into_owned())),
            local: Cow::Owned(self.local.into_owned()),
            attributes: self
                .attributes
                .into_iter()
                // The lenient reader also takes the final name in e.g. `!!c="…"`.
                .map(|(key, value)| {
                    (
                        Cow::Owned(name_at_end(&key).to_owned()),
                        Cow::Owned(value.into_owned()),
                    )
                })
                .collect(),
            sole_text: self.sole_text.map(|t| Cow::Owned(t.into_owned())),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event<'a> {
    Start(Tag<'a>),
    /// The end of an element, by its local name.
    End(Cow<'a, str>),
    Text(Cow<'a, str>),
}

impl Event<'_> {
    fn into_fragment_event(self) -> Event<'static> {
        match self {
            Event::Start(t) => Event::Start(t.into_fragment_tag()),
            Event::End(n) => Event::End(Cow::Owned(n.into_owned())),
            Event::Text(t) => Event::Text(Cow::Owned(t.into_owned())),
        }
    }
}

fn tag<'d>(e: &'d Element<'_>, sole_text: Option<&'d str>) -> Tag<'d> {
    Tag {
        prefix: e.name.prefix.as_deref().map(Cow::Borrowed),
        local: Cow::Borrowed(&e.name.local),
        attributes: e
            .attributes
            .iter()
            .map(|a| (Cow::Borrowed(&*a.name.local), Cow::Borrowed(&*a.value)))
            .collect(),
        sole_text: sole_text.map(Cow::Borrowed),
    }
}

/// The events of a document, in document order. Comments and processing
/// instructions are not shown (owner's decision of 2026-09-30) and give none.
pub fn events<'d>(doc: &'d Document<'_>) -> Vec<Event<'d>> {
    let nodes = doc.nodes();
    let mut out = Vec::with_capacity(nodes.len() * 2);
    // Open elements: where each subtree ends, and the element.
    let mut open: Vec<(usize, &'d Element<'_>)> = Vec::new();
    for (i, node) in nodes.iter().enumerate() {
        while let Some((_, e)) = open.pop_if(|(end, _)| *end <= i) {
            out.push(Event::End(Cow::Borrowed(&*e.name.local)));
        }
        match &node.kind {
            Kind::Element(e) => {
                let sole_text = match nodes.get(i + 1) {
                    Some(next) if node.end == i + 2 => match &next.kind {
                        Kind::Text(t) => Some(&**t),
                        _ => None,
                    },
                    _ => None,
                };
                out.push(Event::Start(tag(e, sole_text)));
                open.push((node.end, e));
            }
            Kind::Text(t) => out.push(Event::Text(Cow::Borrowed(t))),
            Kind::Comment(_) | Kind::Instruction { .. } => {}
        }
    }
    while let Some((_, e)) = open.pop() {
        out.push(Event::End(Cow::Borrowed(&*e.name.local)));
    }
    out
}

/// The root a fragment is read inside: it binds `AO:` and `text:`.
const OPEN: &str = "<r xmlns:AO=\"http://hethiter.net/ns/AO/1.0\" \
                    xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\">";

/// The events of markup carried as text (a note's `c`, a line's `cu`), its
/// entities already resolved once by the model. Both readers take the same
/// normalized fragment, including literal CDATA and escaped vocabulary tags.
pub fn fragment(s: &str) -> Vec<Event<'static>> {
    if !s.contains(['<', '&', '\u{2329}']) {
        return vec![Event::Text(Cow::Owned(s.to_string()))];
    }
    let s = normalize_fragment(s);
    let wrapped = format!("{OPEN}{s}</r>");
    let Ok(doc) = Document::read(wrapped.as_bytes()) else {
        return lenient(&s);
    };
    let mut events = events(&doc).into_iter();
    // Leave out the synthetic root's start and end.
    events.next();
    events.next_back();
    events.map(Event::into_fragment_event).collect()
}

/// Normalize only the corpus's tag spellings in character data, before the
/// document model joins ordinary text and CDATA into a single text node.
fn normalize_fragment(s: &str) -> Cow<'_, str> {
    if !s.contains('〈') && !s.contains("&lt;") && !s.contains("&#") && !s.contains("<![CDATA[") {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some((at, marker)) = rest.match_indices(['<', '〈', '&']).next() {
        let (text, token) = rest.split_at(at);
        out.push_str(text);
        // A reader appends output only after it recognizes a complete token.
        let tail = match marker {
            "<" => copy_xml_token(token, &mut out),
            "〈" => copy_angle_tag(token, &mut out),
            _ => copy_escaped_tag(token, &mut out),
        };
        if let Some(tail) = tail {
            rest = tail;
        } else {
            out.push_str(marker);
            rest = &token[marker.len()..];
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Skip over real XML tokens, including quoted attributes. Express CDATA as
/// escaped XML text so that both the strict and lenient readers keep it literal.
fn copy_xml_token<'a>(s: &'a str, out: &mut String) -> Option<&'a str> {
    use quick_xml::events::Event as Xml;

    let mut reader = quick_xml::Reader::from_str(s);
    reader.config_mut().allow_unmatched_ends = true;
    let event = reader.read_event().ok()?;
    let (token, tail) = s.split_at(reader.buffer_position() as usize);
    match event {
        Xml::CData(data) => out.push_str(&quick_xml::escape::partial_escape(data.xml10_content())),
        Xml::Start(_) | Xml::Empty(_) | Xml::End(_) if !token[1..].contains('<') => {
            out.push_str(token)
        }
        Xml::Comment(_) | Xml::PI(_) => out.push_str(token),
        _ => return None,
    }
    Some(tail)
}

/// Between editorial angles only known corpus names become markup.
fn copy_angle_tag<'a>(s: &'a str, out: &mut String) -> Option<&'a str> {
    let after = s.strip_prefix('〈')?;
    let end = after.find(['〈', '〉'])?;
    let tail = after[end..].strip_prefix('〉')?;
    let tag = &after[..end];
    if !is_vocabulary_tag(tag) {
        return None;
    }
    out.push('<');
    out.push_str(tag);
    out.push('>');
    Some(tail)
}

/// Read exactly one layer of references around a bare vocabulary tag. Do not
/// decode its neighbours, unknown names, attributes or a further escaped layer.
fn copy_escaped_tag<'a>(s: &'a str, out: &mut String) -> Option<&'a str> {
    let ('<', mut rest) = reference(s)? else {
        return None;
    };
    let mut tag = String::from("<");
    loop {
        let mut chars = rest.chars();
        let raw = chars.next()?;
        let (ch, tail) = if raw == '&' {
            reference(rest)?
        } else {
            (raw, chars.as_str())
        };
        match ch {
            '>' => {
                let inner = &tag[1..];
                let name = inner
                    .strip_prefix('/')
                    .or_else(|| inner.strip_suffix('/'))
                    .unwrap_or(inner);
                if !VOCABULARY.contains(&name) {
                    return None;
                }
                tag.push('>');
                out.push_str(&tag);
                return Some(tail);
            }
            '/' => tag.push('/'),
            ch if is_name_char(ch) => tag.push(ch),
            _ => return None,
        }
        rest = tail;
    }
}

/// Whether what stands between the brackets is a tag of the vocabulary:
/// `/`?, then a name of it up to whitespace or `/`, then anything.
fn is_vocabulary_tag(inner: &str) -> bool {
    let inner = inner.strip_prefix('/').unwrap_or(inner);
    let name_end = inner
        .find(|c: char| c.is_whitespace() || c == '/')
        .unwrap_or(inner.len());
    VOCABULARY.contains(&&inner[..name_end])
}

/// The lenient reader: `<`, `/`?, a name (a letter or `_`, then anything but
/// whitespace, `/`, `<`, `>`, `=`, `"`), anything but `<` up to an unquoted `>` is a tag;
/// `/` before the `>` closes it at once. Complete comments and processing
/// instructions are omitted. Text spans have their references resolved separately.
pub fn lenient(s: &str) -> Vec<Event<'static>> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut open_boundaries = BTreeMap::new();
    let mut rest = s;
    while let Some(at) = rest.find('<') {
        text.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let tag = lenient_tag(after, &mut open_boundaries);
        rest = if let Some((len, _, _)) = &tag {
            &after[*len..]
        } else if let Some(tail) = after_editorial_markup(after) {
            tail
        } else {
            text.push('<');
            rest = after;
            continue;
        };

        // Resolve each text span separately, including on either side of a comment.
        if !text.is_empty() {
            out.push(Event::Text(Cow::Owned(unescape(&text))));
            text.clear();
        }
        if let Some((_, event, closed)) = tag {
            let end = match &event {
                Event::Start(t) if closed => Some(Event::End(t.local.clone())),
                _ => None,
            };
            out.push(event);
            out.extend(end);
        }
    }
    text.push_str(rest);
    if !text.is_empty() {
        out.push(Event::Text(Cow::Owned(unescape(&text))));
    }
    out
}

/// The document reader omits complete comments and processing instructions.
fn after_editorial_markup(after_lt: &str) -> Option<&str> {
    if let Some(comment) = after_lt.strip_prefix("!--") {
        return comment.split_once("-->").map(|(_, tail)| tail);
    }
    after_lt
        .strip_prefix('?')?
        .split_once("?>")
        .map(|(_, tail)| tail)
}

/// A tag at the head of `s` (after its `<`): its length up to and with the
/// `>`, its event, and whether it closes itself.
fn lenient_tag<'a>(
    s: &'a str,
    open_boundaries: &mut BTreeMap<&'a str, usize>,
) -> Option<(usize, Event<'static>, bool)> {
    let close = s.starts_with('/');
    let body = if close { &s[1..] } else { s };
    if !body.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        return None;
    }
    let end = lenient_tag_end(body)?;
    let inner = &body[..end];
    // The name runs to whitespace or `/`, as the parser of the documents
    // reads it: `<wsepc="𒀹"/>` is named `wsepc="𒀹"` by both.
    let name_end = inner
        .find(|c: char| c.is_whitespace() || c == '/')
        .unwrap_or(inner.len());
    let qualified = &inner[..name_end];
    let closed = inner.ends_with('/');
    let boundary = if !closed && (!close || inner[name_end..].trim().is_empty()) {
        unmatched_boundary(qualified, close, open_boundaries)
    } else {
        None
    };
    let event_name = boundary.unwrap_or(qualified);
    let (prefix, local) = match event_name.split_once(':') {
        Some((p, l)) => (Some(Cow::Owned(p.to_string())), l),
        None => (None, event_name),
    };
    let len = usize::from(close) + end + 1;
    let event = if close && boundary.is_none() {
        Event::End(Cow::Owned(local.to_string()))
    } else {
        Event::Start(Tag {
            prefix,
            local: Cow::Owned(local.to_string()),
            attributes: lenient_attributes(&inner[name_end..]),
            sole_text: None,
        })
    };
    Some((len, event, (closed && !close) || boundary.is_some()))
}

/// Some Beta 0.4 notes use a bare end tag in place of an empty damage mark.
/// Match starts by their exact name first, even when enclosing wrappers cross.
fn unmatched_boundary<'a>(
    name: &'a str,
    closing: bool,
    open: &mut BTreeMap<&'a str, usize>,
) -> Option<&'a str> {
    let mark = match name {
        "del_in" | "del_fin" | "laes_in" | "laes_fin" => name,
        // KUB 16.55 gives the same boundary as del_fin in its parallel reading.
        "de_fin" => "del_fin",
        _ => return None,
    };
    let depth = open.entry(name).or_default();
    if !closing {
        *depth += 1;
    } else if *depth > 0 {
        *depth -= 1;
    } else {
        return Some(mark);
    }
    None
}

/// Offset of the closing `>`. A raw `<` starts a new candidate even if the
/// current tag is broken. For an unclosed quote, keep the old recovery point
/// (the first `>` after that quote), so following manuscript text survives.
fn lenient_tag_end(body: &str) -> Option<usize> {
    let mut quote = None;
    let mut unclosed_quote_end = None;
    for (at, byte) in body.bytes().enumerate() {
        match (quote, byte) {
            (_, b'<') => break,
            (None, b'>') => return Some(at),
            (None, b'\'' | b'"') => quote = Some(byte),
            (Some(open), b) if b == open => {
                quote = None;
                unclosed_quote_end = None;
            }
            (Some(_), b'>') if unclosed_quote_end.is_none() => unclosed_quote_end = Some(at),
            _ => {}
        }
    }
    unclosed_quote_end
}

/// A character of a name: a letter, a digit, `_`, `-`, `.` or `:`.
pub fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | ':' | '.' | '-')
}

/// The run of name characters at the end of `s`: the name of an attribute
/// written with something before it – `<wsep !!c=" 𒑱 !!"/>`
/// (`CTH 670/KP24_467C_PL2_SF65`) has a `c`.
fn name_at_end(s: &str) -> &str {
    let start = s
        .char_indices()
        .rev()
        .find(|(_, c)| !is_name_char(*c))
        .map_or(0, |(i, c)| i + c.len_utf8());
    &s[start..]
}

/// Quoted attribute values, by local name, with their entities resolved.
fn lenient_attributes(mut s: &str) -> Vec<(Cow<'static, str>, Cow<'static, str>)> {
    let mut out = Vec::new();
    while let Some(eq) = s.find('=') {
        let name = name_at_end(s[..eq].trim_end());
        let after = s[eq + 1..].trim_start();
        let mut chars = after.chars();
        let Some(quote @ ('\'' | '"')) = chars.next() else {
            break;
        };
        let Some((value, tail)) = chars.as_str().split_once(quote) else {
            break;
        };
        let local = name.rsplit(':').next().unwrap_or(name);
        if !local.is_empty() {
            out.push((Cow::Owned(local.to_string()), Cow::Owned(unescape(value))));
        }
        s = tail;
    }
    out
}

/// The five predefined entities and character references, resolved; any
/// other `&` is text.
fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        match reference(&rest[at..]) {
            Some((c, tail)) => {
                out.push(c);
                rest = tail;
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A single XML entity or numeric character reference and the remaining input.
fn reference(s: &str) -> Option<(char, &str)> {
    let after = s.strip_prefix('&')?;
    let end = after.find([';', '&', '<'])?;
    let tail = after[end..].strip_prefix(';')?;
    let name = &after[..end];
    let c = match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => name
            .strip_prefix("#x")
            .or_else(|| name.strip_prefix("#X"))
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok()))
            .and_then(char::from_u32),
    };
    Some((c?, tail))
}
