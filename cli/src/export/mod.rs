//! Export the corpus as a standalone folder: an inventory, one directory per
//! CTH group, and the manuscripts of that group inside it.
//!
//! The package opens from the filesystem with no server and no network: the
//! inventory links to its neighbours with relative URLs, so moving the whole
//! folder somewhere else keeps every link working.
//!
//! The work divides by what it touches, and the files follow the division:
//!
//! * [`counts`] reads a finished package back — how many, and how spread;
//! * [`naming`] decides where a document goes — strings in, paths out;
//! * [`normalize`] turns one archive document into the one that ships;
//! * [`inventory`] writes the page and reads its links back;
//! * [`validate`](mod@validate) checks a finished package against the model it came from;
//! * this module owns the pipeline, and is the only part that opens a file –
//!   together with `staging`, which holds a build until it is published and
//!   puts things back when it is not.
//!
//! Everything above that line is pure, which is what lets a synthetic archive
//! of four documents exercise the same code the 24 000-manuscript corpus does.

mod completion;
pub mod counts;
mod documents;
pub mod inventory;
mod lock;
pub mod manifest;
pub mod naming;
pub mod normalize;
#[cfg(test)]
mod package_ceiling_tests;
pub mod pdf;
mod reader_inventory;
mod recovery;
pub use reader_inventory::reader_inventory_html;
pub use recovery::reader_paths;
mod staging;
#[cfg(test)]
mod target_metadata_tests;
pub mod validate;
pub mod verify;

use documents::{Document, PackageDocuments};

pub use counts::{count_package, spread, CountError, GroupSize, PackageCounts, Spread};
pub use inventory::{hrefs, render_package_inventory};
pub use manifest::{render_manifest, FontContract, XmlReport};
pub use naming::{
    dir_component, href, output_path, path_component, pdf_path, percent_decode, resolve,
};
pub use normalize::{normalize_document, normalize_into};
pub use pdf::PdfState;
pub use validate::{validate, Validation};

use crate::error::{ArunaError, Result};
use crate::job::{Job, Phase};
use crate::order::sort_by_display_order;
use staging::{staging_name, sweep_abandoned_staging, Replaced, Staging};

use crate::parse::{
    entry_name, group_label, is_manuscript_xml, looks_like_manuscript, parse_manuscript,
};
use crate::parse::{ManuscriptRecord, HEADER_READ_LIMIT};
use crate::progress::Event;
use std::collections::HashMap;
#[cfg(not(test))]
use std::fs::symlink_metadata as read_target_metadata;
use std::fs::{self, File};
use std::io::{BufReader, Read, Write as _};
use std::path::{Path, PathBuf};
#[cfg(test)]
use target_metadata_tests::read_target_metadata;
use zip::ZipArchive;

/// Neutral name for an unidentified local archive and previously unversioned libraries.
pub const PACKAGE: &str = "TLHdig";
/// Name used by Aruna through 3.1.1, still openable in place.
pub const LEGACY_PACKAGE: &str = "TLHdig_Beta_0.3";

/// The machine-readable model of the package.
pub const MANIFEST: &str = "manifest.json";

/// Whether `name` is one of the four files the package carries at its root.
///
/// The validator's walk and its refusal to overwrite a stranger's folder each
/// listed these independently, and this very pair had to be extended by hand in
/// both places when the manifest arrived. One list, asked twice.
///
/// Four since 2026-09-17: the inventory, the manifest, and the font the
/// inventory draws `U+100000` with together with the terms that font is
/// distributed under. The font is here because the page is read on a machine
/// that has never heard of it — see [`crate::fonts`] — and the terms are here
/// because they are a condition of carrying it, not a courtesy.
pub(crate) fn is_root_file(name: &str, inventory: &str) -> bool {
    root_files(inventory).contains(&name)
}

/// Те же пять файлов списком.
///
/// `is_root_file` отвечает о файле, который уже нашли; валидатору нужен
/// список, потому что «терпеть файл» и «требовать файл» – два разных вопроса,
/// и второго до 18.09.2026 не задавал никто: пакет без шрифта и без текста его
/// условий читался заново как целый.
pub const ROOT_FILES: [&str; 5] = root_files(crate::paths::OUTPUT_FILE_NAME);

const fn root_files(inventory: &str) -> [&str; 5] {
    [
        inventory,
        MANIFEST,
        crate::fonts::PACKAGED_FONT,
        crate::fonts::PACKAGED_TERMS,
        crate::cth_titles::PACKAGED_TERMS,
    ]
}

/// The most one document may be, inflated.
///
/// A ZIP entry states its uncompressed size and the reader believes it, so a
/// small archive can hold a very large document: measured, a 398 KiB archive
/// carrying one 400 MiB entry took peak memory to 834 MiB — twice the document,
/// because the raw bytes and the normalised copy are both live while it is
/// written.
///
/// The largest manuscript in this corpus is 0.86 MiB and the median is 5.5 KiB,
/// so 64 MiB is seventy times the biggest real document. It is a ceiling on
/// memory, not a judgement about scholarship: an entry past it is refused by
/// name rather than read.
pub const MAX_DOCUMENT: u64 = 64 * 1024 * 1024;

/// The most a whole package may be.
///
/// [`MAX_DOCUMENT`] bounds one document and [`crate::archive::MAX_ENTRIES`]
/// bounds how many there are; neither bounds their sum, and the product of the
/// two is thirty terabytes. An archive of many documents each comfortably under
/// the per-document limit passes both and still fills the reader's disk — the
/// failure being a full disk in `~/Downloads`, reported as an I/O error from
/// whichever write happened to be last.
///
/// Including PDFs and root files, the TLHdig Beta 0.3 package totals about
/// 1.30 GiB. Eight GiB is roughly six times that size. Raising the ceiling
/// for a future corpus edition should be a deliberate decision.
pub(crate) const MAX_PACKAGE: u64 = 8 * 1024 * 1024 * 1024;

/// How often the write pass says how many documents are out.
///
/// Only a sink drawing a window reads these; [`crate::progress::Stderr`] drops
/// them. Batched by count rather than by time, which is the other half of the
/// decision `docs/FRONTEND-CONTRACT.md` §3 asks to be stated: the write is
/// bounded work with a known total, so a count is a fraction of something,
/// where an interval would only say how fast the disk is. Five hundred puts the
/// present corpus at forty-eight events — enough that a bar moves several times
/// a second over six seconds, few enough that the IPC costs nothing. One per
/// document would be 23 936 round trips, which the same section forbids by name.
const DOCUMENTS_PER_TICK: usize = 500;

/// The size including the next file may equal the limit.
fn within_package_ceiling(projected: u64, limit: u64) -> Result<()> {
    if projected > limit {
        return Err(ArunaError::ExportPackageTooLarge {
            written: projected,
            limit,
        });
    }
    Ok(())
}

/// Counts bytes written across all XML, PDF and root files in one package.
struct PackageBytes {
    written: u64,
    limit: u64,
}

impl PackageBytes {
    /// An empty package that may hold `limit` bytes: [`MAX_PACKAGE`], except
    /// where a test asks what happens at the edge.
    fn within(limit: u64) -> Self {
        PackageBytes { written: 0, limit }
    }

    /// Checks the projected size before calling `write` to create the file.
    /// Counts the file only after a successful write. Overflow is reported as `u64::MAX`.
    fn write(&mut self, len: usize, write: impl FnOnce() -> Result<()>) -> Result<()> {
        let projected = u64::try_from(len)
            .ok()
            .and_then(|len| self.written.checked_add(len))
            .ok_or(ArunaError::ExportPackageTooLarge {
                written: u64::MAX,
                limit: self.limit,
            })?;
        within_package_ceiling(projected, self.limit)?;
        write()?;
        self.written = projected;
        Ok(())
    }
}

/// A record and the archive entry it was parsed from.
///
/// The record alone cannot say where a document came from — `ManuscriptRecord`
/// has no path in it, by design, because the inventory never needed one. The
/// export does, so it carries the two together rather than widening the model.
#[derive(Debug, Clone)]
pub struct Fragment {
    pub record: ManuscriptRecord,
    /// Path inside the archive: what the document is read from in the second
    /// pass, and what names it if two documents collide.
    pub source: String,
}

/// A fragment placed in the package: where it goes and what it is called there.
#[derive(Debug, Clone)]
pub struct Placed {
    pub relative: PathBuf,
    /// The siglum as a reader sees it, which the file name may have escaped.
    pub label: String,
}

