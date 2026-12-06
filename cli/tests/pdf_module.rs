//! The PDF of one document, checked the way the gate checks the whole set
//! (`PDF-ACCEPTANCE.md`, specification 6.9), on samples written here.
//!
//! The samples are synthetic, as every fixture of this repository is
//! (`cli/fixtures/xml/MANIFEST.md`): each reproduces one construct of the
//! corpus and names the document that has it. The same constructs on the
//! corpus itself are the heavy tests at the end, run with `ARUNA_ZIP`.

#[path = "support/pdf_check.rs"]
mod pdf_check;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use aruna::document::Document;
use aruna::pdf::{self, Fonts, Page, Rendered};
use pdf_check::*;

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/fonts");
        Fonts::load(&dir).expect("the fonts are the files docs/FONTS.md records")
    })
}

/// A document of the corpus's shape: a header, then the body the model sets.
fn doc(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<AOxml xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\"><AOHeader><docID>KBo 0.1</docID></AOHeader><body><text>{body}</text></body></AOxml>"
    )
}

fn build(xml: &str, name: &str) -> (Page, Rendered) {
    let d = Document::read(xml.as_bytes()).expect("a well-formed sample");
    let page = Page::of(&d, "CTH 746", name);
    let rendered = pdf::render(&d, "CTH 746", name, &format!("CTH 746/{name}.pdf"), fonts())
        .expect("the sample builds");
    (page, rendered)
}

/// Every check of the gate that one PDF can be put to.
fn assert_whole(page: &Page, r: &Rendered) -> Checked {
    let c = check(&r.pdf).expect("the reader reads it");
    assert!(c.outside.is_empty(), "outside the margin: {:?}", c.outside);
    assert_eq!(c.notdef, 0, "a blank glyph");
    assert!(c.markup.is_empty(), "markup in the text: {:?}", c.markup);
    assert!(
        c.credit_ok(),
        "credit {:?}, UllikummiA {}",
        c.credit_pages,
        c.ullikummi_embedded
    );
    assert_eq!(c.ullikummi_embedded, r.credit);
    assert!(
        c.same_composition(page),
        "the stream is not the source's code points"
    );
    assert_eq!(c.label_letters, 0, "a label's letters are text");
    let want = expected_tree(fonts(), page, r.credit);
    let got = export_tree(&r.pdf).expect("tagged");
    assert_eq!(tree_difference(&want, &got.xml), None, "{}", got.xml);
    assert_eq!((got.orphans, got.twice), (0, 0));
    c
}

/// The sample of a label: `U+100009`, a code point no face draws, beside
/// cuneiform (`CTH 670/KBo 52.182`).
const LABEL: &str = "<lb cu=\"\u{12000}\u{100009}\u{12000}\"/> <w>a\u{100009}b</w>";

#[test]
fn a_label_keeps_its_code_point_and_not_its_letters() {
    assert_eq!(fonts().face(0x100009), None, "U+100009 has a glyph now");
    let (page, r) = build(&doc(LABEL), "KBo 52.182");
    assert_eq!(r.labels, [0x100009, 0x100009]);
    let c = assert_whole(&page, &r);
    assert_eq!(
        c.raw.matches('\u{100009}').count(),
        2,
        "the invisible layer"
    );
    assert!(!c.raw.contains("U+"), "the letters are paths");
}

/// A cluster Typst 0.15.1 reads twice – `Š` and U+0303, as in
/// `CTH 678/DAAM 3.59` – is wrapped once and read once.
#[test]
fn a_repeated_cluster_is_wrapped_and_read_once() {
    let (page, r) = build(&doc("<lb/> <w>x ME\u{0160}\u{0303} x</w>"), "DAAM 3.59");
    assert_eq!(r.clusters, 1);
    let c = assert_whole(&page, &r);
    // The wrapper's ActualText is the text of the piece before the mark,
    // which ends in the cluster.
    assert_eq!(c.actual_texts.len(), 1, "{:?}", c.actual_texts);
    assert!(
        c.actual_texts.keys().all(|k| k.ends_with("U+0160 U+0303")),
        "{:?}",
        c.actual_texts
    );
    let want = cps(&expected_text(&page));
    let got = cps(&tree_text(&export_tree(&r.pdf).expect("tagged").xml));
    assert_eq!(first_difference(&want, &got), None);
}

