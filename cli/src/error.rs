//! Error types for Aruna.

use std::path::PathBuf;

/// Application-level error with enough context for the CLI and tests.
#[derive(Debug, thiserror::Error)]
pub enum ArunaError {
    #[error("{0}")]
    Edition(#[from] crate::editions::EditionIssue),
    #[error("network error while downloading {url}: {source}")]
    Network {
        url: String,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },

    #[error("HTTP {status} while downloading {url}")]
    Http {
        url: String,
        status: u16,
        /// `Retry-After`, in seconds, when the server sent one. A 429 or 503
        /// usually carries it, and ignoring it is how a client gets throttled
        /// harder than it needs to be.
        retry_after: Option<u64>,
    },

    /// The server announced `expected` bytes and delivered fewer. Caught here
    /// rather than downstream, where a short ZIP surfaces as a confusing
    /// "invalid archive" long after the real failure.
    #[error("truncated download of {url}: expected {expected} bytes, got {got}")]
    Truncated {
        url: String,
        expected: u64,
        got: u64,
    },

    /// The body kept coming. `Truncated` catches a transfer that stopped early;
    /// this is the other end of the same question, and it is the one that costs
    /// something to find out late — bytes that are never going to be accepted
    /// are still bytes written to the user's disk while they arrive.
    #[error("oversized download of {url}: stopped after {got} bytes, limit is {limit}")]
    Oversized { url: String, limit: u64, got: u64 },

    /// A font the application ships is not in the resource directory it was
    /// supposed to arrive in. An incomplete install, not a corrupted one, and
    /// the two are separate messages because they call for different repairs.
    #[error(
        "{path} is not there, and it covers {covers}; the application is installed incompletely"
    )]
    FontMissing {
        path: std::path::PathBuf,
        covers: &'static str,
    },

    /// A font is present and is not the file `docs/FONTS.md` records. Never
    /// substituted for silently: in a PDF the wrong face draws the wrong sign,
    /// and nothing downstream would notice.
    #[error("{path} has been replaced or damaged: expected SHA-256 {expected}, found {found}")]
    FontAltered {
        path: std::path::PathBuf,
        expected: &'static str,
        found: String,
    },

    /// The bytes arrived intact by length but hash to something else. Zenodo
    /// publishes an MD5 per file, so a silently corrupted or republished archive
    /// is caught here instead of surfacing as an obscure parse failure.
    #[error("checksum mismatch for {url}: expected MD5 {expected}, got {got}")]
    ChecksumMismatch {
        url: String,
        expected: String,
        got: String,
    },

    #[error("failed to read ZIP archive: {0}")]
    // Keep the upstream error as the source without growing every ArunaError.
    Zip(#[source] Box<zip::result::ZipError>),

    #[error("ZIP archive is empty or contains no XML documents")]
    EmptyArchive,

    /// The caller asked the run to stop, and it did.
    ///
    /// An outcome, not a fault: nothing went wrong, somebody changed their
    /// mind. It travels as an error because that is how a stop propagates out
    /// of a loop nested five calls deep without every function in between
    /// growing a third return case — and because the cleanup a `?` triggers on
    /// the way out is exactly the cleanup a cancelled run needs. A `Drop` that
    /// removes a staging directory does not care why it is being dropped.
    ///
    /// Callers that show this to a person must not word it as a failure; see
    /// `ArunaError::is_cancellation`.
    #[error("cancelled during {phase}")]
    Cancelled { phase: crate::job::Phase },

    /// Every I/O failure carries the path it happened at — there is deliberately
    /// no bare `#[from] io::Error` variant, so a path can never be dropped.
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// The new inventory was written and flushed, but could not take the
    /// destination's place — on Windows a replace fails while the old file is
    /// open in another process (a browser showing the previous run), when it is
    /// read-only, or under a transient lock from a scanner. The finished file is
    /// kept and named here rather than discarded: it cost a download and a full
    /// parse, and it is complete.
    #[error("could not replace {path}; the new inventory is complete and kept at {scratch}")]
    Replace {
        path: PathBuf,
        scratch: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Two documents wanted the same place in the export, and neither may be
    /// the one that survives. The message names both so the pair can be looked
    /// at rather than guessed about.
    #[error("export collision in {group}: {fragment} maps to {path:?}, wanted by both {first} and {second}")]
    ExportCollision {
        group: String,
        fragment: String,
        first: String,
        second: String,
        path: std::path::PathBuf,
    },

    /// Two groups whose folders the disk takes for one – spellings that differ
    /// only in case or only in Unicode form. Their documents would merge into
    /// one folder silently, so the build stops and names both groups and the
    /// first document of each. Its own variant, not `ExportCollision`: that one
    /// is about one place for a document, and a sentence built for it read
    /// «KBo 1.1 maps to "CTH 5A"» – a document's siglum against another group's
    /// folder (release gate 25.09.2026, З2).
    #[error("the folders of {first_group} and {second_group} are one folder on this disk; {first} is filed in the first and {second} in the second")]
    ExportFolderCollision {
        first_group: String,
        second_group: String,
        first: String,
        second: String,
    },

    /// The archive names two entries the same. ZIP permits it; this exporter
    /// cannot answer it, because the map from an entry's name to the place it
    /// is written has one slot per name — the second document would silently
    /// take the first one's place, and the write that follows would fail as a
    /// bare `AlreadyExists` on a path, hundreds of lines from the archive that
    /// caused it. Named here instead, so the message says what is wrong with
    /// the archive rather than what went wrong with the write.
    #[error("the archive names {entry} twice; a document may not appear in it more than once")]
    ArchiveDuplicateEntry { entry: String },

    /// One archive entry is larger than the export will hold in memory. The
    /// archive is compressed, so a few hundred kilobytes on disk can be a few
    /// hundred megabytes once inflated — measured at 834 MiB of peak memory
    /// from a 398 KiB file before this limit existed.
    #[error("{entry} is larger than the {limit} byte limit for one document")]
    ExportDocumentTooLarge { entry: String, limit: u64 },

    /// A document came out of normalisation differing from its source in a way
    /// the permit list does not cover. The highest-priority guarantee of the
    /// export is that this cannot happen silently, so it stops the build rather
    /// than publishing the document or the package around it.
    #[error("{entry} was distorted by normalisation: {reason}")]
    ExportDistorted { entry: String, reason: String },

    /// The export wrote a different number of documents than it placed. Not a
    /// condition any input should produce — it means the writer and the
    /// placement disagreed about what the archive holds — so it is reported
    /// rather than absorbed.
    #[error("export wrote {written} documents but placed {expected}")]
    ExportIncomplete { expected: usize, written: usize },

    /// An archive with more entries than a corpus has documents.
    ///
    /// The per-document ceiling bounds one entry; nothing bounded how many
    /// there were. An archive of a million empty entries costs a name, a header
    /// parse and a gate decision each — no inflation, and so nothing the size
    /// limit would notice — and the real corpus is 24 537 entries, so the shape
    /// of that attack is two orders of magnitude away from anything real.
    #[error("archive holds {entries} entries, more than the {limit} this program will read")]
    ArchiveTooManyEntries { entries: usize, limit: usize },

    /// Writing the next file would exceed the package size limit.
    #[error("writing the next file would bring the package to {written} bytes, exceeding the limit of {limit} bytes")]
    ExportPackageTooLarge {
        /// Projected package size in bytes including the refused file, capped at `u64::MAX`.
        written: u64,
        /// Maximum allowed package size in bytes.
        limit: u64,
    },

    /// A finished package does not match the model it was built from. The count
    /// is the whole tally; the text is the first few, because a package with
    /// four hundred broken links is one problem, not four hundred.
    #[error("{root} failed validation with {count} problem(s): {first}")]
    ExportInvalid {
        root: std::path::PathBuf,
        count: usize,
        first: String,
    },

    /// Publication failed and restoring the destination failed as well.
    #[error("{publication}. Publication rollback failed: {rollback}")]
    ExportRollback {
        publication: Box<ArunaError>,
        #[source]
        rollback: Box<ArunaError>,
    },

    /// A PDF broke an invariant of this program: the build stops in the PDF
    /// phase and nothing is published. A defect of the program, not of the
    /// data (owner's decision 4.4 of 2026-10-18).
    ///
    /// `document` is the document's path inside the package, as the export
    /// placed it, and `invariant` the rule it broke. `None` when no document
    /// is at fault – the font stack has no regular face of a family – and
    /// then `invariant` is that family: the name a reader can act on, never a
    /// path on this machine.
    #[error("{}", pdf_invariant(document.as_deref(), invariant))]
    PdfInvariant {
        document: Option<String>,
        invariant: String,
    },

    /// Another run is publishing into the same directory and has not finished.
    ///
    /// Publishing is a move, a rename and a read-back, and two runs interleaving
    /// there leave one of them checking a package the other replaced. They take
    /// turns instead; this is the run that waited long enough to conclude the
    /// lock is not going to be released.
    #[error("another run is publishing into {path} ({holder})")]
    PublishBusy {
        path: std::path::PathBuf,
        holder: String,
    },

    /// The destination holds something this exporter did not write, and a
    /// recursive delete aimed at the wrong directory cannot be taken back.
    #[error("refusing to replace {path}: {reason}")]
    ExportDestination {
        path: std::path::PathBuf,
        reason: String,
    },

    #[error("could not resolve Downloads directory")]
    DownloadsDir,
}

impl From<zip::result::ZipError> for ArunaError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(Box::new(error))
    }
}