/// The key two paths collide under.
///
/// **Case-folded, because the filesystem this package is written to usually is.**
/// APFS is case-insensitive by default and so is the Windows one; `KBo 1.xml`
/// and `KBo 1.XML` are one file there and two on ext4. Comparing exact paths
/// meant the export's own model said two documents and the disk held one — and
/// what stopped that from being a silent overwrite was `create_new`, three
/// hundred lines later, reporting `AlreadyExists`. It still stands behind this
/// key for what the key does not fold – APFS takes an NFC and an NFD name for
/// one – and since 2026-09-24 it names that as the collision it is
/// ([`twin_of`]) rather than as an I/O error.
///
/// Folding here decides it in one place instead, for every platform alike: the
/// second document is disambiguated exactly as an exact clash is, so the package
/// a Mac writes and the package a Linux machine writes are the same package.
/// The folding is Unicode `to_lowercase`, not an ASCII one. Every name in this
/// corpus is Latin sigla and digits, where the two answers agree; the wider rule
/// costs nothing and does not surprise the day a name arrives that is neither.
/// It does not touch what is written, only what is compared.
fn collision_key(relative: &Path) -> String {
    relative.to_string_lossy().to_lowercase()
}

/// Decide where every fragment goes, refusing to put two in one place.
///
/// Sigla repeat: 34 pairs share a siglum inside one CTH group, and they are
/// different documents. The second and later get a suffix taken from their
/// archive directory and, if needed, their source filename.
///
/// Placement follows the caller's order. During export, the first document
/// placed at a given path keeps the unsuffixed name.
///
/// A collision that survives that is a build error rather than a file quietly
/// overwritten.
///
/// Only the XML path is checked. There was a second map for the PDF name each
/// document will take, but [`naming::output_path`] always ends a name with
/// `.xml` and [`naming::pdf_path`] only replaces that fixed suffix, so two
/// distinct XML paths cannot become one PDF path: the check could never fire on
/// its own. Because it ran first it did fire — naming the `.pdf` path in every
/// collision error for a clash that was between two `.xml` files. The manifest
/// is still held to distinct PDF names by [`validate()`], which reads them back
/// from the published file rather than trusting the rule.
pub fn place(fragments: &[Fragment]) -> Result<Vec<Placed>> {
    let mut names = PlacementNames::new(fragments.len());
    fragments
        .iter()
        .map(|fragment| names.place(fragment))
        .collect()
}

struct PlacementNames {
    taken: HashMap<String, String>,
    folders: HashMap<String, (String, String)>,
}

impl PlacementNames {
    fn new(count: usize) -> Self {
        Self {
            taken: HashMap::with_capacity(count),
            folders: HashMap::new(),
        }
    }

    fn place(&mut self, fragment: &Fragment) -> Result<Placed> {
        let group = group_label(&fragment.record);
        let base = fragment.record.sigla.as_str();

        // **Two groups whose folders differ only in case are one folder** on
        // APFS and on most disks a package is copied to, and their documents
        // would merge into it silently – the inventory linking each under its
        // own spelling, half the links broken after a copy to Linux (review,
        // 25.09.2026). Decided here, alike on every platform; no two groups of
        // the corpus meet it. What case folding does not see – an NFC and an
        // NFD spelling – the write loop catches on the disk.
        let folder = naming::dir_component(group);
        let (written, first) = self
            .folders
            .entry(folder.to_lowercase())
            .or_insert_with(|| (folder.clone(), fragment.source.clone()));
        if *written != folder {
            return Err(ArunaError::ExportFolderCollision {
                first_group: written.clone(),
                second_group: folder,
                first: first.clone(),
                second: fragment.source.clone(),
            });
        }

        let mut relative = output_path(group, base);
        if self.taken.contains_key(&collision_key(&relative)) {
            let suffix = disambiguator(&fragment.source);
            relative = naming::twin_path(group, base, &suffix);
            if self
                .taken
                .get(&collision_key(&relative))
                .is_some_and(|first| first != &fragment.source)
            {
                // Two source files in one archive folder may carry the same siglum.
                let filename = fragment.source.rsplit('/').next().unwrap_or_default();
                relative = naming::twin_path(group, base, &format!("{suffix}; {filename}"));
            }
        }

        if let Some(first) = self.taken.get(&collision_key(&relative)) {
            return Err(ArunaError::ExportCollision {
                group: group.to_string(),
                fragment: base.to_string(),
                first: first.clone(),
                second: fragment.source.clone(),
                path: relative,
            });
        }
        self.taken
            .insert(collision_key(&relative), fragment.source.clone());
        Ok(Placed {
            relative,
            label: base.to_string(),
        })
    }
}

/// A short, stable tag for one archive entry.
///
/// The directory the document sits in, which is what distinguishes the repeated
/// sigla in this corpus: the same siglum filed once under `CTH 69_XML_HFR` and
/// again under `CTH 69_XML_TLH`.
fn disambiguator(source: &str) -> String {
    let parent = source
        .rsplit_once('/')
        .map(|(head, _)| head)
        .and_then(|head| head.rsplit('/').next())
        .unwrap_or(source);
    path_component(parent)
}

/// How many distinct CTH groups a set of fragments falls into.
///
/// Order-independent, and that is the whole point. This is reported after the
/// headers are read and before anything is sorted, and the corpus files one
/// group under several folders — `CTH 5_XML_HFR` and `CTH 5_XML_TLH` are two
/// places and one group. Counting runs of equal neighbours instead of distinct
/// values answered 826 for a corpus of 663, and the correct figure was printed
/// four lines later by the summary, which is how it was noticed.
fn distinct_groups(fragments: &[Fragment]) -> usize {
    fragments
        .iter()
        .map(|f| group_label(&f.record))
        .collect::<std::collections::HashSet<_>>()
        .len()
}

/// Each CTH group: its label, the records in it, and where they were placed.
///
/// `placed` is built from `records` in order, so a group's run of records lines
/// up with a run of the same length in `placed`. That invariant was re-derived
/// three times — by index arithmetic in the builder, by a shared iterator in the
/// manifest that silently truncated the file if it ran dry, and by a copy of the
/// first in the validator's fixture — which is three ways to get one thing
/// wrong. It is derived here once instead.
///
/// Slicing panics if the two ever stop being parallel. That is the right
/// outcome: it cannot happen from any input, only from a change to this module,
/// and a manifest that quietly describes half a package is worse than a crash.
pub fn group_slices<'a>(
    records: &'a [ManuscriptRecord],
    placed: &'a [Placed],
) -> impl Iterator<Item = (&'a str, &'a [ManuscriptRecord], &'a [Placed])> {
    let mut from = 0usize;
    crate::parse::group_runs(records).map(move |run| {
        let slice = &placed[from..from + run.len()];
        from += run.len();
        (group_label(&run[0]), run, slice)
    })
}

/// What a build did, for the caller to print and for a test to assert on.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Built {
    pub groups: usize,
    pub documents: usize,
    /// The inventory's links to a document: one per document, at its PDF or,
    /// where none was built, at its XML. Counted by the validator over the
    /// package as published.
    pub document_links: usize,
    /// Fragments that needed a suffix because their siglum was already taken.
    pub disambiguated: usize,
    /// Stylesheet instructions the package does without, removed.
    ///
    /// **Instructions, not documents.** One document of TLHdig Beta 0.3 carries
    /// two of them, so the two counts are not the same number: 8 424 against
    /// 8 423. Until 2026-09-10 this field held the second and every label on it
    /// said the first.
    pub stylesheet_dropped: usize,
    /// The PDFs: how many were built beside their XML and how many documents
    /// got none.
    pub pdfs: PdfCount,
}

/// What the PDF phase came to.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PdfCount {
    pub built: usize,
    pub refused: usize,
}

impl PdfCount {
    fn of(states: &[PdfState]) -> Self {
        let built = states.iter().filter(|s| s.built().is_some()).count();
        PdfCount {
            built,
            refused: states.len() - built,
        }
    }
}

/// Build the package under `destination`, and return what it contains.
///
/// The build is validated in a sibling directory and read back under its final
/// name. If read-back fails, publication restores the previous working tree.
/// A failed restore is reported with the original error and leaves recovery
/// copies for the reader.
///
/// `job` hears each stage begin and is asked, between documents, whether to
/// keep going. The build is about two minutes (122 s on the whole corpus on
/// 2026-10-23, 113 s of it the PDF phase), which is long enough for a window
/// to look frozen — and long enough that a person who changed their mind
/// should not have to wait it out.
///
/// A cancelled build publishes nothing. The work happens in a staging
/// directory that removes itself unless it is published, so stopping leaves
/// the working package in place.
///
/// Each document also gets its PDF, set in `fonts` and built between the XML
/// documents and the inventory ([`pdf`]); the inventory links it beside the
/// XML and the manifest names it.
pub fn build(
    zip: &Path,
    destination: &Path,
    source_label: &str,
    fonts: &crate::pdf::Fonts,
    job: &Job<'_>,
) -> Result<Built> {
    build_within(zip, destination, source_label, fonts, job, MAX_PACKAGE).map(|(built, _)| built)
}

