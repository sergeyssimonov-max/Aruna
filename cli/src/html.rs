//! Lightweight HTML inventory generation.
//!
//! Rows are grouped by CTH catalogue number (tablet family); fragments of the
//! same text (e.g. all CTH 547) render under one section heading.
//!
//! **The markup is not written here.** It is authored in
//! `frontend/src/inventory/` as Svelte components, rendered once at build time
//! into `generated/*.html` with a placeholder wherever data goes, and compiled
//! in below — the same arrangement the stylesheet and the client script already
//! had, and the last of the three parts of the target state
//! (`docs/FRONTEND-CONTRACT.md`, *The target state*). What is left in this file
//! is the substitution: which record fills which hole, in what order, and how
//! many of each fragment there are.
//!
//! The document is still assembled from three kinds of thing, kept apart on
//! purpose: `DOCUMENT`, which is the page as the frontend wrote it; the
//! fragments it repeats, one per group, manuscript and column; and `COLUMNS`,
//! the one description of the table's columns, which stays here because a
//! second list of them in TypeScript is exactly the duplication this project
//! has paid for before.

use crate::parse::ManuscriptRecord;
use crate::presentation::{CorpusPresentation, FragmentPresentation};

/// Escape text for safe HTML text/attribute embedding.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// One table column: its heading, its `<colgroup>` class, and its explanation.
///
/// The legend, the `<colgroup>` and the `<thead>` are three parallel lists of
/// the same six columns; written out three times, they were three places to
/// forget. Adding or renaming a column is one line here.
struct Column {
    /// Text in the `<th>`.
    head: &'static str,
    /// Class on the `<col>`, which the stylesheet gives its width.
    class: &'static str,
    /// What the legend above the table says the column holds.
    legend: &'static str,
}

const COLUMNS: [Column; 6] = [
    Column {
        head: "№",
        class: "c-num",
        legend: "row number",
    },
    Column {
        head: "Siglum",
        class: "c-sig",
        legend: "publication id (e.g. KBo 3.22)",
    },
    Column {
        head: "Lang",
        class: "c-lang",
        legend: "language annotations in XML, by frequency (Hit, Hur…)",
    },
    Column {
        head: "Corpus",
        class: "c-corp",
        legend: "edition series (HFR, TLH, HAnn…)",
    },
    Column {
        head: "Editor",
        class: "c-ed",
        legend: "credited author, transliterator or editor",
    },
    Column {
        head: "Year",
        class: "c-year",
        legend: "year recorded with the named credit",
    },
];

// ---------------------------------------------------------------------------
// What the frontend built
// ---------------------------------------------------------------------------

/// The page itself, from the doctype to `</html>`, with a hole in it wherever
/// a corpus goes.
///
/// A build product, like the stylesheet sections and the script beside it.
/// `frontend/build/inventory.ts` renders `Document.svelte` with every prop set
/// to its own placeholder and writes the result here; the artifact is committed
/// so that `cargo build` never needs Node, which is the premise of the `.app`
/// and the DMG, and `frontend/tests/inventory-artifact.test.ts` fails if what is
/// committed is not what the sources now produce.
const DOCUMENT: &str = include_str!("generated/document.html");

/// One independently laid out table, named for its CTH group.
const GROUP_TABLE: &str = include_str!("generated/group_table.html");

const INVENTORY_BODY: &str = include_str!("generated/inventory_body.html");
/// Short sections leave room for wrapped cells on a portrait printout.
/// The browser can fit several sections on the same sheet.
const PRINT_SECTION_ROWS: usize = 12;

/// A CTH section heading, and the control that folds the manuscripts under it.
///
/// The whole heading is a `<button>` rather than a row with a click handler, so
/// the group can be folded from the keyboard and a screen reader is told what
/// the control does and what state it is in. `aria-expanded` starts `true`
/// because a document opened without JavaScript shows everything.
///
/// A CTH label is text, never a link. Grouping is a way of reading the table,
/// not a destination: the folders hold XML files and the rows under this
/// heading link straight at them. Group pages existed until 2026-08-23 and were
/// given up deliberately — see `docs/FRONTEND-CONTRACT.md`.
const GROUP_HEADING: &str = include_str!("generated/group_heading.html");

/// One manuscript: the six cells, in the order [`COLUMNS`] names them.
const MANUSCRIPT_ROW: &str = include_str!("generated/manuscript_row.html");

/// The title cell's contents when there is a file to link at.
const MANUSCRIPT_LINK: &str = include_str!("generated/manuscript_link.html");

/// One `<col>`, which the stylesheet gives its width.
const COLUMN_WIDTH: &str = include_str!("generated/column_width.html");

/// One `<th>`.
const COLUMN_HEADING: &str = include_str!("generated/column_heading.html");

/// One line of the legend above the table.
const LEGEND_ENTRY: &str = include_str!("generated/legend_entry.html");

/// The `Generated:` line, which a package's inventory does not carry.
const GENERATED_LINE: &str = include_str!("generated/generated_line.html");

/// The client script the inventory carries: the search box and the folding.
///
/// Vite bundles `frontend/src/inventory/main.ts` into it, in the same build and
/// on the same terms as the markup above.
const INVENTORY_SCRIPT: &str = include_str!("generated/inventory_filter.js");

// ---------------------------------------------------------------------------
// Filling the holes
// ---------------------------------------------------------------------------

/// The two characters that fence a placeholder: `@@ROWS@@`.
///
/// Chosen because nothing in HTML, in a stylesheet, in the script or in the
/// corpus's own text means anything by them, and because a placeholder that
/// survives into a document is then obvious on sight rather than invisible.
const FENCE: &str = "@@";