/// Where no cluster repeats, no wrapper is put and Typst's file is left as
/// it is: a plain document carries no `/ActualText` at all.
#[test]
fn a_plain_document_is_not_patched() {
    let (page, r) = build(&doc("<lb/> <w>a-na</w> <w>be-li</w>"), "KBo 0.1");
    assert_eq!((r.clusters, r.labels.len(), r.credit), (0, 0, false));
    let c = assert_whole(&page, &r);
    assert!(c.actual_texts.is_empty(), "{:?}", c.actual_texts);
}

/// The credit stands once, on page one, in a file that uses UllikummiA –
/// here on a later page, as `U+100000` stands on the second page of
/// `CTH 569/KBo 54.99+` – and in no other file.
#[test]
fn the_credit_stands_once_on_the_first_page() {
    let mut body = String::new();
    for n in 0..120 {
        body.push_str(&format!("<lb/> <w>line {n} a-na be-li-ia</w>"));
    }
    body.push_str("<lb/> <w>\u{100000}</w>");
    let (page, r) = build(&doc(&body), "KBo 54.99+");
    assert!(r.credit);
    let c = assert_whole(&page, &r);
    assert!(c.pages > 1, "the sign is on a later page");
    assert_eq!(c.credit_pages.iter().sum::<usize>(), 1);
    assert_eq!(c.credit_pages[0], 1);
    let (page, r) = build(&doc("<lb/> <w>\u{12000}</w>"), "KBo 0.1");
    assert!(!r.credit);
    assert_eq!(assert_whole(&page, &r).credit_pages, [0]);
}

/// `text:tab` shifts the line by 2 em and adds nothing to the text: after
/// five tabs the text stands 100 pt in, as in `CTH 746/KUB 28.15`.
#[test]
fn a_tab_is_a_shift_and_not_a_character() {
    let xml = doc(
        "<lb/> <w><text:tab/><text:tab/><text:tab/><text:tab/><text:tab/>-un</w> <lb/> <w>word</w><text:tab/>",
    );
    let (page, r) = build(&xml, "KUB 28.15");
    assert!(page.sections[0]
        .iter()
        .any(|l| l.contains(&aruna::pdf::layout::Piece::Tab)));
    let c = assert_whole(&page, &r);
    let scan = &scan_pdf(&r.pdf).expect("pages")[0];
    let at = |t: &str| {
        scan.glyphs.iter().find(|g| g.text == t).map_or_else(
            || {
                panic!(
                    "{t:?} is not among {:?}",
                    scan.glyphs.iter().map(|g| &g.text).collect::<Vec<_>>()
                )
            },
            |g| g.x0 - MARGIN,
        )
    };
    let shift = at("-");
    let expected = 5.0 * pdf::TAB_EM * 10.0;
    assert!(
        (shift - expected).abs() < 0.5,
        "shifted {shift} pt, not {expected}"
    );
    assert!(at("w").abs() < 0.5, "a trailing tab shifts nothing");
    assert!(!c.raw.contains('\t'));
}

/// Comments are not set (owner's decision of 2026-09-30): the three of the
/// corpus stand in `AOHeader/meta/neu`, as in `CTH 627/IBoT 4.193`.
#[test]
fn a_comment_is_left_out() {
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<AOxml><AOHeader><meta><neu><!-- NN::/an editor's note --></neu></meta></AOHeader><body><text><lb/> <w>a-na</w></text></body></AOxml>";
    let (page, r) = build(xml, "IBoT 4.193");
    let c = assert_whole(&page, &r);
    assert!(!c.raw.contains("NN::"), "{}", c.raw);
    assert!(!export_tree(&r.pdf).expect("tagged").xml.contains("NN::"));
}