/// Export a local archive with provenance determined from the bytes opened for the build.
pub fn build_local(
    zip: &Path,
    destination: &Path,
    fonts: &crate::pdf::Fonts,
    job: &Job<'_>,
) -> Result<Built> {
    build_local_with_path(zip, destination, fonts, job).map(|(built, _)| built)
}

/// Return the exact directory published by this invocation, including when other editions coexist.
pub fn build_local_with_path(
    zip: &Path,
    destination: &Path,
    fonts: &crate::pdf::Fonts,
    job: &Job<'_>,
) -> Result<(Built, PathBuf)> {
    build_within(zip, destination, Origin::Local, fonts, job, MAX_PACKAGE)
}

#[derive(Clone, Copy)]
pub(crate) enum Origin<'a> {
    Label(&'a str),
    Local,
    Zenodo(&'a crate::editions::Edition),
}
impl<'a> From<&'a str> for Origin<'a> {
    fn from(label: &'a str) -> Self {
        Self::Label(label)
    }
}

/// [`build`], with the most the package may hold given: [`MAX_PACKAGE`] for
/// every build there is, and a few bytes where a test stands at the edge.
pub(crate) fn build_within<'a>(
    zip: &Path,
    destination: &Path,
    origin: impl Into<Origin<'a>>,
    fonts: &crate::pdf::Fonts,
    job: &Job<'_>,
    limit: u64,
) -> Result<(Built, PathBuf)> {
    let origin = origin.into();
    let staging = destination.join(staging_name());
    if let Origin::Zenodo(e) = origin {
        validate::check_destination(&destination.join(e.package_name()))?;
    }
    let Headers {
        mut archive,
        digest: archive_digest,
        bytes,
        mut fragments,
        not_manuscripts,
    } = read_headers(zip, job, matches!(origin, Origin::Zenodo(_)))?;
    let local;
    let edition = match origin {
        Origin::Zenodo(edition) => {
            edition.verify_bytes(zip, &archive_digest, bytes)?;
            Some(edition)
        }
        Origin::Local | Origin::Label(_) => {
            local = crate::editions::known_digest(&archive_digest);
            local.as_ref()
        }
    };
    let final_root = destination.join(crate::editions::package_name(edition));
    // A local file is identified by its contents, including when its caller supplied a label.
    if !matches!(origin, Origin::Zenodo(_)) {
        validate::check_destination(&final_root)?;
    }
    let label = match origin {
        Origin::Label(s) => s.to_owned(),
        _ => edition.map_or_else(
            || "Local archive; edition not identified".into(),
            |e| e.citation(),
        ),
    };
    sort_by_display_order(&mut fragments, |f| &f.record);
    let documents = Document::place_all(fragments)?;
    let disambiguated = documents
        .iter()
        .filter(|doc| {
            doc.place.relative != output_path(group_label(&doc.record), &doc.record.sigla)
        })
        .count();

    sweep_abandoned_staging(destination);
    let staging = Staging::fresh(staging)?;

    let source = manifest::Source {
        label: &label,
        archive_md5: &archive_digest,
        not_manuscripts: &not_manuscripts,
    };
    let Staged {
        documents,
        stylesheet_dropped,
    } = stage(
        staging.path(),
        &mut archive,
        documents,
        (&source, edition),
        fonts,
        job,
        &mut PackageBytes::within(limit),
    )?;

    // Validation reads back everything just written; a run cancelled during
    // the write should not spend six more seconds proving it was written.
    job.check(Phase::Validating)?;
    job.report(Event::CheckingPackage);
    let staged = documents.validate_named(
        staging.path(),
        &crate::editions::inventory_name(&final_root),
    )?;
    let published = publish(
        destination,
        final_root.clone(),
        staging,
        &documents,
        staged,
        job,
        edition,
    )?;

    Ok((
        Built {
            groups: documents.groups(),
            documents: documents.len(),
            document_links: published.document_links,
            disambiguated,
            stylesheet_dropped,
            pdfs: documents.pdf_count(),
        },
        final_root,
    ))
}

/// What [`stage`] leaves: the documents as the package holds them, and how
/// many lost a stylesheet instruction on the way.
struct Staged {
    documents: PackageDocuments,
    stylesheet_dropped: usize,
}