/// Substitute into a fragment, and append the result.
///
/// A value is written out as it stands: whatever a record contributes has been
/// through [`escape_html`] before it gets here, and it is never scanned for
/// placeholders of its own — a manuscript titled `@@ROWS@@` is a title.
///
/// A placeholder this caller has no value for is left as the frontend wrote it
/// rather than silently dropped. That cannot happen — every template's holes
/// are filled a few lines below, and a test asserts a rendered document has
/// none left — and if it ever does, the document says so instead of quietly
/// missing a line.
fn fill(out: &mut String, template: &str, values: &[(&str, &str)]) {
    let mut rest = template;
    while let Some(open) = rest.find(FENCE) {
        let after = &rest[open + FENCE.len()..];
        let Some(close) = after.find(FENCE) else {
            break;
        };
        let name = &after[..close];
        out.push_str(&rest[..open]);
        match values.iter().find(|(key, _)| *key == name) {
            Some((_, value)) => out.push_str(value),
            None => {
                out.push_str(FENCE);
                out.push_str(name);
                out.push_str(FENCE);
            }
        }
        rest = &after[close + FENCE.len()..];
    }
    out.push_str(rest);
}

/// [`fill`], for a fragment that is going to be a value in its turn.
fn filled(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + 64);
    fill(&mut out, template, values);
    out
}

/// A fragment without the newline the artifact file ends in.
fn trimmed(template: &str) -> &str {
    template.trim_matches('\n')
}

/// How the document wants a list of fragments joined.
///
/// Read off the document rather than decided here. A placeholder that stands on
/// a line of its own — the rows, the legend — is asking for one fragment per
/// line, indented to where it sits; a placeholder inside a line —
/// `<colgroup>@@COLGROUP@@</colgroup>` — is asking for one line, so its
/// fragments follow one another without a break. Either way the layout of the
/// exported document is the frontend's to decide, which is the point of the
/// markup living there.
fn separator(template: &str, name: &str) -> String {
    let hole = format!("{FENCE}{name}{FENCE}");
    let Some(at) = template.find(&hole) else {
        return String::new();
    };
    let line = match template[..at].rfind('\n') {
        Some(newline) => &template[newline + 1..at],
        None => &template[..at],
    };
    if line.is_empty() || line.chars().all(|c| c == ' ') {
        format!("\n{line}")
    } else {
        String::new()
    }
}

/// Build the full HTML document.
///
/// `source` — human-readable source line (Zenodo record).
/// `generated_at` — already-formatted local date/time string.
/// The inventory as the CLI writes it: a document that stands on its own.
///
/// Nothing is linked, because nothing is placed beside it: this renderer is
/// handed a presentation without hrefs. It was what the program wrote until
/// 2.3.0, and what it writes now is the package's own inventory —
/// `render_linked_html` — which links at the documents around it. This one
/// remains as a library capability, exercised by `tests/integration.rs`.
pub fn render_html(records: &[ManuscriptRecord], source: &str, generated_at: &str) -> String {
    render(
        &CorpusPresentation::plain(records, source),
        generated_at,
        None,
    )
}

/// The same inventory, with every manuscript a link to its own PDF, or to
/// its XML where no PDF was built.
///
/// The same function on purpose. A package's inventory needs the search, the
/// folding and the attribution this one already has, and a second renderer
/// beside it would be a second description of the same table — which this
/// project has paid for before, in two halves that quietly stopped agreeing.
///
/// The difference between the two is entirely in the presentation it is handed:
/// one has hrefs and the other does not, and this renderer never asks why.
pub(crate) fn render_linked_html(
    corpus: &CorpusPresentation<'_>,
    generated_at: &str,
    edition: Option<&crate::editions::Edition>,
) -> String {
    render(corpus, generated_at, edition)
}

pub(crate) fn render(
    corpus: &CorpusPresentation<'_>,
    generated_at: &str,
    edition: Option<&crate::editions::Edition>,
) -> String {
    render_document(corpus, generated_at, edition, None)
}

pub(crate) fn render_reader(
    corpus: &CorpusPresentation<'_>,
    edition: Option<&crate::editions::Edition>,
    directory_url: &str,
) -> String {
    render_document(corpus, "", edition, Some(directory_url))
}

fn render_document(
    corpus: &CorpusPresentation<'_>,
    generated_at: &str,
    edition: Option<&crate::editions::Edition>,
    saved_directory: Option<&str>,
) -> String {
    // The stylesheet is assembled in [`crate::style`] rather than held here.
    // It was shared with the CTH group pages until those were given up on
    // 2026-08-23; the seam stays because the print and screen rules are still
    // built from one source.
    let css = crate::style::inventory_css();
    // These authors are credited with the corpus as a whole.
    let authors = escape_html(
        &edition.map_or_else(|| "Not specified for this archive".into(), |e| e.authors()),
    );
    let base = saved_directory
        .map(|url| format!("<base href=\"{}\"/>", escape_html(url)))
        .unwrap_or_default();
    filled(
        DOCUMENT,
        &[
            ("BASE", &base),
            ("STYLE", &css),
            ("SCRIPT", INVENTORY_SCRIPT),
            (
                "SOURCE",
                &escape_html(
                    &edition.map_or_else(|| corpus.source.to_owned(), |e| e.inventory_source()),
                ),
            ),
            ("AUTHORS", &authors),
            // The credit the Mainz terms require for `UllikummiA`, which the
            // package now carries beside this page. It is on the page rather
            // than only in the repository because the reader of a package never
            // sees the repository, and the terms ask the user of the font — us
            // — to mention it. Quoted, never rewritten: `crate::fonts::CREDIT`
            // is held against the terms file by a test.
            ("FONTS", &escape_html(crate::fonts::CREDIT)),
            ("GENERATED", &generated_line(generated_at)),
            ("MANUSCRIPTS", &corpus.manuscripts().to_string()),
            ("GROUPS", &corpus.groups.len().to_string()),
            ("LEGEND", &legend(saved_directory.is_some())),
            ("TABLES", &render_tables(corpus)),
        ],
    )
}