/// No date, no run identifier: the file names its path, the program and the
/// template, and two builds are one file.
#[test]
fn the_file_carries_no_date_and_builds_the_same_twice() {
    let xml = doc(&format!(
        "{LABEL}<note c=\"a note\"/> <w>ME\u{0160}\u{0303}</w>"
    ));
    let (_, a) = build(&xml, "KBo 52.182");
    let (_, b) = build(&xml, "KBo 52.182");
    assert!(a.pdf == b.pdf, "two builds differ");
    for word in [
        b"CreationDate".as_slice(),
        b"ModDate",
        b"CreateDate",
        b"ModifyDate",
        b"MetadataDate",
    ] {
        assert!(
            memchr::memmem::find(&a.pdf, word).is_none(),
            "{}",
            String::from_utf8_lossy(word)
        );
    }
    let doc = lopdf::Document::load_mem(&a.pdf).expect("readable");
    let info = doc
        .trailer
        .get(b"Info")
        .and_then(lopdf::Object::as_reference)
        .and_then(|id| doc.get_dictionary(id))
        .expect("an Info dictionary");
    let field = |k: &[u8]| {
        info.get(k)
            .and_then(|o| o.as_str())
            .map(aruna::pdf::post::decode_text_string)
            .unwrap_or_default()
    };
    assert_eq!(
        field(b"Creator"),
        format!("Aruna {}", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(field(b"Keywords"), pdf::TEMPLATE_VERSION);
}

/// Reading 1 of the structural criterion, and its four negative controls:
/// each spoils the file one way and each must break the equality.
#[test]
fn the_tag_tree_is_the_models_and_every_control_breaks_it() {
    let xml = doc(&format!(
        "{LABEL}<note c=\"a note\"/> <w>tu</w><parsep/><lb/> <w>b</w> <lb/> <w>c</w>"
    ));
    let (page, r) = build(&xml, "KBo 52.182");
    assert_whole(&page, &r);
    let want = expected_tree(fonts(), &page, r.credit);
    let spoiled = |p: Page| {
        let r = pdf::render_page(&p, "x", fonts(), pdf::TEMPLATE).expect("builds");
        export_tree(&r.pdf).expect("tagged").xml
    };
    for (control, got) in [
        ("swap", spoiled(swap_lines(&page).expect("two lines"))),
        ("drop", spoiled(drop_note(&page).expect("a note"))),
        ("repeat", spoiled(repeat_line(&page).expect("a line"))),
        (
            "label",
            export_tree(&spoil_label(&r.pdf).expect("a label"))
                .expect("tagged")
                .xml,
        ),
    ] {
        assert!(
            tree_difference(&want, &got).is_some(),
            "control {control} goes unseen"
        );
    }
}

// ---------------------------------------------------------------------------
// The same constructs on the corpus: heavy, with ARUNA_ZIP
// ---------------------------------------------------------------------------

fn corpus_document(rel_in_zip_suffix: &str) -> Option<(String, Vec<u8>)> {
    let zip = std::env::var_os("ARUNA_ZIP").map(PathBuf::from)?;
    let file = std::fs::File::open(zip).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).ok()?;
        if entry.name().ok()?.ends_with(rel_in_zip_suffix) {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut bytes).ok()?;
            return Some((entry.name().ok()?.to_string(), bytes));
        }
    }
    None
}