/// Every file of the package, written into `staging` in the order the package
/// has always been written: the documents, their PDFs, the inventory, the
/// font and the terms, the manifest. Each goes through `package`, so none is
/// created that the package has no room for.
fn stage(
    staging: &Path,
    archive: &mut ZipArchive<BufReader<File>>,
    mut documents: Vec<Document>,
    provenance: (&manifest::Source<'_>, Option<&crate::editions::Edition>),
    fonts: &crate::pdf::Fonts,
    job: &Job<'_>,
    package: &mut PackageBytes,
) -> Result<Staged> {
    let (source, edition) = provenance;
    job.report(Event::WritingDocuments {
        documents: documents.len(),
    });
    let mut tallies = Tallies::default();
    write_documents(archive, &mut documents, staging, &mut tallies, package, job)?;
    // Read off the tally the manifest publishes rather than counted a second
    // time beside it. Two counters over the same documents are two answers to
    // one question, and these two gave different ones: this number came from a
    // search for the literal `<?xml-stylesheet` — once per document, whether
    // the document carried one instruction or two — while `applied` is filled
    // by `verify::compare`, which names every instruction it actually saw
    // removed. The number the caller prints is now that one.
    let stylesheet_dropped = tallies
        .applied
        .get(&verify::drop_pi("xml-stylesheet"))
        .copied()
        .unwrap_or(0);

    let documents = pdf::write_pdfs(staging, documents, fonts, package, job)?;
    write_root_file(
        staging,
        &crate::editions::edition_inventory(edition),
        documents.inventory(source.label, edition).as_bytes(),
        package,
    )?;
    write_root_files(staging, package)?;
    write_root_file(
        staging,
        MANIFEST,
        documents.manifest(source, &tallies, edition).as_bytes(),
        package,
    )?;
    Ok(Staged {
        documents,
        stylesheet_dropped,
    })
}

/// What pass 1 hands on: the archive, still open, its MD5, every fragment the
/// gates accept and the entries named like a manuscript that are not one.
struct Headers {
    archive: ZipArchive<BufReader<File>>,
    digest: String,
    bytes: u64,
    fragments: Vec<Fragment>,
    not_manuscripts: Vec<String>,
}

/// Pass 1 and the archive's digest, from one open file.
fn read_headers(zip: &Path, job: &Job<'_>, protect_edition: bool) -> Result<Headers> {
    job.report(Event::ReadingHeaders);
    // **One open file for the whole build, and every answer taken from it.**
    // The two passes used to open the path themselves and the digest opened it
    // a third time, so three reads of "the archive" were three reads of
    // whatever that path named at the moment each of them looked. Replace the
    // file between them — a corpus re-downloaded beside a running build, a
    // sync service finishing its work — and the manifest names an archive the
    // package was not built from, which is the one thing the digest is in the
    // manifest to rule out. Nothing here notices, and nothing fails: the
    // reader gets a package that states its own provenance wrongly.
    //
    // A handle is the only thing that survives that. The path is named once,
    // and the bytes hashed below are the bytes the entries are read from
    // afterwards because there is no second file to be read from.
    let mut file = crate::archive::open_zip_file(zip)?;
    // The archive this package was built from, named in the manifest so a
    // reader can tell which edition of the corpus they are looking at.
    //
    // Hashed before the central directory is parsed, which moves one refusal
    // later than it used to stand: an archive whose trailer lies about its
    // entry count is now read through once before the directory it declares is
    // counted and refused. That is a read of a local file and no allocation —
    // the ceiling exists to stop a million records being built in memory, and
    // that half still happens before the parse.
    let bytes = file.metadata().map_err(ArunaError::io(zip))?.len();
    let archive_digest = crate::md5::md5_stream(&mut file).map_err(ArunaError::io(zip))?;
    let mut archive = crate::archive::zip_from_handle(file, zip)?;
    let (fragments, not_manuscripts) = collect_fragments_from(&mut archive, job, protect_edition)?;
    job.report(Event::HeadersRead {
        manuscripts: fragments.len(),
        groups: distinct_groups(&fragments),
    });
    Ok(Headers {
        archive,
        digest: archive_digest,
        bytes,
        fragments,
        not_manuscripts,
    })
}

/// The font the page needs and the terms it travels under, written from the
/// bytes compiled into this binary so that the console program and the
/// window produce the same package. Unmodified, both of them: the terms
/// forbid distributing a changed file, and `fonts::tests` holds these bytes
/// against the ones on disk.
fn write_root_files(root: &Path, package: &mut PackageBytes) -> Result<()> {
    for (name, bytes) in [
        (
            crate::fonts::PACKAGED_FONT,
            crate::fonts::PACKAGED_FONT_BYTES,
        ),
        (
            crate::fonts::PACKAGED_TERMS,
            crate::fonts::PACKAGED_TERMS_BYTES,
        ),
        // Whose CTH titles the inventory shows and on what terms: CC BY-SA 4.0
        // asks for the attribution to travel with the material, and the page
        // itself carries no notes (owner's decision of 2026-09-17).
        (
            crate::cth_titles::PACKAGED_TERMS,
            crate::cth_titles::PACKAGED_TERMS_BYTES,
        ),
    ] {
        write_root_file(root, name, bytes, package)?;
    }
    Ok(())
}

/// One file at the root of the package – the inventory, the font, the terms,
/// the manifest – counted against the ceiling like every document, and not
/// created when the package has no room for it.
fn write_root_file(
    root: &Path,
    name: &str,
    bytes: &[u8],
    package: &mut PackageBytes,
) -> Result<()> {
    package.write(bytes.len(), || {
        let path = root.join(name);
        fs::write(&path, bytes).map_err(ArunaError::io(path))
    })
}

/// Only NotFound establishes that the package name is free. Every other
/// lookup error must reach the caller before either publication rename.
fn target_metadata(target: &Path) -> Result<Option<fs::Metadata>> {
    match read_target_metadata(target) {
        Ok(meta) => Ok(Some(meta)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(ArunaError::io(target)(error)),
    }
}

/// Publication: the destination checked again under the lock, the package
/// already there moved aside, the staged one renamed into place and read back
/// – and the reader's copy let go only once the read-back equals what was
/// checked before.
fn publish(
    destination: &Path,
    final_root: PathBuf,
    staging: Staging,
    documents: &PackageDocuments,
    staged: Validation,
    job: &Job<'_>,
    edition: Option<&crate::editions::Edition>,
) -> Result<Validation> {
    // The last moment at which stopping costs the reader nothing. Past this
    // line the existing package is moved aside and a new one takes its name,
    // and a run that stopped half way through that would leave the destination
    // in a state neither the old build nor the new one describes.
    job.check(Phase::Publishing)?;

    // **One publication at a time in this directory.** Everything up to here is
    // safe for two runs at once because each stages under a name carrying its
    // own process id. Publishing is not: it is a move, a rename and a read-back,
    // and a second run that renames in the gap leaves the first validating a
    // package it did not publish. Measured, that is exactly what happened — the
    // destination was correct every time and the losing run reported a
    // validation failure. The guard is released when it goes out of scope,
    // whichever way this function leaves.
    let publication = lock::Publication::acquire(destination, job)?;

    // **Второй раз, и уже под замком.** Первая проверка стоит в начале сборки,
    // за шесть секунд до этой строки: между ними чужой процесс успевает
    // положить в назначение что угодно, и первая проверка о том уже ничего не
    // говорит. Здесь она стоит ровно там, где начинается необратимое – после
    // захвата блокировки и до переименования – так что между проверкой и
    // публикацией не может вклиниться другой прогон Aruna.
    validate::check_destination(&final_root)?;

    if let Some(candidate) = edition {
        let (latest, _) = crate::editions::library_paths(destination)?;
        if latest != final_root {
            if let Some(other) = crate::editions::installed(&latest)? {
                candidate.follows(&other)?;
            }
        }
        if let Some(installed) = crate::editions::installed(&final_root)? {
            candidate.follows(&installed)?;
        }
    }
    let previous = Replaced::aside(&final_root, destination)?;
    let (published, leftovers) =
        previous.publish(staging, destination, publication.exclusive, || {
            job.report(Event::CheckingPublished);
            let published = documents.validate(&final_root)?;
            if let Some(expected) = edition {
                if crate::editions::installed(&final_root)?.as_ref() != Some(expected) {
                    return Err(crate::editions::EditionIssue::Installed.into());
                }
            }
            if published != staged {
                return Err(ArunaError::ExportInvalid {
                    root: final_root,
                    count: 1,
                    first: "the published package differs from the one that was built and checked"
                        .into(),
                });
            }
            Ok(published)
        })?;
    for left in leftovers {
        job.report(Event::PreviousPackageLeft { path: &left });
    }

    Ok(published)
}

/// Pass 1: every entry the corpus's own gates accept, as a record and a path.
///
/// Metadata and language annotations, exactly as the CLI reads them. A single
/// buffer is reused for manuscript bodies. The second pass reads the XML again
/// when writing the package, so the full corpus is never held in memory.
pub fn collect_fragments(zip: &Path) -> Result<Vec<Fragment>> {
    collect_fragments_with(zip, &Job::unattended())
}

/// The same scan, told what may stop it.
///
/// **A quarter of the run used to be unstoppable.** The scan reads a header
/// window out of every entry in the archive, and on the real corpus that is
/// 1,6 seconds of the 6,3 the build takes — measured on 2026-08-30. Nothing in
/// it asked whether the run had been cancelled, so a flag raised at
/// `ReadingHeaders` was not seen until the write loop's first check, and the
/// window's Cancel button would have been dead for that quarter.
///
/// The cost of noticing is one relaxed atomic load per entry, at a boundary
/// where stopping leaves nothing behind: no file is open and nothing has been
/// written yet.
///
/// Kept as a second function rather than a changed signature, because
/// `collect_fragments` is public and a caller that has no job should not have
/// to invent one.
pub(crate) fn collect_fragments_with(zip: &Path, job: &Job<'_>) -> Result<Vec<Fragment>> {
    collect_fragments_from(&mut open(zip)?, job, false).map(|(fragments, _)| fragments)
}

/// The same scan over an archive already open.
///
/// This is the form [`build`] uses, and the reason the other two exist as
/// wrappers: the build holds one handle for both passes and the digest, and a
/// pass that takes a path would open a second file behind its back. A caller
/// that has only a path gets the wrappers above.
///
/// The second half of the answer is the entries the content gate turned away,
/// by name, for the manifest ([`manifest::Source::not_manuscripts`]); the
/// wrappers drop it, their callers never asked.
fn collect_fragments_from(
    archive: &mut ZipArchive<BufReader<File>>,
    job: &Job<'_>,
    protect_edition: bool,
) -> Result<(Vec<Fragment>, Vec<String>)> {
    let mut fragments = Vec::new();
    let mut not_manuscripts = Vec::new();
    let mut window = Vec::with_capacity(HEADER_READ_LIMIT);
    let mut path = String::new();

    for i in 0..archive.len() {
        job.check(Phase::Exporting)?;
        let mut entry = archive.by_index(i)?;
        path.clear();
        path.push_str(&entry_name(entry.name_raw(), || entry.name())?);
        if !is_manuscript_xml(&path) {
            continue;
        }
        crate::archive::read_header_window(&mut entry, &path, &mut window)?;
        let text = String::from_utf8_lossy(&window);
        if !looks_like_manuscript(&text) {
            // Both reference editions contain this same non-XML placeholder. A
            // different unreadable entry inside a CTH group may be a manuscript
            // in a new format, including one using another encoding.
            if protect_edition
                && path.split('/').any(|part| part.starts_with("CTH "))
                && !(path.ends_with("/CTH 813_XML_TLH/KUB 37.25.xml")
                    && entry.size() == 8192
                    && crate::sha256::sha256_hex(&window)
                        == "74e0f88c455d5228b115d97620a162777243b0f0a5b60141c0e5f09aa1a2e48d")
            {
                return Err(crate::editions::EditionIssue::Markup.into());
            }
            not_manuscripts.push(path.clone());
            continue;
        }
        crate::archive::append_document_body(entry, &path, &mut window)?;
        fragments.push(Fragment {
            record: parse_manuscript(&path, &String::from_utf8_lossy(&window)),
            source: path.clone(),
        });
    }

    if fragments.is_empty() {
        return Err(ArunaError::EmptyArchive);
    }
    Ok((fragments, not_manuscripts))
}

/// What one pass over the archive counts, in one place.
///
/// Everything here is filled while the documents are written and read again
/// only by the manifest. Kept together because they share that life exactly:
/// separately they were three `&mut` arguments and the next one would have been
/// a fourth.
#[derive(Default)]
struct Tallies {
    /// Which normalisation rules fired, and on how many documents.
    applied: std::collections::BTreeMap<String, usize>,
    /// What the corpus asks of a typesetter.
    fonts: manifest::FontContract,
    /// Which documents are not well-formed XML, and why.
    xml: manifest::XmlReport,
}

/// Pass 2: read each document whole, normalise it, write it where it belongs.
///
/// The bytes written go into `package`, which the caller carries on into the
/// PDF phase and the root files against the package ceiling; each document is
/// put to it before its file is created. Everything this pass counts goes into
/// [`Tallies`], which the manifest reads and which the caller now reads too —
/// the stylesheet count used to come back as a return value counted a second
/// way, and the two ways disagreed.
fn write_documents(
    archive: &mut ZipArchive<BufReader<File>>,
    documents: &mut [Document],
    staging: &Path,
    tallies: &mut Tallies,
    package: &mut PackageBytes,
    job: &Job<'_>,
) -> Result<()> {
    let total = documents.len();
    // Keep display order for filesystem collision diagnostics. The ZIP pass
    // looks up each name and writes directly into that manuscript's digests.
    let mut placements = Vec::with_capacity(total);
    let mut wanted = HashMap::with_capacity(total);
    for document in documents {
        let manifest::Sums {
            source_entry,
            sha256,
            source_sha256,
        } = &mut document.sums;
        let name = source_entry.as_str();
        placements.push((name, &document.place));
        if wanted
            .insert(name, (&document.place, sha256, source_sha256))
            .is_some()
        {
            return Err(ArunaError::ArchiveDuplicateEntry {
                entry: name.to_owned(),
            });
        }
    }

    let mut written = 0usize;
    // Both buffers live across the loop: one document at a time, and the same
    // allocation for all 24 000 of them.
    let mut bytes = Vec::new();
    let mut normalised = Vec::new();
    // See the write below: the directory this loop made last, and every one it
    // made, with the first document it made it for.
    let mut dirs = Dirs::default();
    // Every document the normalisation check refused, in archive order. The
    // build stops on them all the same, but after looking at every one, so the
    // reader hears of each in one run rather than one per run.
    let mut distorted: Vec<(String, String)> = Vec::new();

    for i in 0..archive.len() {
        // Between documents. Each one is inflated, normalised, checked against
        // its source and written with `create_new`; stopping here leaves the
        // staging directory holding whole documents and no half of one, and
        // the directory itself is removed on the way out because it was never
        // published. The reader's existing package is untouched throughout —
        // it is not moved aside until every document is written.
        job.check(Phase::Exporting)?;

        let mut entry = archive.by_index(i)?;
        let name = entry_name(entry.name_raw(), || entry.name())?.into_owned();
        let Some((place, sha256, source_sha256)) = wanted.get_mut(name.as_str()) else {
            continue;
        };
        let relative = place.relative.as_path();

        read_document(&mut entry, relative, &name, &mut bytes)?;
        normalised.clear();
        normalize::normalize_into(&bytes, &mut normalised);

        // Before it is written, not after. A document whose non-distortion is
        // not proven does not reach the package, and the build stops rather
        // than publishing the rest around it – once every document has been
        // looked at, so that all of them are named.
        match verify::compare(&bytes, &normalised) {
            Ok(report) => {
                // Named by `verify`, which also renders the manifest's list of
                // what is permitted. One list, so a change cannot be counted
                // under a name the manifest never advertises — and one place
                // that turns a report into counts, so a change cannot go
                // uncounted either, which is how `DROP_BOM` went until
                // 2026-09-21.
                for rule in report.applied() {
                    *tallies.applied.entry(rule).or_default() += 1;
                }
            }
            Err(reason) => {
                distorted.push((name.clone(), reason));
                continue;
            }
        }

        // The font contract is counted from what is actually shipped. The same
        // text as `from_utf8_lossy` gives, which borrows whenever the bytes are
        // UTF-8: `from_utf8` answers that first, and costs less than the lossy
        // walk over 340 MB of documents. Measured 2026-10-05.
        match std::str::from_utf8(&normalised) {
            Ok(text) => tallies.fonts.observe(text),
            Err(_) => tallies.fonts.observe(&String::from_utf8_lossy(&normalised)),
        }

        // And so is the parser's verdict: the normalised bytes, because those
        // are the ones the package holds and the ones whose line numbers the
        // manifest quotes. **Nothing here can stop a document being written** —
        // the finding is recorded and the loop goes on. A parser that decided
        // membership would make the package a filtered view of the corpus
        // rather than a copy of it.
        //
        // One call and not two: `examine` asks both questions the manifest
        // publishes — is this document refused here, and if it is not, does it
        // hold one of the two defects this parser is known to miss — and it is
        // the only place that knows a document may not be counted under both.
        tallies.xml.examine(relative, &normalised);

        // The package's own size, asked before the file exists rather than
        // measured after it: a document the package has no room for is not
        // created, and neither is its folder.
        let out = staging.join(relative);
        package.write(normalised.len(), || {
            if let Some(parent) = out.parent() {
                dirs.make(parent, &name, relative)?;
            }
            let mut handle = create_document(&out, relative, &name, staging, &placements)?;
            handle.write_all(&normalised).map_err(ArunaError::io(&out))
        })?;
        // The two digests of the manifest, from the bytes in hand: the ones
        // just written and the ones the archive gave. The lookup already matched
        // the catalogue name retained with these digests.
        **sha256 = crate::sha256::sha256_hex(&normalised);
        **source_sha256 = crate::sha256::sha256_hex(&bytes);
        written += 1;
        if written.is_multiple_of(DOCUMENTS_PER_TICK) {
            job.report(Event::DocumentsWritten {
                done: written,
                total,
            });
        }
    }

    if let Some(refusal) = refusal_of(distorted) {
        return Err(refusal);
    }

    // The remainder, so the last thing a window hears is the whole of it. A run
    // of 23 936 documents ticks 47 times on the multiple and once here; a run
    // that divides exactly says so already and is not told twice.
    if !written.is_multiple_of(DOCUMENTS_PER_TICK) {
        job.report(Event::DocumentsWritten {
            done: written,
            total,
        });
    }

    if written != total {
        return Err(ArunaError::ExportIncomplete {
            expected: total,
            written,
        });
    }
    Ok(())
}

/// One document's bytes, whole, into `bytes`.
///
/// One byte past the limit is read on purpose: it is what tells a document
/// that fits from one that does not, and it bounds the read whatever the entry
/// claims its size to be.
fn read_document(entry: impl Read, relative: &Path, name: &str, bytes: &mut Vec<u8>) -> Result<()> {
    bytes.clear();
    entry
        .take(MAX_DOCUMENT + 1)
        .read_to_end(bytes)
        .map_err(ArunaError::io(relative))?;
    if bytes.len() as u64 > MAX_DOCUMENT {
        return Err(ArunaError::ExportDocumentTooLarge {
            entry: name.to_string(),
            limit: MAX_DOCUMENT,
        });
    }
    Ok(())
}

/// The group folders the write pass made: the last one, and every one with
/// the first document it was made for.
#[derive(Default)]
struct Dirs {
    last: Option<PathBuf>,
    made: HashMap<PathBuf, String>,
}

impl Dirs {
    /// The folder `parent` of the document `name`, made unless this pass made
    /// it already.
    fn make(&mut self, parent: &Path, name: &str, relative: &Path) -> Result<()> {
        // The last directory made, remembered. The archive lists a group's
        // documents together, so 23 936 documents ask about 663
        // directories — and `create_dir_all` on one that exists is still a
        // syscall per document, measured at 219 ms of a six-second run.
        //
        // Only ever skips a directory this loop made itself, moments ago,
        // inside a staging directory named for this process. A cache that
        // is wrong is a cache that is stale, and there is nothing here to
        // go stale against.
        if self.last.as_deref() != Some(parent) {
            if !self.made.contains_key(parent) {
                // `create_dir`, not `_all`: a group's folder is one level
                // under staging, and one that already exists without this
                // loop having made it is a folder the disk takes for
                // another – APFS does not tell NFC from NFD. The documents
                // of two groups would merge into it silently.
                match fs::create_dir(parent) {
                    Ok(()) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                        return Err(folder_twin_of(parent, name, &self.made, relative));
                    }
                    Err(err) => return Err(ArunaError::io(parent)(err)),
                }
                self.made.insert(parent.to_path_buf(), name.to_string());
            }
            self.last = Some(parent.to_path_buf());
        }
        Ok(())
    }
}

/// The document's file, created new.
///
/// `create_new` rather than `create`: if anything ever computed the same path
/// twice, the filesystem says so instead of the second silently replacing the
/// first.
fn create_document(
    out: &Path,
    relative: &Path,
    name: &str,
    staging: &Path,
    placements: &[(&str, &Placed)],
) -> Result<File> {
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out)
    {
        Ok(handle) => Ok(handle),
        // The placement found no two names alike, and the filesystem found
        // one: APFS does not tell NFC from NFD, and `collision_key` only
        // folds case. That is a collision between two archive entries,
        // not a disk failure, and it is named as one.
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(twin_of(relative, name, staging, placements))
        }
        Err(err) => Err(ArunaError::io(out)(err)),
    }
}