/// The current presentation includes both the styling and the filter that
/// manages column headings. Existing Beta 0.4 exports already have both.
pub(crate) fn has_current_inventory_layout(html: &str) -> bool {
    let block = |open, close| {
        html.split_once(open)
            .and_then(|(_, rest)| rest.split_once(close))
            .map(|(content, _)| content.trim())
    };
    block("<style>", "</style>") == Some(crate::style::inventory_css().trim())
        && block("<script>", "</script>") == Some(INVENTORY_SCRIPT.trim())
        && html.contains("<span>Corpus edition: ")
        && html.contains("<span class=\"count\">Manuscripts: ")
}

/// Render one table per group. Row numbers run across the whole inventory.
fn render_tables(corpus: &CorpusPresentation<'_>) -> String {
    let columns = colgroup();
    let headings = thead();
    let mut tables = String::new();
    let mut append = |label: &str, bodies: &str| {
        fill(
            &mut tables,
            trimmed(GROUP_TABLE),
            &[
                ("LABEL", &escape_html(label)),
                ("COLGROUP", &columns),
                ("THEAD", &headings),
                ("BODIES", bodies),
            ],
        );
    };
    let body = |rows: &str| {
        filled(
            trimmed(INVENTORY_BODY),
            &[("ROWS", rows), ("HEADINGS", &headings)],
        )
    };
    // The empty inventory still shows its column headings.
    if corpus.groups.is_empty() {
        append("Inventory", &body(""));
    }

    let between = separator(INVENTORY_BODY, "ROWS");
    let catalog = crate::cth_titles::Catalog::compiled();
    let mut row_n = 0;
    for group in &corpus.groups {
        let mut bodies = String::new();
        let mut rows = String::new();
        write_group_row(&mut rows, group.label, group.fragments.len(), &catalog);
        for section in group.fragments.chunks(PRINT_SECTION_ROWS) {
            for fragment in section {
                row_n += 1;
                rows.push_str(&between);
                write_item_row(&mut rows, row_n, fragment, fragment.href.as_deref());
            }
            bodies.push_str(&body(&rows));
            rows.clear();
        }
        append(group.label, &bodies);
    }
    tables
}

/// A section heading, and how many manuscripts it stands for.
///
/// The cell spans the table, which is [`COLUMNS`]'s business and not the
/// template's: `colspan` is a hole like any other.
fn write_group_row(
    out: &mut String,
    label: &str,
    count: usize,
    catalog: &crate::cth_titles::Catalog,
) {
    let found = catalog.lookup(cth_of(label));
    fill(
        out,
        trimmed(GROUP_HEADING),
        &[
            ("SPAN", &COLUMNS.len().to_string()),
            ("LABEL", &escape_html(label)),
            ("CTHSTATUS", found.code()),
            ("CTHTITLE", &cth_title_cell(&found)),
            ("COUNT", &count.to_string()),
        ],
    );
}

/// The group's CTH, or `None` for the group of records that have none.
pub(crate) fn cth_of(label: &str) -> Option<&str> {
    (label != crate::parse::MISSING).then_some(label)
}

/// What the heading says after the CTH number.
///
/// A title the catalogue gives this very number is shown as it stands. A
/// parent's title is shown with the words that make it the parent's, so that it
/// is never read as confirmed for the subdivision. Every other status gets a
/// short neutral note in English and no title — nothing is guessed.
///
/// **The result is markup.** `GroupHeading.svelte` renders this hole with
/// `{@html}`, the same arrangement as [`editor_cell`]: the catalogue's text is
/// escaped by [`crate::cth_titles::title_html`], and the only tags are the
/// `<sup>` it writes and the `<span>` written here.
fn cth_title_cell(found: &crate::cth_titles::Match<'_>) -> String {
    use crate::cth_titles::{title_html, Match};
    match found {
        Match::Exact(title) => title_html(title),
        Match::Parent { parent, title } => format!(
            "{}<span class=\"cth-note\"> (title of {})</span>",
            title_html(title),
            escape_html(&parent.to_string())
        ),
        Match::Unassigned => "unassigned in the CTH catalogue".to_string(),
        Match::NotFound => "not in the CTH catalogue".to_string(),
        Match::Ambiguous => "listed more than once in the CTH catalogue".to_string(),
        Match::Missing => "no CTH number".to_string(),
    }
}

fn write_item_row(
    out: &mut String,
    row_n: usize,
    fragment: &FragmentPresentation<'_>,
    href: Option<&str>,
) {
    // Which name a manuscript is listed under is [`crate::presentation`]'s
    // decision, made once for every document rather than here.
    let rec = fragment.record;
    let title = escape_html(fragment.display_name);
    // A link where there is one, the bare name where there is not. The cell's
    // text is the same either way, which is what the search reads. One link
    // per manuscript, on its name, at its PDF or at its XML as the
    // presentation decided (owner's decision of 2026-10-19).
    let title = match href {
        Some(href) => filled(
            trimmed(MANUSCRIPT_LINK),
            &[("HREF", &escape_html(href)), ("TITLE", &title)],
        ),
        None => title,
    };
    fill(
        out,
        trimmed(MANUSCRIPT_ROW),
        &[
            ("NUMBER", &row_n.to_string()),
            ("TITLE", &title),
            ("LANG", &escape_html(&rec.lang)),
            ("CORPUS", &escape_html(&rec.corpus)),
            ("EDITOR", &editor_cell(&rec.authorship)),
            ("YEAR", &escape_html(&rec.year)),
        ],
    );
}