/// One document of each construct, from the archive: a label
/// (`KBo 52.182`), a repeated cluster (`CHDS 5.69`), the credit
/// (`KBo 54.99+`), `text:tab` (`KUB 28.15`), a comment (`IBoT 4.193`) and
/// the one with the most cuneiform (`KUB 5.1+`) – each passes every check.
#[test]
#[ignore = "needs the corpus archive: ARUNA_ZIP"]
fn the_samples_of_the_corpus_pass_every_check() {
    for (group, name) in [
        ("CTH 670", "KBo 52.182"),
        ("CTH 212", "CHDS 5.69"),
        ("CTH 569", "KBo 54.99+"),
        ("CTH 746", "KUB 28.15"),
        ("CTH 627", "IBoT 4.193"),
        ("CTH 561", "KUB 5.1+"),
    ] {
        let (entry, bytes) = corpus_document(&format!("/{name}.xml"))
            .unwrap_or_else(|| panic!("{name} is in the archive named by ARUNA_ZIP"));
        let d = Document::read(&bytes).unwrap_or_else(|e| panic!("{entry}: {e}"));
        let page = Page::of(&d, group, name);
        let r = pdf::render(&d, group, name, &format!("{group}/{name}.pdf"), fonts())
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
        let c = assert_whole(&page, &r);
        let tabs = page.sections.iter().flatten().flatten();
        match name {
            "KBo 52.182" => assert!(r.labels.contains(&0x100009), "{name}: no label"),
            "CHDS 5.69" => assert_eq!(r.clusters, 1, "{name}"),
            "KBo 54.99+" => assert!(r.credit, "{name}: no credit"),
            "KUB 28.15" => assert!(
                tabs.filter(|p| **p == aruna::pdf::layout::Piece::Tab)
                    .count()
                    > 0,
                "{name}: no tab"
            ),
            "IBoT 4.193" => assert!(!c.raw.contains("NN::"), "{name}: the comment is set"),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Golden files of structure (specification 6.9): insta
// ---------------------------------------------------------------------------

/// What a PDF is made of, as text: pages and their sizes, the Info fields,
/// the fonts each page embeds. A layout regression or a lost font moves it;
/// a changed pixel does not.
fn structure(pdf: &[u8]) -> String {
    use std::fmt::Write as _;
    let doc = lopdf::Document::load_mem(pdf).expect("readable");
    let mut out = String::new();
    if let Ok(info) = doc
        .trailer
        .get(b"Info")
        .and_then(lopdf::Object::as_reference)
        .and_then(|id| doc.get_dictionary(id))
    {
        for (k, v) in info {
            let v = v
                .as_str()
                .map_or_else(|_| format!("{v:?}"), aruna::pdf::post::decode_text_string);
            // The version moves with every release and is checked apart.
            let v = v.replace(env!("CARGO_PKG_VERSION"), "{version}");
            let _ = writeln!(out, "info {}: {v}", String::from_utf8_lossy(k));
        }
    }
    for (n, page) in doc.get_pages() {
        let scan = aruna::pdf::post::scan_page(&doc, page).expect("a page");
        // The Type3 font of the invisible layer has no BaseFont.
        let mut fonts: Vec<String> = scan
            .fonts
            .iter()
            .map(|f| {
                if f.is_empty() {
                    "(Type3 of the labels)".into()
                } else {
                    f.clone()
                }
            })
            .collect();
        fonts.sort();
        let _ = writeln!(
            out,
            "page {n}: {:.2} × {:.2} pt, {} glyphs, fonts {}",
            scan.width,
            scan.height,
            scan.glyphs.len(),
            fonts.join(", ")
        );
    }
    out
}

#[test]
fn the_structure_of_each_sample_is_its_snapshot() {
    for (name, body) in [
        ("label", LABEL.to_string()),
        ("cluster", "<lb/> <w>x ME\u{0160}\u{0303} x</w>".to_string()),
        (
            "credit",
            "<lb/> <w>\u{100000} a-na</w> <note c=\"a note\"/>".to_string(),
        ),
        (
            "tab",
            "<lb/> <w><text:tab/><text:tab/>-un</w><parsep/><lb/> <w>b</w>".to_string(),
        ),
    ] {
        let (_, r) = build(&doc(&body), name);
        insta::assert_snapshot!(format!("structure-{name}"), structure(&r.pdf));
    }
}

/// **The reader's teeth**: a label whose invisible text is spoiled, and a
/// label layer that lost its `ToUnicode`, both fail the check a good file
/// passes – the same probes the gate puts to PDFKit.
#[test]
fn a_spoiled_label_or_a_lost_to_unicode_fails_the_reader() {
    let (_, r) = build(&doc(LABEL), "KBo 52.182");
    let count = |pdf: &[u8]| {
        check(pdf)
            .expect("readable")
            .raw
            .matches('\u{100009}')
            .count()
    };
    assert_eq!(count(&r.pdf), 2);
    assert_ne!(count(&spoil_label(&r.pdf).expect("a label")), 2);
    assert_eq!(count(&drop_label_to_unicode(&r.pdf).expect("a layer")), 0);
    assert_eq!(count(&drop_label_names(&r.pdf).expect("a layer")), 0);
}

/// Every rule of what a page shows of the markup (`XML-CONTRACT.md` §4) in
/// one document, with a note long enough to cross the foot of the page: the
/// PDF passes every check, the new one too – no markup and no entity as
/// letters – and its text has what the rules put there.
#[test]
fn the_markup_of_body_notes_and_cu_is_set_and_never_printed() {
    let markup = "&lt;P_f_Footnote&gt;eins &lt;SP_f_AO_3a_Hittite&gt;ku-e-da&lt;/SP_f_AO_3a_Hittite&gt; \
                  &lt;del_in/&gt;x&lt;del_fin/&gt; Pecchioli &amp;amp; Polvani&lt;/P_f_Footnote&gt;\
                  &lt;P_f_Footnote&gt;zwei \u{2329}sGr\u{232A}GAL\u{2329}/sGr\u{232A} ku-\u{2329}e\u{232A}-da&lt;/P_f_Footnote&gt;";
    let long = "lang ".repeat(400);
    let mut body = String::new();
    for i in 1..=46 {
        body.push_str(&format!("<lb lnr=\"Vs. {i}\" cu=\"\u{12000}&lt;w/&gt;\u{1202D}\"/> <w><del_in/>ZAG<corr c=\"?\"/>-ni<del_fin/></w>"));
    }
    body.push_str(&format!(
        "<note c=\"{markup}\"/><note c=\"{long}\"/> <w>wa<subscr c=\"a\"/>-a kán<materlect c=\"an\"/> ú-<surpl c=\"te\"/> \
         <ras_in/>nu<ras_fin/> <ras_in/><ras_fin/> <add_in/>NINDA<add_fin/> <gap c=\"(Rasur)\"/> <wsep c=\"\u{12039}\"/></w>\
         <QUOT_HurInHit_in/><w>ku-un-zi-ip</w><QUOT_HurInHit_fin/><parsep/><AO:ParagrNr c=\"Kolophon\"/>\
         <gap t=\"line\" c=\"Text bricht ab\"/>"
    ));
    let xml = doc(&body).replace(
        "<AOxml ",
        "<AOxml xmlns:AO=\"http://hethiter.net/ns/AO/1.0\" ",
    );
    let (page, r) = build(&xml, "KBo 0.1");
    let c = assert_whole(&page, &r);
    assert!(
        c.pages > 1,
        "the long note crosses the page: {} page",
        c.pages
    );
    let text: String = c.stream.iter().collect();
    for shown in [
        "Vs.46[ZAG?-ni]",
        "einsku-e-da[x]Pecchioli&Polvani",
        "zweiGALku-\u{2329}e\u{232A}-da",
        "waa-akánanú-\u{2329}\u{2329}te\u{232A}\u{232A}",
        "\u{27E6}nu\u{27E7}(Rasur)\u{2329}NINDA\u{232A}(Rasur)\u{12039}ku-un-zi-ip",
        "KolophonTextbrichtab",
    ] {
        assert!(text.contains(shown), "{shown} not in {text}");
    }
}

/// Read the published glyphs independently of the layout model. These compact
/// fragments reproduce the readings in KUB 16.78, KUB 16.55 and KUB 22.65.
#[test]
fn beta04_erasure_and_note_boundaries_reach_the_pdf() {
    let xml = doc(concat!(
        "<lb cu=\"!!3&lt;ras_x/&gt; 𒄰\"/>",
        "<note c=\"pí-e&lt;/del_in&gt;n?-ki-t&lt;/del_fin&gt;a-pát\"/>",
        "<note c=\"ar-š&lt;/del_in&gt;a-t&lt;/del_fin&gt;i\"/>",
        "<note c=\"pí-an-&lt;/laes_in&gt;ta&lt;SP_f_AO_3a_CORR&gt;?&lt;/SP_f_AO_3a_CORR&gt;&lt;/laes_fin&gt;-&lt;/del_in&gt;.\"/>",
    ));
    let (page, rendered) = build(&xml, "KBo 0.1");
    let text: String = assert_whole(&page, &rendered).stream.iter().collect();
    for reading in [
        "!!3(Rasur)𒄰",
        "pí-e[n?-ki-t]a-pát",
        "ar-š[a-t]i",
        "pí-an-⸢ta?⸣-[.",
    ] {
        assert!(text.contains(reading), "{reading} missing from {text}");
    }
}

/// A note in a PDF built the way 3.0.1 built it – its `c` set as a string –
/// fails the new criterion: the criterion has teeth.
#[test]
fn a_note_printed_as_a_string_fails_the_criterion() {
    let printed = "<P_f_Footnote>eins &amp; zwei</P_f_Footnote>";
    assert!(!markup_in(printed).is_empty());
    assert!(
        !markup_in("a \u{2329}SP_f_AO_3a_-LIT\u{232A}Haas\u{2329}/SP_f_AO_3a_-LIT\u{232A}")
            .is_empty()
    );
    // An emendation and the signs of the edition are not markup.
    assert!(markup_in(
        "ku-\u{2329}e\u{232A}-da \u{2329}\u{2329}x\u{232A}\u{232A} [a] \u{2E22}b\u{2E23} 1 < 2 > 0"
    )
    .is_empty());
}

/// The documents of the corpus behind each rule of what a page shows of the
/// markup – crossed tags (`KBo 20.82`), paragraphs that joined words
/// (`KBo 30.1+`), an entity (`KBo 3.7`), a join (`KBo 26.64+`), a repeated
/// siglum and a gap (`KBo 28.24`), a tag cut short in `cu` (`CHDS 7.200`),
/// markup between angle brackets (`KBo 2.9+`), a letter lowered on the last
/// line of a page (`KBo 53.129`), markup in the value of `corr`
/// (`KBo 1.1+`) – pass every check, the criterion of no markup in the text
/// among them.
#[test]
#[ignore = "needs the corpus archive: ARUNA_ZIP"]
fn the_markup_samples_of_the_corpus_pass_every_check() {
    for (group, name) in [
        ("CTH 434", "KBo 20.82"),
        ("CTH 477", "KBo 30.1+"),
        ("CTH 321", "KBo 3.7"),
        ("CTH 345", "KBo 26.64+"),
        ("CTH 216", "KBo 28.24"),
        ("CTH 470", "CHDS 7.200"),
        ("CTH 716", "KBo 2.9+"),
        ("CTH 626", "KBo 53.129"),
        ("CTH 51", "KBo 1.1+"),
    ] {
        let (entry, bytes) = corpus_document(&format!("/{name}.xml"))
            .unwrap_or_else(|| panic!("{name} is in the archive named by ARUNA_ZIP"));
        let d = Document::read(&bytes).unwrap_or_else(|e| panic!("{entry}: {e}"));
        let page = Page::of(&d, group, name);
        let r = pdf::render(&d, group, name, &format!("{group}/{name}.pdf"), fonts())
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
        let c = assert_whole(&page, &r);
        let text: String = c.stream.iter().collect();
        let want = match name {
            "KBo 30.1+" => "KBo30.1+ABoT1.17",
            "KBo 3.7" => "Pecchioli&Polvani",
            "KBo 26.64+" => "KBo26.64+KUB33.87+KUB36.12",
            "KBo 28.24" => "Vs.22′(Rasur)a-na",
            _ => "",
        };
        assert!(text.contains(want), "{name}: {want} not in the text");
    }
}

// Сверяем последовательность индексов и абзацы каждой сноски. Заголовок и
// обычный текст здесь не сравниваем: у PDF и читалки разная верстка.
#[test]
#[ignore = "requires an exported TLHdig package in ARUNA_READER_PACKAGE"]
fn compare_reader_marks_to_pdf_model() {
    use aruna::pdf::layout::{self, reading, Piece};
    use aruna::sha256::sha256_hex;
    use std::fs;
    let root = PathBuf::from(std::env::var_os("ARUNA_READER_PACKAGE").unwrap());
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("manifest.json")).unwrap()).unwrap();
    let mut total = 0;
    let mut refused = 0;
    let mut notes = 0;
    let mut upper = 0;
    let mut lower = 0;
    let mut mismatches = Vec::new();
    for group in manifest["groups"].as_array().unwrap() {
        for entry in group["documents"].as_array().unwrap() {
            let file = entry["file"].as_str().unwrap();
            let bytes = fs::read(root.join(file)).unwrap();
            assert_eq!(sha256_hex(&bytes), entry["sha256"]);
            let doc = match Document::read(&bytes) {
                Ok(doc) => doc,
                Err(err) => {
                    assert_eq!(
                        entry["pdf"]["refused"],
                        format!("the document model: {err}"),
                        "{file}"
                    );
                    refused += 1;
                    continue;
                }
            };
            assert!(entry["pdf"].is_string(), "{file}");
            let rich = |p: &Piece| matches!(p, Piece::Note(_) | Piece::Sup(_) | Piece::Sub(_));
            let pdf: Vec<_> = layout::sections(&doc)
                .into_iter()
                .flatten()
                .flatten()
                .filter(rich)
                .collect();
            let manuscript = reading::manuscript(&doc);
            let reader: Vec<_> = manuscript
                .notes
                .into_iter()
                .chain(manuscript.lines.into_iter().flat_map(|line| {
                    line.cuneiform
                        .into_iter()
                        .chain(line.runs.into_iter().map(|(_, p)| p))
                }))
                .filter(rich)
                .collect();
            total += 1;
            for part in &reader {
                match part {
                    Piece::Note(_) => notes += 1,
                    Piece::Sup(_) => upper += 1,
                    Piece::Sub(_) => lower += 1,
                    _ => unreachable!(),
                }
            }
            if reader != pdf {
                mismatches.push(file);
            }
        }
    }
    assert!(
        total > 0 && mismatches.is_empty(),
        "readable XML {total}, matching refusals {refused}, notes {notes}, superscripts {upper}, subscripts {lower}, differences {}: {:?}",
        mismatches.len(),
        &mismatches[..mismatches.len().min(10)]
    );
}