/// The collision behind a group folder the disk already had: which folder this
/// run made that the disk takes for `parent`, and the first document filed in
/// it.
fn folder_twin_of(
    parent: &Path,
    second: &str,
    made: &HashMap<PathBuf, String>,
    relative: &Path,
) -> ArunaError {
    use std::os::unix::fs::MetadataExt as _;
    let identity = |path: &Path| fs::metadata(path).ok().map(|m| (m.dev(), m.ino()));
    let held = identity(parent);
    let (path, first) = made
        .iter()
        .find(|(folder, _)| held.is_some() && identity(folder) == held)
        .map_or_else(
            || (parent.to_path_buf(), "(unknown)".to_string()),
            |(folder, first)| (folder.clone(), first.clone()),
        );
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    ArunaError::ExportFolderCollision {
        first_group: name(&path),
        second_group: relative.parent().map(name).unwrap_or_default(),
        first,
        second: second.to_string(),
    }
}

/// The collision the filesystem found and the placement did not.
///
/// `relative` is where `second` was to be written, and a file is already
/// there under a name the filesystem takes for the same one. The first is the
/// document already written to that file – found by its identity on disk,
/// which is the only thing the filesystem and this program agree on. Only on
/// this path, so the walk over the placements costs nothing on a good run.
fn twin_of(
    relative: &Path,
    second: &str,
    staging: &Path,
    placements: &[(&str, &Placed)],
) -> ArunaError {
    use std::os::unix::fs::MetadataExt as _;
    let held = fs::metadata(staging.join(relative))
        .ok()
        .map(|meta| (meta.dev(), meta.ino()));
    let first = placements
        .iter()
        .filter(|(source, placement)| placement.relative != relative && *source != second)
        .find(|(_, placement)| {
            fs::metadata(staging.join(&placement.relative))
                .ok()
                .map(|meta| (meta.dev(), meta.ino()))
                == held
        })
        .map_or_else(
            || "(unknown)".to_string(),
            |(source, _)| (*source).to_owned(),
        );
    let fragment = placements
        .iter()
        .find(|(_, placement)| placement.relative == relative)
        .map(|(_, placement)| placement.label.clone())
        .unwrap_or_default();
    ArunaError::ExportCollision {
        group: relative
            .parent()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        fragment,
        first,
        second: second.to_string(),
        path: relative.to_path_buf(),
    }
}