/// The editor's name as the document wrote it, and after it — out of sight —
/// the corpus's other spellings of the same person.
///
/// The search reads a row's text, so a spelling written into the row is a
/// spelling the search finds, and the script needs to know nothing about
/// editors. Which spellings name one scholar is
/// [`crate::presentation::EDITOR_ALIASES`], a fact about the corpus and not
/// about the table; it was in the client script until 2026-09-06, where the
/// crate could neither state it nor check it.
///
/// `hidden` rather than a class: it costs no stylesheet rule, and the user
/// agent's own rule is not something a later edit to the sheet can undo by
/// accident. The leading space keeps the hidden name from running into the
/// visible one in the row's text, where `DS` and `Daniel Schwemer` would
/// otherwise read as one word.
///
/// **The name is escaped, and that is the whole of why the cell may carry
/// markup at all.** `ManuscriptRow.svelte` renders this hole with
/// `{@html editor}`, so whatever leaves here is written into the document as
/// markup rather than as text. Two kinds of string meet in this function and
/// they are not equally trustworthy: the `<span>` is written here, and the
/// name comes out of an archive. The archive's half goes through
/// [`escape_html`] first — as does the spelling, though that one is this
/// crate's own constant and could not be anything else.
///
/// The danger is not theoretical. 206 documents of this corpus carry markup
/// where none belongs (specification 4.13), and a bare `<` inside an attribute
/// value occurs in documents the parser accepts without a word. An editor
/// field is read out of such a document like any other. Anything added to this
/// cell later is trusted by the renderer the same way, so it has to earn it
/// the same way.
fn editor_cell(editor: &str) -> String {
    let mut cell = escape_html(editor);
    for spelling in crate::presentation::other_spellings(editor) {
        cell.push_str("<span hidden> ");
        cell.push_str(&escape_html(spelling));
        cell.push_str("</span>");
    }
    cell
}

/// The line under the title that says when the document was written.
///
/// Omitted when the caller has no timestamp to give. A package is rebuilt from
/// the same archive and has to come out the same every time, and a clock
/// reading in the document would be the one thing that never did.
fn generated_line(generated_at: &str) -> String {
    if generated_at.is_empty() {
        return String::new();
    }
    filled(
        trimmed(GENERATED_LINE),
        &[("GENERATED", &escape_html(generated_at))],
    )
}

/// The fragments of one template, one per column, joined as the document asks.
fn per_column(template: &str, hole: &str, entry: impl Fn(&Column) -> String) -> String {
    let between = separator(template, hole);
    let mut out = String::new();
    for column in &COLUMNS {
        if !out.is_empty() {
            out.push_str(&between);
        }
        out.push_str(&entry(column));
    }
    out
}

/// What each column holds, spelled out above the table.
fn legend(saved: bool) -> String {
    per_column(DOCUMENT, "LEGEND", |column| {
        let description = match (saved, column.head) {
            (true, "Editor") => "name in the saved inventory; may refer to later work",
            (true, "Year") => {
                "year in the saved inventory; may reflect creation or revision of the record"
            }
            _ => column.legend,
        };
        filled(
            trimmed(LEGEND_ENTRY),
            &[("HEAD", column.head), ("LEGEND", description)],
        )
    })
}

/// The column widths.
fn colgroup() -> String {
    per_column(GROUP_TABLE, "COLGROUP", |column| {
        filled(trimmed(COLUMN_WIDTH), &[("CLASSNAME", column.class)])
    })
}