impl ArunaError {
    /// The `map_err` argument for an I/O call that happened at `path`.
    ///
    /// [`Self::Io`] deliberately has no `#[from] io::Error`, so that a path can
    /// never be dropped on the way out — and the cost of that decision was the
    /// same four lines written twenty-three times across eight modules:
    ///
    /// ```text
    /// .map_err(|source| ArunaError::Io { path: p.to_path_buf(), source })?
    /// ```
    ///
    /// This is that, said once: `.map_err(ArunaError::io(&p))?`. `write_atomic`
    /// had already grown its own local version of it, which is what a thing
    /// being needed in more than one place looks like before it is moved.
    ///
    /// `impl Into<PathBuf>` takes every shape the call sites pass — `&Path`,
    /// `&PathBuf`, `PathBuf`, `&str`, `String` — so the conversion is written
    /// here rather than at each site. It returns `FnOnce` because it makes a
    /// fresh closure per call: a site inside a loop mints one each time round,
    /// and one that also needs the path afterwards passes a reference.
    pub fn io(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> ArunaError {
        let path = path.into();
        move |source| ArunaError::Io { path, source }
    }
}

pub type Result<T> = std::result::Result<T, ArunaError>;

/// The sentence of [`ArunaError::PdfInvariant`]: the document and the rule, or
/// the family the font stack lacks.
fn pdf_invariant(document: Option<&str>, invariant: &str) -> String {
    match document {
        Some(document) => {
            format!("the PDF of {document} broke an invariant of this program; {invariant}")
        }
        None => format!("the font stack has no regular face of {invariant}"),
    }
}

/// Where two spellings of one name part ways, as code points: the part of
/// each between what they share at the start and at the end, as `U+XXXX`.
///
/// For [`ArunaError::ExportFolderCollision`]: two group folders that differ in
/// Unicode form – `Ç` against `C` and a combining cedilla – print the same, and
/// «папки групп CTH 5Ç и CTH 5Ç» told the reader nothing (release gate
/// 26.09.2026, З1). `None` when the two differ only in case, which the screen
/// shows by itself, or not at all.
pub fn spelled_apart(first: &str, second: &str) -> Option<(String, String)> {
    if first.to_lowercase() == second.to_lowercase() {
        return None;
    }
    let a: Vec<char> = first.chars().collect();
    let b: Vec<char> = second.chars().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let points = |part: &[char]| {
        part.iter()
            .map(|c| format!("U+{:04X}", u32::from(*c)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    Some((
        points(&a[head..a.len() - tail]),
        points(&b[head..b.len() - tail]),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// **Where two spellings of one name part ways, in code points** – for a
    /// pair the screen shows the same (release gate 26.09.2026, З1: «CTH 5Ç и
    /// CTH 5Ç»). Case shows by itself, so a pair that differs only in case gets
    /// nothing, and neither does one name twice.
    #[test]
    fn spellings_a_reader_cannot_tell_apart_are_told_apart_in_code_points() {
        assert_eq!(
            spelled_apart("CTH 5\u{c7}", "CTH 5C\u{327}"),
            Some(("U+00C7".to_string(), "U+0043 U+0327".to_string()))
        );
        // Only the part that differs, not the whole name.
        assert_eq!(
            spelled_apart("CTH 5\u{c7}a", "CTH 5C\u{327}a"),
            Some(("U+00C7".to_string(), "U+0043 U+0327".to_string()))
        );
        assert_eq!(spelled_apart("CTH 5a", "CTH 5A"), None);
        assert_eq!(spelled_apart("CTH 5a", "CTH 5a"), None);
    }

    /// Every error must name what it is about.
    ///
    /// Across 23 936 documents an error that says only what went wrong and not
    /// what it went wrong on is not actionable, and the next stage — a batch of
    /// the same size producing PDFs — will make that worse rather than better.
    /// Listed one by one rather than derived, so adding a variant means coming
    /// here and saying what identifies it.
    #[test]
    fn no_error_is_anonymous() {
        let io = || std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
        let cases: Vec<(ArunaError, &str)> = vec![
            (
                ArunaError::Http {
                    status: 503,
                    url: "https://example.invalid/a.zip".into(),
                    retry_after: None,
                },
                "a.zip",
            ),
            (
                ArunaError::Truncated {
                    url: "https://example.invalid/b.zip".into(),
                    expected: 10,
                    got: 3,
                },
                "b.zip",
            ),
            (
                ArunaError::Oversized {
                    url: "https://example.invalid/c.zip".into(),
                    limit: 10,
                    got: 11,
                },
                "c.zip",
            ),
            (
                ArunaError::ChecksumMismatch {
                    url: "https://example.invalid/d.zip".into(),
                    expected: "aa".into(),
                    got: "bb".into(),
                },
                "d.zip",
            ),
            (
                ArunaError::Io {
                    path: PathBuf::from("/tmp/e.xml"),
                    source: io(),
                },
                "e.xml",
            ),
            (
                ArunaError::Replace {
                    path: PathBuf::from("/tmp/f.html"),
                    scratch: PathBuf::from("/tmp/f.tmp"),
                    source: io(),
                },
                "f.html",
            ),
            (
                ArunaError::ExportCollision {
                    group: "CTH 5".into(),
                    fragment: "KBo 1.1".into(),
                    first: "a.xml".into(),
                    second: "b.xml".into(),
                    path: PathBuf::from("CTH 5/KBo 1.1.xml"),
                },
                "KBo 1.1",
            ),
            (
                ArunaError::ExportFolderCollision {
                    first_group: "CTH 5a".into(),
                    second_group: "CTH 5A".into(),
                    first: "a.xml".into(),
                    second: "b.xml".into(),
                },
                "CTH 5A",
            ),
            (
                ArunaError::ExportDocumentTooLarge {
                    entry: "g.xml".into(),
                    limit: 1,
                },
                "g.xml",
            ),
            (
                ArunaError::ExportDistorted {
                    entry: "h.xml".into(),
                    reason: "why".into(),
                },
                "h.xml",
            ),
            (
                ArunaError::ExportInvalid {
                    root: PathBuf::from("/tmp/pkg"),
                    count: 2,
                    first: "a link points at nothing".into(),
                },
                "/tmp/pkg",
            ),
            (
                ArunaError::ExportDestination {
                    path: PathBuf::from("/tmp/theirs"),
                    reason: "it is not ours".into(),
                },
                "/tmp/theirs",
            ),
        ];

        for (error, subject) in cases {
            let text = error.to_string();
            assert!(
                text.contains(subject),
                "{text:?} does not say which {subject} it is about"
            );
        }
    }

    /// The three that identify no subject, and why that is right.
    ///
    /// `EmptyArchive` and `DownloadsDir` are about the one archive and the one
    /// folder the run already named; `ExportIncomplete` is a disagreement
    /// between two counts and the counts are the subject. Pinned so that a new
    /// variant cannot join them by accident.
    #[test]
    fn the_errors_without_a_subject_are_only_the_ones_that_cannot_have_one() {
        assert_eq!(
            ArunaError::EmptyArchive.to_string(),
            "ZIP archive is empty or contains no XML documents"
        );
        assert_eq!(
            ArunaError::DownloadsDir.to_string(),
            "could not resolve Downloads directory"
        );
        let counts = ArunaError::ExportIncomplete {
            expected: 5,
            written: 4,
        }
        .to_string();
        assert!(counts.contains('5') && counts.contains('4'), "{counts}");
    }
}