/// One refusal for every document the normalisation check turned away.
///
/// The first keeps its place in `entry`, so the code on the wire and the
/// window's sentence are what they were; each of the rest follows its reason
/// as ` | <entry>: <reason>`. No words join them, so the console can put the
/// whole of it into Russian without leaving a phrase behind. `None` when there
/// is nothing to refuse.
fn refusal_of(distorted: Vec<(String, String)>) -> Option<ArunaError> {
    let mut all = distorted.into_iter();
    let (entry, mut reason) = all.next()?;
    for (name, why) in all {
        reason.push_str(&format!(" | {name}: {why}"));
    }
    Some(ArunaError::ExportDistorted { entry, reason })
}

/// The same gate the inventory pass opens through.
///
/// Both passes read the same archive, and an entry count this program refuses
/// in one of them is not one it should accept in the other — the export used to
/// open the file itself, so `MAX_ENTRIES` applied to the first pass and not to
/// the second. Since the build opens the archive once and hands the same handle
/// to both passes, this serves the callers that scan headers without building
/// anything: the window's inventory, the examples, the tests.
fn open(zip: &Path) -> Result<ZipArchive<BufReader<File>>> {
    crate::archive::open_zip(zip)
}

fn create_dir_all(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(ArunaError::io(path))
}

fn remove_dir_all(path: &Path) -> Result<()> {
    fs::remove_dir_all(path).map_err(ArunaError::io(path))
}