/// The column headings.
fn thead() -> String {
    per_column(GROUP_TABLE, "THEAD", |column| {
        filled(
            trimmed(COLUMN_HEADING),
            &[("HEAD", column.head), ("CLASSNAME", column.class)],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::MISSING;

    fn rec(
        sigla: &str,
        cth: Option<&str>,
        cth_num: u32,
        auth: &str,
        year: &str,
    ) -> ManuscriptRecord {
        let title = match cth {
            Some(c) => format!("{sigla} · {c}"),
            None => sigla.to_string(),
        };
        ManuscriptRecord {
            title,
            sigla: sigla.into(),
            cth: cth.map(std::string::ToString::to_string),
            cth_num,
            authorship: auth.into(),
            year: year.into(),
            lang: "Hit".into(),
            inv: "—".into(),
            corpus: "HFR".into(),
        }
    }

    #[test]
    fn escapes_dangerous_characters() {
        let s = escape_html("a<b>&\"c'");
        assert!(s.contains("&lt;"));
        assert!(s.contains("&gt;"));
        assert!(s.contains("&amp;"));
        assert!(s.contains("&quot;"));
        assert!(s.contains("&#39;"));
    }

    #[test]
    fn groups_same_cth_together() {
        let records = vec![
            rec("KBo 2", Some("CTH 547"), 547, "A", "2020"),
            rec("KBo 1", Some("CTH 547"), 547, "B", "2019"),
            rec("KUB 1", Some("CTH 100"), 100, "C", "2018"),
        ];
        // Pretend already sorted by cth_num then sigla
        let mut records = records;
        records.sort_by(|a, b| {
            a.cth_num
                .cmp(&b.cth_num)
                .then_with(|| a.sigla.cmp(&b.sigla))
        });
        let html = render_html(&records, "src", "now");
        assert!(html.contains("class=\"group\""));
        assert!(html.contains("CTH 100"));
        assert!(html.contains("CTH 547"));
        assert!(html.contains("Groups (CTH): 2"));
        // CTH 100 section before 547
        let p100 = html.find("CTH 100").unwrap();
        let p547 = html.find("CTH 547").unwrap();
        assert!(p100 < p547);
        // Within 547, KBo 1 before KBo 2 (sigla)
        let k1 = html.find("KBo 1").unwrap();
        let k2 = html.find("KBo 2").unwrap();
        assert!(k1 < k2);
        // Group rows use siglum only, not full "· CTH"
        assert!(!html.contains("KBo 1 · CTH"));
    }

    /// **The standalone inventory links nothing**, as before: no folder is
    /// behind it, so every name is bare, and there is no `PDF` either.
    #[test]
    fn the_standalone_inventory_has_bare_names_and_no_link() {
        let records = vec![
            rec("KBo 1", Some("CTH 1"), 1, "SG", "2020"),
            rec("KBo 2", Some("CTH 1"), 1, "SG", "2020"),
        ];
        let html = render_html(&records, "src", "now");
        assert!(!html.contains("<a "), "a link without a folder behind it");
        assert!(!html.contains("href="));
        assert!(html.contains("<td>KBo 1</td>") && html.contains("<td>KBo 2</td>"));
        assert!(!html.contains("PDF"));
    }

    #[test]
    fn html_contains_structure_and_rows() {
        let records = vec![
            rec("KBo 1", Some("CTH 1"), 1, "SG", "2020"),
            ManuscriptRecord {
                title: "X <script>alert(1)</script>".into(),
                sigla: "X <script>alert(1)</script>".into(),
                cth: None,
                cth_num: u32::MAX,
                authorship: MISSING.into(),
                year: "2019".into(),
                lang: "Hit".into(),
                inv: "—".into(),
                corpus: "HFR".into(),
            },
        ];
        let html = render_html(&records, "Zenodo 20328284", "2026-08-10 12:00:00");
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("Thesaurus Linguarum Hethaeorum Digitalis"));
        assert!(html.contains("#fafafa"));
        assert!(html.contains("system-ui"));
        assert!(html.contains("KBo 1"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("<script>alert"));
        assert!(html.contains("Manuscripts: 2"));
        assert!(html.contains("Zenodo 20328284"));
        assert!(html.contains("class=\"num\">1</td>"));
    }

    /// **The editor's name is corpus text, and it is escaped like any other.**
    ///
    /// This cell is the one place where the crate puts markup of its own beside
    /// a field read out of an archive, so the two have to be told apart here
    /// rather than assumed apart. The `<span>` is written by
    /// [`editor_cell`]; everything that came from a document goes through
    /// [`escape_html`] first, including the name that a hidden spelling would
    /// be attached to.
    ///
    /// Not a hypothetical class. 206 documents of this corpus carry markup
    /// where none belongs, and a bare `<` inside an attribute value occurs in
    /// documents the parser accepts without a word — see specification 4.13.
    /// The inventory renders the field with `{@html editor}` on the Svelte side,
    /// so a raw `<` reaching it would be executed rather than shown.
    #[test]
    fn an_editor_name_out_of_the_archive_is_escaped_like_any_other_field() {
        let hostile = "<script>alert(1)</script>";
        let records = vec![rec("KBo 1", Some("CTH 1"), 1, hostile, "2020")];

        let html = render_html(&records, "src", "now");

        assert!(
            !html.contains("<script>alert"),
            "markup out of the archive reached the document unescaped"
        );
        assert!(
            html.contains("<td>&lt;script&gt;alert(1)&lt;/script&gt;</td>"),
            "the editor cell is not the escaped name and nothing else"
        );
    }

    /// A hostile name is not an editor the corpus spells two ways, and it gets
    /// no hidden spelling — but the escaping does not depend on that, and the
    /// spellings themselves are the crate's own constants rather than archive
    /// text.
    #[test]
    fn a_hidden_spelling_is_added_to_an_escaped_name_and_nowhere_else() {
        let ds = render_html(
            &[rec("KBo 1", Some("CTH 1"), 1, "DS", "2020")],
            "src",
            "now",
        );
        assert!(ds.contains("<td>DS<span hidden> Daniel Schwemer</span></td>"));

        let hostile = render_html(
            &[rec("KBo 1", Some("CTH 1"), 1, "DS<b>", "2020")],
            "src",
            "now",
        );
        assert!(
            hostile.contains("<td>DS&lt;b&gt;</td>"),
            "a name that only starts like a known spelling is not that editor"
        );
        assert!(!hostile.contains("<span hidden>"));
    }

    /// **Every hole a document fills is escaped, and each one is checked.**
    ///
    /// The editor's cell was asked first because it is the one the crate writes
    /// markup into. The rest of the row is filled the same way and from the
    /// same archive, so the same question belongs to all of them, and the
    /// answer had been read out of the code rather than demanded of it.
    ///
    /// One record whose every field carries markup, and the assertions name the
    /// cells one by one rather than scanning the page for something bad: a page
    /// that lost a cell entirely would pass a scan and fail here.
    ///
    /// `<b>`, `<i>`, `<em>` and `<u>` are used rather than `<script>` because
    /// the document has a script of its own, and an assertion that the page
    /// holds no `<script` would be about the inventory rather than about the
    /// corpus.
    #[test]
    fn every_field_of_a_record_reaches_the_document_escaped() {
        let records = vec![ManuscriptRecord {
            title: "KBo <b>1</b> · CTH 5".into(),
            sigla: "KBo <b>1</b>".into(),
            cth: Some("CTH 5<u>".into()),
            cth_num: 5,
            authorship: "AB<i>".into(),
            year: "2020'<".into(),
            lang: "Hit<em>".into(),
            inv: "—".into(),
            corpus: "HFR\"&".into(),
        }];

        let html = render_html(&records, "Zenodo 20328284 <b>", "2026-08-10 12:00:00 <b>");

        // The row, cell by cell, in the order `COLUMNS` names them.
        assert!(html.contains("<td class=\"num\">1</td>"), "the ordinal");
        assert!(
            html.contains("<td>KBo &lt;b&gt;1&lt;/b&gt;</td>"),
            "the siglum"
        );
        assert!(html.contains("<td>Hit&lt;em&gt;</td>"), "the languages");
        assert!(html.contains("<td>HFR&quot;&amp;</td>"), "the series");
        assert!(html.contains("<td>AB&lt;i&gt;</td>"), "the editor");
        assert!(
            html.contains("<td class=\"year\">2020&#39;&lt;</td>"),
            "the year"
        );

        // The heading above it, and the two lines the page says about itself.
        assert!(
            html.contains("<span class=\"group-label\">CTH 5&lt;u&gt;</span>"),
            "the group label"
        );
        assert!(
            html.contains("Zenodo 20328284 &lt;b&gt;"),
            "the source line"
        );
        assert!(
            html.contains("2026-08-10 12:00:00 &lt;b&gt;"),
            "the generated line"
        );

        // And nothing of it arrived as markup.
        for tag in ["<b>", "</b>", "<i>", "<em>", "<u>"] {
            assert!(
                !html.contains(tag),
                "{tag} out of the archive reached the document as markup"
            );
        }
    }

    /// **The renderer escapes the address too, and not only whoever built it.**
    ///
    /// Every href in the package today comes from `naming::href`, which
    /// percent-encodes everything outside the unreserved set — a quotation mark
    /// cannot survive it, and `a_siglum_carrying_markup_reaches_neither_the_link_text_nor_its_address`
    /// proves that end to end. That makes the `escape_html` this renderer puts
    /// on the address a second belt, and a second belt nothing pulls is one
    /// nobody would notice losing: removed on 2026-09-08, all 452 tests stayed
    /// green. The title's own escaping, asked the same way, took five of them
    /// down.
    ///
    /// So the belt is asked for directly. `FragmentPresentation::href` is a
    /// plain `String` on a public struct, and a caller may one day fill it from
    /// somewhere other than `naming::href`; what this renderer promises is that
    /// whatever arrives there cannot end the attribute early. The address here
    /// is deliberately one that percent-encoding would never produce.
    #[test]
    fn an_address_that_was_not_percent_encoded_cannot_end_its_attribute() {
        let record = rec("KBo 1", Some("CTH 5"), 5, "AA", "2020");
        let corpus = CorpusPresentation {
            source: "Zenodo 20328284",
            groups: vec![crate::presentation::GroupPresentation {
                label: "CTH 5",
                fragments: vec![FragmentPresentation {
                    display_name: "KBo 1",
                    href: Some("./a.xml\" onload=\"boom".into()),
                    record: &record,
                }],
            }],
        };

        let html = render_linked_html(&corpus, "2026-09-08 00:00:00", None);

        assert!(
            !html.contains("onload=\"boom"),
            "the address ended its attribute early and left an event handler behind"
        );
        assert!(
            html.contains("&quot; onload=&quot;boom"),
            "the address is escaped where it stands"
        );
    }

    /// The credit belongs to the corpus, not to the rows, so it is there for an
    /// inventory of nothing just as much as for a full one.
    #[test]
    fn the_corpus_authors_are_credited_under_the_title() {
        let edition =
            crate::editions::known_digest(crate::download::ZENODO_ZIP_MD5).expect("reference");
        let html = render(
            &CorpusPresentation::plain(&[], &edition.citation()),
            "now",
            Some(&edition),
        );
        assert!(
            html.contains(&format!(
                "<span>Corpus creators: {}</span>",
                edition.authors()
            )),
            "the summary block does not credit the corpus authors"
        );
    }

    #[test]
    fn beta_editions_share_the_inventory_layout() {
        let records = [
            rec("KBo 3.22", Some("CTH 1"), 1, "Henry J.A. Lewis", "2025"),
            rec("KBo 12.3", Some("CTH 2"), 2, "A", "2016"),
        ];
        let corpus = CorpusPresentation::plain(&records, "");
        let [beta03, beta04] = [
            (crate::download::ZENODO_ZIP_MD5, "0.3 (2026-05-21)"),
            ("a31a1ac9808ac77432466a910ed85969", "0.4 (2026-11-19)"),
        ]
        .map(|(digest, version)| {
            let edition = crate::editions::known_digest(digest).expect("published edition");
            let html = render(&corpus, "", Some(&edition));
            let caption = format!(
                "<span>Corpus edition: Thesaurus Linguarum Hethaeorum digitalis (TLHdig) Beta Version {version}</span>"
            );
            assert!(html.contains(&caption));
            assert!(html.contains("<span>Corpus creators: "));
            assert!(html.contains("Manuscripts: 2"));
            assert_eq!(html.matches("<table aria-label=").count(), 2);
            html.replacen(&caption, "<span>Corpus edition:</span>", 1)
        });
        assert_eq!(beta03, beta04, "the edition caption is the only difference");
    }

    #[test]
    fn each_cth_table_names_its_group_and_keeps_the_global_row_numbers() {
        let html = render_html(
            &[
                rec("KBo 1", Some("CTH 1"), 1, "A", "2020"),
                rec("KBo 2", Some("CTH 1"), 1, "A", "2020"),
                rec("KBo 3", Some("CTH 2"), 2, "B", "2021"),
            ],
            "src",
            "",
        );
        let tables: Vec<_> = html.split("<table ").skip(1).collect();
        assert_eq!(tables.len(), 2);
        for (table, (label, numbers)) in
            tables.iter().zip([("CTH 1", &[1, 2][..]), ("CTH 2", &[3])])
        {
            let (table, _) = table.split_once("</table>").expect("complete CTH table");
            assert!(table.starts_with(&format!("aria-label=\"{label}\"")));
            let (screen_table_head, _) = table.split_once("</thead>").expect("complete header");
            assert_eq!(
                screen_table_head.matches("<th scope=\"col\"").count(),
                COLUMNS.len()
            );
            assert_eq!(table.matches("class=\"group\"").count(), 1);
            let actual: Vec<_> = table
                .split("<td class=\"num\">")
                .skip(1)
                .map(|cell| cell.split_once('<').expect("complete cell").0)
                .collect();
            assert_eq!(
                actual,
                numbers.iter().map(usize::to_string).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn long_groups_keep_each_print_section_labeled_and_each_document_in_order() {
        let count = PRINT_SECTION_ROWS * 2 + 1;
        let records: Vec<_> = (1..=count)
            .map(|n| {
                rec(
                    &format!("KBo {n:03}"),
                    Some("CTH 547"),
                    547,
                    "Editor",
                    "2023",
                )
            })
            .collect();
        let html = render_html(&records, "src", "");
        let mut next = 1;
        let mut sizes = Vec::new();
        for body in html.split("<tbody>").skip(1) {
            let (rows, _) = body.split_once("</tbody>").expect("complete section");
            let (documents, headings) = rows
                .split_once("<tr class=\"print-columns\"")
                .expect("print headings");
            assert!(headings.contains(&thead()));
            let start = next;
            for cell in documents.split("<td class=\"num\">").skip(1) {
                assert_eq!(
                    cell.split_once('<').expect("ordinal cell").0,
                    next.to_string()
                );
                next += 1;
            }
            sizes.push(next - start);
        }
        assert_eq!(sizes, [PRINT_SECTION_ROWS, PRINT_SECTION_ROWS, 1]);
        assert_eq!(next - 1, count);
    }

    #[test]
    fn empty_table_still_valid() {
        let html = render_html(&[], "src", "now");
        assert!(html.contains("Manuscripts: 0"));
        assert!(html.contains("<tbody>"));
        assert!(html.contains("Groups (CTH): 0"));
    }

    /// Folding is what the group headings are for, so every heading has to be
    /// a control — not a row that happens to have a click handler attached to
    /// it somewhere in the script.
    /// One heading, written against a catalogue the test states.
    fn heading(label: &str, snapshot: &str) -> String {
        let catalog = crate::cth_titles::Catalog::parse(snapshot).expect("test snapshot");
        let mut out = String::new();
        write_group_row(&mut out, label, 3, &catalog);
        out
    }

    /// The part of a heading after the number.
    fn title_span(heading: &str) -> &str {
        let at = heading
            .find("<span class=\"group-title\"")
            .expect("a title span");
        let end = heading[at..]
            .find("<span class=\"group-count\"")
            .expect("then the count")
            + at;
        &heading[at..end]
    }

    #[test]
    fn a_heading_carries_a_short_catalogue_title_after_its_number() {
        let h = heading("CTH 1", "CTH 1\ttitle\tProclamation of Anitta\n");
        assert!(
            h.contains("<span class=\"group-label\">CTH 1</span>"),
            "{h}"
        );
        assert_eq!(
            title_span(&h),
            "<span class=\"group-title\" data-cth=\"exact\">Proclamation of Anitta</span>"
        );
    }

    #[test]
    fn a_long_title_with_diacritics_is_written_whole_and_verbatim() {
        let t = "Instructions of Arnuwanda I and Ašmunikkal for the dignitaries, with Ḫattušili’s and Tutḫaliya’s additions and the list of the lords of Šapinuwa";
        let h = heading("CTH 260", &format!("CTH 260\ttitle\t{t}\n"));
        assert!(title_span(&h).contains(t), "{h}");
    }

    #[test]
    fn a_superscript_stays_superscript_and_is_the_only_markup() {
        let h = heading(
            "CTH 231",
            "CTH 231\ttitle\tLists of administrators (<sup>LÚ</sup>AGRIG)\n",
        );
        assert_eq!(
            title_span(&h),
            "<span class=\"group-title\" data-cth=\"exact\">Lists of administrators (<sup>LÚ</sup>AGRIG)</span>"
        );
    }

    #[test]
    fn a_title_with_markup_characters_is_escaped() {
        let h = heading("CTH 5", "CTH 5\ttitle\tTreaty A & B \"C\" 'D'\n");
        assert!(
            title_span(&h).contains("Treaty A &amp; B &quot;C&quot; &#39;D&#39;"),
            "{h}"
        );
        // A bare `<` cannot enter the snapshot at all: the reader refuses it.
        assert!(crate::cth_titles::Catalog::parse("CTH 5\ttitle\ta <b> c\n").is_err());
        // And whatever the catalogue text holds between superscript tags is escaped too.
        assert_eq!(
            crate::cth_titles::title_html("<sup>x&y</sup>"),
            "<sup>x&amp;y</sup>"
        );
    }

    #[test]
    fn a_subdivision_the_catalogue_lists_gets_its_own_title() {
        let h = heading(
            "CTH 12.1",
            "CTH 12\ttitle\tParent\nCTH 12.1\ttitle\tChild\n",
        );
        assert_eq!(
            title_span(&h),
            "<span class=\"group-title\" data-cth=\"exact\">Child</span>"
        );
    }

    #[test]
    fn a_subdivision_it_does_not_list_shows_its_parents_title_marked_as_such() {
        let h = heading(
            "CTH 12.1",
            "CTH 12\ttitle\tThe Anatolian campaigns of Muršili I\n",
        );
        assert_eq!(
            title_span(&h),
            "<span class=\"group-title\" data-cth=\"parent\">The Anatolian campaigns of Muršili I\
             <span class=\"cth-note\"> (title of CTH 12)</span></span>"
        );
    }

    #[test]
    fn the_statuses_without_a_title_get_a_short_neutral_note() {
        let catalog =
            "CTH 1\ttitle\tA\nCTH 5\ttitle\tOne\nCTH 5\ttitle\tTwo\nCTH 15\tunassigned\t\n";
        for (label, status, note) in [
            (crate::parse::MISSING, "missing", "no CTH number"),
            ("CTH 2", "not_found", "not in the CTH catalogue"),
            (
                "CTH 5",
                "ambiguous",
                "listed more than once in the CTH catalogue",
            ),
            ("CTH 15", "unassigned", "unassigned in the CTH catalogue"),
        ] {
            assert_eq!(
                title_span(&heading(label, catalog)),
                format!("<span class=\"group-title\" data-cth=\"{status}\">{note}</span>"),
                "{label}"
            );
        }
    }

    #[test]
    fn the_whole_inventory_titles_its_groups_from_the_compiled_snapshot() {
        let records = vec![rec("KBo 1", Some("CTH 409"), 409, "A", "2020")];
        let html = render_html(&records, "src", "now");
        assert!(
            html.contains(
                "<span class=\"group-title\" data-cth=\"exact\">Rituals of Tunnawiya</span>"
            ),
            "the snapshot in the tree names CTH 409"
        );
    }

    #[test]
    fn every_group_heading_is_a_button_the_keyboard_can_reach() {
        let records = vec![
            rec("KBo 1", Some("CTH 1"), 1, "A", "2020"),
            rec("KUB 9", Some("CTH 547"), 547, "B", "2021"),
        ];
        let html = render_html(&records, "src", "now");

        assert_eq!(
            html.matches("<button type=\"button\" class=\"group-toggle\" aria-expanded=\"true\">")
                .count(),
            2,
            "one control per CTH group, open by default"
        );
        assert_eq!(
            html.matches("class=\"chevron\"").count(),
            2,
            "each heading shows which way it is folded"
        );
        assert!(
            html.contains("id=\"fold-all\""),
            "the toolbar carries the fold-everything control"
        );
        assert_eq!(
            html.matches(&format!("colspan=\"{}\"", COLUMNS.len()))
                .count(),
            2,
            "a heading spans the table, however many columns it has"
        );
    }

    /// The legend, the column widths and the headings are generated from one
    /// list, so a column cannot appear in two of the three and be missing from
    /// the last — which is what writing them out separately allowed.
    #[test]
    fn every_column_appears_in_all_three_places() {
        let html = render_html(&[], "src", "now");
        for column in &COLUMNS {
            assert!(
                html.contains(&format!(
                    "<th scope=\"col\" class=\"{}\">{}</th>",
                    column.class, column.head
                )),
                "no heading for {}",
                column.head
            );
            assert!(
                html.contains(&format!("<col class=\"{}\"/>", column.class)),
                "no colgroup entry for {}",
                column.class
            );
            assert!(
                html.contains(&format!("<span class=\"d\">{}</span>", column.legend)),
                "no legend entry for {}",
                column.head
            );
        }
    }

    /// Every hole the frontend left is one this file fills.
    ///
    /// The templates and the substitutions are two lists of names that have to
    /// agree, kept apart by a language boundary and by a build; nothing but this
    /// notices when one of them is renamed. What it would otherwise cost is a
    /// document that is valid, opens, and has a sentence missing from it.
    #[test]
    fn no_placeholder_survives_into_a_document() {
        let records = vec![rec("KBo 1", Some("CTH 1"), 1, "A", "2020")];
        for generated in ["", "2026-08-10 12:00:00"] {
            let html = render_html(&records, "src", generated);
            assert!(
                !html.contains(FENCE),
                "an unfilled placeholder reached the document: {:?}",
                html.split(FENCE).nth(1)
            );
        }
    }

    /// The document decides how its own lists are laid out, and this reads that
    /// decision off it rather than repeating it.
    #[test]
    fn a_list_is_joined_the_way_the_document_asks() {
        assert_eq!(separator("<tbody>@@ROWS@@</tbody>", "ROWS"), "");
        assert_eq!(separator("  <p>\n    @@ROWS@@\n  </p>", "ROWS"), "\n    ");
        assert_eq!(separator("<p>@@OTHER@@</p>", "ROWS"), "");
    }

    /// A value is written out as it stands. The corpus is other people's text,
    /// and text that happens to look like a placeholder is still text.
    #[test]
    fn a_value_that_looks_like_a_placeholder_is_not_one() {
        let mut out = String::new();
        fill(&mut out, "<td>@@TITLE@@</td>", &[("TITLE", "@@ROWS@@")]);
        assert_eq!(out, "<td>@@ROWS@@</td>");
    }
}