/// Fragments built by hand, for the tests of every module in here.
#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;

    pub fn fragment(sigla: &str, cth: &str, source: &str) -> Fragment {
        Fragment {
            record: ManuscriptRecord {
                title: sigla.into(),
                sigla: sigla.into(),
                cth: Some(cth.into()),
                cth_num: cth.trim_start_matches("CTH ").parse().unwrap_or(u32::MAX),
                authorship: "AA".into(),
                year: "2020".into(),
                lang: "Hit".into(),
                inv: "—".into(),
                corpus: "HFR".into(),
            },
            source: source.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::staging::{classify_leftover, owner_marker, Leftover};
    use super::tests_support::fragment;
    use super::*;

    /// A valid tree can still disagree with the validation supplied by the
    /// staging pass. Inject that count at the private publication boundary.
    #[test]
    fn a_package_changed_on_publishing_is_refused_before_the_copy_is_let_go() {
        let dir = tempfile::tempdir().expect("destination");
        let target = dir.path().join(PACKAGE);
        fs::create_dir(&target).expect("previous package");
        let staging = Staging::fresh(dir.path().join(staging_name())).expect("staging");
        let documents = PackageDocuments::with_capacity(0);
        for (root, label) in [
            (target.as_path(), "previous"),
            (staging.path(), "candidate"),
        ] {
            write_root_files(root, &mut PackageBytes::within(MAX_PACKAGE)).expect("root files");
            fs::write(
                root.join(crate::paths::OUTPUT_FILE_NAME),
                documents.inventory(label, None),
            )
            .expect("inventory");
            let source = manifest::Source {
                label,
                archive_md5: "",
                not_manuscripts: &[],
            };
            fs::write(
                root.join(MANIFEST),
                documents.manifest(&source, &Tallies::default(), None),
            )
            .expect("manifest");
        }
        let previous = fs::read(target.join(MANIFEST)).expect("original manifest");
        let mut staged = documents
            .validate(staging.path())
            .expect("valid staged package");
        staged.document_links += 1;

        let failure = publish(
            dir.path(),
            target.clone(),
            staging,
            &documents,
            staged,
            &Job::unattended(),
            None,
        )
        .expect_err("the counts disagree");
        assert!(
            matches!(failure, ArunaError::ExportInvalid { ref first, .. }
            if first == "the published package differs from the one that was built and checked"),
            "{failure}"
        );
        assert_eq!(
            fs::read(target.join(MANIFEST)).expect("restored manifest"),
            previous
        );
    }

    /// **Отказ после публикации не отбирает у читателя его пакет.**
    ///
    /// Проверка опубликованного дерева читает его заново уже после
    /// переименования, и отказать она может – между переименованием и чтением
    /// в каталог назначения успевает вписаться что угодно, от `.DS_Store`
    /// Finder'а до чужой программы. На этом отказе `Replaced` не подтвержден,
    /// то есть обязан вернуть читателю то, что забрал.
    ///
    /// Разыгрывается ровно то состояние, в котором он это делает: прежний
    /// пакет отставлен в сторону, на его имени стоит новый, подтверждения не
    /// было. До 10.09.2026 возврат делался одним `rename` на занятое имя –
    /// `ENOTEMPTY`, результат отбрасывался молча, и читатель оставался с
    /// непроверенным пакетом под своим именем и со своим собственным под
    /// точечным, которого не видно.
    ///
    /// Снять занятое имя здесь можно: под ним стоит дерево, которое положил
    /// этот же прогон, а читательская копия – в `aside`. Блокировка публикации
    /// в это время еще держится: она объявлена раньше и снимается позже.
    #[test]
    fn a_failure_after_publishing_gives_the_reader_their_package_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join(PACKAGE);

        // Пакет читателя.
        fs::create_dir_all(target.join("CTH 5")).expect("create");
        fs::write(target.join("CTH 5/KBo 1.1.xml"), b"previous").expect("write");

        let mut held = Replaced::aside(&target, dir.path()).expect("moved aside");
        assert!(!target.exists(), "старый пакет не убран с имени");

        // Публикация: на освободившемся имени встает дерево этого прогона.
        fs::create_dir_all(target.join("CTH 9")).expect("create");
        fs::write(target.join("CTH 9/KBo 2.1.xml"), b"new").expect("write");
        held.published();

        // И проверка опубликованного отказала: подтверждения нет.
        drop(held);

        assert_eq!(
            fs::read(target.join("CTH 5/KBo 1.1.xml")).ok().as_deref(),
            Some(&b"previous"[..]),
            "читателю не вернули его пакет"
        );
        assert!(
            !target.join("CTH 9").exists(),
            "непроверенное дерево осталось под именем пакета"
        );
        assert!(
            !dir.path().join(format!(".{PACKAGE}.previous")).exists(),
            "копия осталась лежать под точечным именем"
        );
    }

    /// **Первая сборка, отказавшая после публикации, не оставляет отвергнутое
    /// под именем пакета.** Копии читателя нет, возвращать нечего – и все же
    /// имя должно остаться пустым, как до прогона.
    #[test]
    fn a_first_build_refused_after_publishing_leaves_no_package() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join(PACKAGE);

        let mut held = Replaced::aside(&target, dir.path()).expect("nothing to move");
        fs::create_dir_all(target.join("CTH 9")).expect("create");
        fs::write(target.join("CTH 9/KBo 2.1.xml"), b"new").expect("write");
        held.published();
        drop(held);

        assert!(
            fs::symlink_metadata(&target).is_err(),
            "отвергнутое дерево осталось под именем пакета"
        );
    }

    /// Без публикации `Drop` первой сборки не трогает имени: там может стоять
    /// то, что положил не этот прогон.
    #[test]
    fn a_first_build_refused_before_publishing_touches_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join(PACKAGE);
        let held = Replaced::aside(&target, dir.path()).expect("nothing to move");
        fs::create_dir_all(&target).expect("someone else's");
        drop(held);
        assert!(target.is_dir(), "снято то, что этот прогон не публиковал");
    }

    /// **An archive that names one entry twice is stopped by name.**
    ///
    /// The map from an entry's name to its place in the package has one slot
    /// per name, and `collect` used to fill it by keeping the last writer: one
    /// of the two reserved places disappeared, both entries then resolved to
    /// the survivor, and the second write failed as `AlreadyExists` on a path —
    /// an I/O error that named the destination and not the archive.
    ///
    /// The archive here holds nothing and the staging directory does not
    /// exist, and that is the second half of what this checks: the failure must
    /// come before an entry is read or a file is written, so the duplicate is
    /// reported as a fact about the input rather than as whatever the reader
    /// happens to hit first.
    #[test]
    fn an_archive_that_names_one_entry_twice_is_refused_by_name() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("empty.zip");
        zip::write::ZipWriter::new(fs::File::create(&path).expect("create"))
            .finish()
            .expect("an archive of no entries");
        let mut archive = open(&path).expect("the empty archive opens");

        let fragments = vec![
            fragment("KBo 1.1", "CTH 5", "xml/KBo 1.1.xml"),
            fragment("KBo 2.2", "CTH 5", "xml/KBo 1.1.xml"),
        ];
        let mut documents =
            Document::place_all(fragments).expect("two distinct sigla take two places");
        let mut tallies = Tallies::default();

        let failure = write_documents(
            &mut archive,
            &mut documents,
            Path::new("/nowhere/staging"),
            &mut tallies,
            &mut PackageBytes::within(MAX_PACKAGE),
            &Job::unattended(),
        )
        .expect_err("a duplicated entry name must not be written");

        match failure {
            ArunaError::ArchiveDuplicateEntry { entry } => {
                assert_eq!(entry, "xml/KBo 1.1.xml");
            }
            other => panic!("expected the duplicate to be named, got {other}"),
        }
    }

    /// Two documents whose names differ only in case are two documents, and on
    /// most filesystems one file.
    ///
    /// Placement used to compare exact paths, so its model said two while APFS
    /// and NTFS held one; the write then failed with `AlreadyExists` from
    /// `create_new`, three hundred lines away from the decision that caused it.
    /// Both are disambiguated now, on every platform, so the package does not
    /// depend on the filesystem it was built on.
    #[test]
    fn two_names_that_differ_only_in_case_are_placed_as_two_files() {
        let fragments = [
            fragment("KBo 1.1", "CTH 5", "root/CTH 5_XML_HFR/KBo 1.1.xml"),
            fragment("KBo 1.1", "CTH 5", "root/CTH 5_XML_TLH/KBo 1.1.xml"),
            fragment("kbo 1.1", "CTH 5", "root/CTH 5_XML_ANO/kbo 1.1.xml"),
        ];
        let placed = place(&fragments).expect("all three are placed");

        let keys: std::collections::HashSet<String> =
            placed.iter().map(|p| collision_key(&p.relative)).collect();
        assert_eq!(
            keys.len(),
            3,
            "three documents must occupy three paths even where case does not distinguish them: {:?}",
            placed.iter().map(|p| p.relative.clone()).collect::<Vec<_>>()
        );
    }

    /// The corpus files one group under several folders, so a group's fragments
    /// are not adjacent in the archive. Counting runs of equal neighbours
    /// answered 826 groups for a corpus that has 663.
    #[test]
    fn groups_are_counted_by_how_many_there_are_not_by_how_they_are_ordered() {
        let interleaved = [
            fragment("A", "CTH 5", "root/CTH 5_XML_HFR/a.xml"),
            fragment("B", "CTH 9", "root/CTH 9_XML_HFR/b.xml"),
            fragment("C", "CTH 5", "root/CTH 5_XML_TLH/c.xml"),
        ];
        assert_eq!(distinct_groups(&interleaved), 2);

        let adjacent = [
            fragment("A", "CTH 5", "root/CTH 5_XML_HFR/a.xml"),
            fragment("C", "CTH 5", "root/CTH 5_XML_TLH/c.xml"),
            fragment("B", "CTH 9", "root/CTH 9_XML_HFR/b.xml"),
        ];
        assert_eq!(
            distinct_groups(&adjacent),
            distinct_groups(&interleaved),
            "the same fragments in a different order are the same groups"
        );
    }

    #[test]
    fn a_repeated_siglum_gets_a_place_of_its_own_rather_than_overwriting() {
        let fragments = vec![
            fragment("KUB 19.49+", "CTH 69", "root/CTH 69_XML_HFR/KUB 19.49+.xml"),
            fragment("KUB 19.49+", "CTH 69", "root/CTH 69_XML_TLH/KUB 19.49+.xml"),
        ];
        let placed = place(&fragments).expect("both are placed");

        assert_eq!(placed[0].relative, PathBuf::from("CTH 69/KUB 19.49+.xml"));
        assert_eq!(
            placed[1].relative,
            PathBuf::from("CTH 69/KUB 19.49+ (CTH 69_XML_TLH).xml")
        );
        assert_ne!(placed[0].relative, placed[1].relative);
        // The reader still sees the siglum, not the file name.
        assert_eq!(placed[1].label, "KUB 19.49+");
    }

    /// The same siglum in two different groups is the corpus filing one
    /// manuscript under two catalogue numbers, and both places are real.
    #[test]
    fn the_same_siglum_in_two_groups_is_not_a_collision() {
        let fragments = vec![
            fragment("KUB 26.71", "CTH 1", "root/CTH 1_XML_HFR/KUB 26.71.xml"),
            fragment("KUB 26.71", "CTH 18", "root/CTH 18_XML_HFR/KUB 26.71.xml"),
        ];
        let placed = place(&fragments).expect("two groups, two files");
        assert_eq!(placed[0].relative, PathBuf::from("CTH 1/KUB 26.71.xml"));
        assert_eq!(placed[1].relative, PathBuf::from("CTH 18/KUB 26.71.xml"));
    }

    /// **Two groups whose folders differ only in case are a collision**, not
    /// one folder their documents merge into.
    #[test]
    fn two_groups_that_differ_only_in_case_are_a_collision() {
        let fragments = vec![
            fragment("KBo 1.1", "CTH 5a", "root/x/a.xml"),
            fragment("KBo 2.2", "CTH 5A", "root/x/b.xml"),
        ];
        match place(&fragments) {
            Err(ArunaError::ExportFolderCollision {
                first_group,
                second_group,
                first,
                second,
            }) => {
                assert_eq!(
                    (first_group.as_str(), second_group.as_str()),
                    ("CTH 5a", "CTH 5A")
                );
                assert_eq!(
                    (first.as_str(), second.as_str()),
                    ("root/x/a.xml", "root/x/b.xml")
                );
            }
            other => panic!("two spellings of one folder were placed: {other:?}"),
        }
    }

    #[test]
    fn a_shared_archive_folder_can_contain_two_files_with_the_same_siglum() {
        let fragments = [
            fragment("KUB 19.6+", "CTH 76", "root/CTH 76_XML_TLH/KUB 19.6+.xml"),
            fragment("KUB 19.6+", "CTH 76", "root/CTH 76_XML_SVH/KUB 19.6+.xml"),
            fragment("KUB 19.6+", "CTH 76", "root/CTH 76_XML_SVH/KBo 19.73a+.xml"),
        ];
        let paths: Vec<_> = place(&fragments)
            .expect("all three documents have separate paths")
            .into_iter()
            .map(|p| p.relative)
            .collect();
        assert_eq!(
            paths,
            [
                PathBuf::from("CTH 76/KUB 19.6+.xml"),
                PathBuf::from("CTH 76/KUB 19.6+ (CTH 76_XML_SVH).xml"),
                PathBuf::from("CTH 76/KUB 19.6+ (CTH 76_XML_SVH; KBo 19.73a+.xml).xml")
            ]
        );
    }

    #[test]
    fn a_collision_the_suffix_cannot_resolve_is_an_error_not_an_overwrite() {
        let fragments = vec![
            fragment("KBo 1.1", "CTH 5", "root/CTH 5_XML_HFR/a.xml"),
            fragment("KBo 1.1", "CTH 5", "root/CTH 5_XML_HFR/b.xml"),
            fragment("KBo 1.1", "CTH 5", "root/CTH 5_XML_HFR/b.xml"),
        ];
        let err = place(&fragments).expect_err("the third has nowhere to go");
        match err {
            ArunaError::ExportCollision {
                group, fragment: f, ..
            } => {
                assert_eq!(group, "CTH 5");
                assert_eq!(f, "KBo 1.1");
            }
            other => panic!("expected a collision, got {other}"),
        }
    }

    /// Состарить запись каталога: столько, сколько пролежал бы оставленный.
    fn age(path: &Path, by: std::time::Duration) {
        let past = std::time::SystemTime::now() - by;
        File::open(path)
            .expect("open")
            .set_modified(past)
            .expect("set_modified");
    }

    const OLD: std::time::Duration = std::time::Duration::from_secs(2 * 3600);

    /// Сборка оставленного прогона – каталог и маркер, который никто не держит.
    fn abandoned(destination: &Path, tag: &str) -> PathBuf {
        let staging = destination.join(format!(".{PACKAGE}.build.{tag}"));
        fs::create_dir_all(staging.join("CTH 5")).expect("staging");
        fs::write(staging.join("CTH 5/KBo 1.1.xml"), b"half").expect("half");
        fs::write(owner_marker(&staging), b"").expect("marker");
        staging
    }

    #[test]
    fn only_the_names_a_build_stages_under_are_leftovers() {
        let p = PACKAGE;
        assert_eq!(
            classify_leftover(&format!(".{p}.build")),
            Some(Leftover::Legacy)
        );
        assert_eq!(
            classify_leftover(&format!(".{p}.build.36379.0")),
            Some(Leftover::Staging)
        );
        assert_eq!(
            classify_leftover(&format!(".{p}.build.36379.12.owner")),
            Some(Leftover::Marker)
        );
        for name in [
            format!(".{p}.previous"),
            format!(".{p}.publish.lock"),
            format!(".{p}.buildx"),
            format!(".{p}.build."),
            format!(".{p}.build.1"),
            format!(".{p}.build.1."),
            format!(".{p}.build.a.0"),
            format!(".{p}.build.1.0.x"),
            format!(".{p}.build.owner"),
            format!(".{p}.build.1.0.owner.owner"),
            p.to_string(),
            format!("{p}.build.1.0"),
        ] {
            assert_eq!(classify_leftover(&name), None, "{name}");
        }
    }

    /// **Сборка убитого прогона убирается следующим.** Замер заслона
    /// 13.09.2026: 130,5 МиБ после убийства на записи и 382,8 МиБ после
    /// убийства в начале публикации переживали любую последующую сборку.
    #[test]
    fn the_staging_of_a_run_that_is_gone_is_removed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let staging = abandoned(dir.path(), "999999.0");

        sweep_abandoned_staging(dir.path());

        assert!(!staging.exists(), "каталог мертвого прогона остался");
        assert!(
            !owner_marker(&staging).exists(),
            "маркер мертвого прогона остался"
        );
    }

    /// Живая сборка неприкосновенна – в том числе в этом же процессе, где
    /// блокировка берется второй рукоятью и обязана не взяться.
    #[test]
    fn the_staging_of_a_run_still_building_is_left_alone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(staging_name());
        let live = Staging::fresh(path.clone()).expect("fresh");
        fs::write(live.path().join("doc.xml"), b"being written").expect("write");
        age(live.path(), OLD);

        sweep_abandoned_staging(dir.path());

        assert!(
            path.join("doc.xml").is_file(),
            "у живого прогона сняли сборку"
        );
        assert!(
            owner_marker(&path).is_file(),
            "у живого прогона сняли маркер"
        );

        drop(live);
        assert!(!path.exists());
        assert!(
            !owner_marker(&path).exists(),
            "прогон, закончивший неудачей, оставил маркер"
        );
    }

    /// Держит маркер другой открытый файл – значит, владелец жив.
    #[test]
    fn a_marker_someone_holds_keeps_its_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let staging = abandoned(dir.path(), "999999.1");
        let holder = File::open(owner_marker(&staging)).expect("open");
        holder.lock().expect("lock");

        sweep_abandoned_staging(dir.path());
        assert!(staging.join("CTH 5/KBo 1.1.xml").is_file());

        drop(holder);
        sweep_abandoned_staging(dir.path());
        assert!(!staging.exists(), "владелец ушел, а каталог остался");
    }

    /// Опубликованная сборка не оставляет маркера рядом с пакетом.
    #[test]
    fn publishing_takes_the_marker_with_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(staging_name());
        let staging = Staging::fresh(path.clone()).expect("fresh");
        staging.publish(&dir.path().join(PACKAGE)).expect("publish");

        assert!(dir.path().join(PACKAGE).is_dir());
        let left: Vec<_> = fs::read_dir(dir.path())
            .expect("read")
            .flatten()
            .map(|e| e.file_name())
            .filter(|n| n != PACKAGE)
            .collect();
        assert!(left.is_empty(), "рядом с пакетом осталось {left:?}");
    }

    /// Каталог без маркера – от 2.5.7 и раньше – судится по возрасту: свежий
    /// может быть живым прогоном прежней версии.
    #[test]
    fn a_staging_without_a_marker_goes_only_once_it_is_old() {
        let dir = tempfile::tempdir().expect("tempdir");
        let fresh_legacy = dir.path().join(format!(".{PACKAGE}.build"));
        let fresh_tagged = dir.path().join(format!(".{PACKAGE}.build.1.0"));
        let old_tagged = dir.path().join(format!(".{PACKAGE}.build.2.0"));
        for d in [&fresh_legacy, &fresh_tagged, &old_tagged] {
            fs::create_dir_all(d.join("CTH 5")).expect("create");
        }
        age(&old_tagged, OLD);

        sweep_abandoned_staging(dir.path());
        assert!(fresh_legacy.is_dir(), "свежий каталог без маркера снят");
        assert!(fresh_tagged.is_dir(), "свежий каталог без маркера снят");
        assert!(!old_tagged.exists(), "старый каталог без маркера остался");

        age(&fresh_legacy, OLD);
        sweep_abandoned_staging(dir.path());
        assert!(!fresh_legacy.exists(), "старый общий каталог остался");
    }

    /// Маркер без каталога и без владельца убирается; с владельцем – нет.
    #[test]
    fn a_lone_marker_goes_only_when_nobody_holds_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let lone = dir.path().join(format!(".{PACKAGE}.build.7.0.owner"));
        let held = dir.path().join(format!(".{PACKAGE}.build.8.0.owner"));
        fs::write(&lone, b"").expect("lone");
        fs::write(&held, b"").expect("held");
        let holder = File::open(&held).expect("open");
        holder.lock().expect("lock");

        sweep_abandoned_staging(dir.path());
        assert!(!lone.exists(), "маркер без владельца остался");
        assert!(held.exists(), "маркер живого прогона снят");
    }

    /// Ничего, кроме имен сборки, и никаких символических ссылок – даже
    /// под именем сборки и даже старых.
    #[test]
    fn the_sweep_touches_nothing_else() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = dir.path().join("outside");
        fs::create_dir_all(&outside).expect("outside");
        fs::write(outside.join("theirs.txt"), b"theirs").expect("theirs");
        let destination = dir.path().join("out");
        fs::create_dir_all(&destination).expect("destination");

        let link = destination.join(format!(".{PACKAGE}.build.3.0"));
        std::os::unix::fs::symlink(&outside, &link).expect("symlink");
        age(&outside, OLD);
        let previous = destination.join(format!(".{PACKAGE}.previous"));
        let similar = destination.join(format!(".{PACKAGE}.build.x.0"));
        for d in [&previous, &similar] {
            fs::create_dir_all(d).expect("create");
            age(d, OLD);
        }

        sweep_abandoned_staging(&destination);

        assert!(outside.join("theirs.txt").is_file(), "прошли по ссылке");
        assert!(fs::symlink_metadata(&link).is_ok(), "ссылку сняли");
        assert!(previous.is_dir(), "сняли отставленный пакет");
        assert!(similar.is_dir(), "сняли чужое имя");
    }
}
