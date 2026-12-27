//! Shared TLHdig core for the Aruna desktop reader and CLI.
//!
//! Package export preserves XML and produces PDFs, an HTML inventory and a manifest.
//! The standalone inventory entry point is separate from complete package export.

// The compiler holds this, not a reviewer and not a tool: `cargo-geiger` was
// excluded from this project because it will not install here, and this is what
// replaced it for our own code. It says nothing about the dependency tree,
// which is `cargo-deny`'s subject.
//
// It binds this crate alone. `tests/cli_process.rs` calls `libc::kill` to stop
// the binary mid-run, and an integration test is a crate of its own, so the
// attribute neither covers it nor could: sending a signal to a child process
// has no safe equivalent in `std`.
#![forbid(unsafe_code)]

pub mod app;
pub mod archive;
pub mod cache;
pub mod catalog;
pub mod cth_titles;
mod diagnostics;
pub mod document;
pub mod download;
pub mod editions;
pub mod error;
pub mod export;
pub mod fonts;
pub mod html;
pub mod job;
mod json;
pub mod md5;
pub mod order;
pub mod parse;
pub mod paths;
pub mod pdf;
pub mod presentation;
pub mod progress;
pub mod sha256;
pub mod style;
pub mod xml_scan;
pub mod xml_wellformed;
pub mod zenodo;

use error::{ArunaError, Result};
use job::{Job, Phase};
use progress::Event;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The Beta 0.3 reference record for callers explicitly requesting the historical archive.
pub const ZENODO_RECORD: u64 = 20328284;

/// Historical provenance label for Beta 0.3 fixtures and explicit low-level exports.
pub const SOURCE_LABEL: &str = "Zenodo record 20328284 — TLHdig Beta 0.3";

/// The people credited with the corpus, in the order the record names them,
/// each with the city they worked in.
///
/// Read from `metadata.creators` of Zenodo record 20328284. The record gives an
/// institution rather than a city — `University of Würzburg` for Müller and
/// Schwemer, `Johannes Gutenberg University Mainz` for Prechel, `Philipps
/// University of Marburg` for Rieken. The city is written out here instead of
/// being cut from the institution's name at runtime: a rule that finds the
/// place inside `Johannes Gutenberg University Mainz` is guesswork that happens
/// to work on these four, and would quietly produce nonsense on a fifth.
///
/// Names are given as a reader writes them. The record stores them
/// surname-first (`Müller, Gerfrid`), which is how a catalogue sorts people,
/// not how a credit line reads.
///
/// Pinned rather than fetched. The site never talks to Zenodo, and a run served
/// from the cache stays offline by design — a credit that arrived over the
/// network would be missing in exactly the places it has to appear.
#[cfg(test)]
pub(crate) const CORPUS_AUTHORS: [(&str, &str); 4] = [
    ("Gerfrid Müller", "Würzburg"),
    ("Doris Prechel", "Mainz"),
    ("Elisabeth Rieken", "Marburg"),
    ("Daniel Schwemer", "Würzburg"),
];

/// Full pipeline: download → parse → write HTML → return output path.
///
/// When `local_zip` is `Some`, the download step is skipped (tests / offline).
///
/// `job` is what the run owes its caller: where to say what it is doing, and
/// whether to keep going. The binary passes a job over [`progress::Stderr`]
/// that is never cancelled; a test passes [`job::Job::unattended`]; a window
/// passes one it holds the cancellation handle for. Nothing below this line
/// prints on its own authority, and nothing below it runs to completion when
/// the caller has asked it to stop.
pub fn run(local_zip: Option<&Path>, job: &Job<'_>) -> Result<PathBuf> {
    job.check(if local_zip.is_some() {
        Phase::Parsing
    } else {
        Phase::Obtaining
    })?;
    // Asked before anything expensive: the inventory is written last, and a
    // destination that will refuse it refuses it just as well now.
    let out = paths::output_html_path()?;
    paths::check_output_writable(&out)?;

    let (source, edition) = match local_zip {
        Some(p) => (cache::Archive::Cached(p.to_path_buf()), None),
        None => {
            let (archive, selected) = editions::obtain(None, job, None)?;
            (archive, Some(selected))
        }
    };

    let written = (|| -> Result<PathBuf> {
        job.report(Event::ParsingArchive);
        let (records, edition) = archive::parse_identified(source.path(), job, edition.as_ref())?;
        job.report(Event::Indexed {
            manuscripts: records.len(),
        });

        job.check(Phase::Exporting)?;
        let generated_at = format_now_utc();
        let label = edition.as_ref().map_or_else(
            || "Local archive; edition not identified".into(),
            editions::Edition::citation,
        );
        let html = html::render(
            &presentation::CorpusPresentation::plain(&records, &label),
            &generated_at,
            edition.as_ref(),
        );

        // Atomic: a failure here must not destroy the inventory an earlier run
        // left in place — see `paths::write_atomic`.
        let out = out.with_file_name(editions::edition_inventory(edition.as_ref()));
        job.check(Phase::Publishing)?;
        paths::write_atomic(&out, html.as_bytes())?;
        Ok(out)
    })();

    // Whatever the outcome, and that is a decision reversed on 2026-09-19. This
    // kept the copy after a failure "because the partial state is worth
    // inspecting", while `app::build_corpus_into` cleared it either way and
    // said why — two opposite answers to one question, and the reader who paid
    // for the disagreement was the one who pressed Cancel during the parse:
    // 71 MiB stayed in the temporary directory, where nothing sweeps.
    //
    // There is no partial state to inspect. The copy is the whole archive,
    // already verified against its digest, or it is nothing at all — an
    // uncommitted `.part` is dropped by `download::Scratch`. And a cancelled
    // run is not a failure to inspect at all: `docs/FRONTEND-CONTRACT.md` §3
    // has the rule this now keeps — "stopping and failing leave the same thing
    // behind, by the same mechanism".
    cache::discard(&source);

    written
}

/// The archive: from the cache when it is there, otherwise downloaded.
///
/// A hit costs the 267 ms of rereading 71 MiB to check the digest; a miss costs
/// the download, which is about a minute. That is the whole reason this exists.
///
/// Takes the url and digest rather than reading the pinned constants, so the
/// orchestration can be pointed at a local server. It could not be before, and
/// the cost of that showed up in coverage: every test reaches the parse through
/// `ARUNA_ZIP`, which skips this function entirely, so the piece that decides
/// between a cached archive and a downloaded one — the difference between a
/// two-second run and a one-minute one — was the least tested code in the
/// program. Its parts each had tests; nothing exercised the wiring.
pub fn obtain_archive(url: &str, md5: &str, job: &Job<'_>) -> Result<cache::Archive> {
    if url == download::ZENODO_ZIP_URL && md5.eq_ignore_ascii_case(download::ZENODO_ZIP_MD5) {
        obtain_archive_advised_by(url, md5, job, zenodo::latest_release)
    } else {
        cached_download(url, md5, job, None)
    }
}

/// Where a run learns what Zenodo publishes.
///
/// A parameter rather than a call written into [`download_archive`], because as
/// a call it reached the network from tests that say they do not. Every test
/// that points [`obtain_archive`] at a local server was also asking zenodo.org
/// about the pinned record — invisibly, since the local server counts no
/// request for it. On a day the API answered in eight seconds that cost ten
/// seconds a test, and one of them asserts it finishes in under two, which is
/// how this was found rather than read.
pub(crate) type ReleaseLookup = fn(u64) -> Result<zenodo::Release>;

/// As [`obtain_archive`], with the release lookup given — the tests need one
/// that does not reach Zenodo.
///
/// The lookup answers for the *pinned* record, not for `url`: what it is asked
/// is which edition of the corpus is current, and that question has one answer
/// wherever this run happens to be fetching bytes from.
pub fn obtain_archive_advised_by(
    url: &str,
    md5: &str,
    job: &Job<'_>,
    releases: ReleaseLookup,
) -> Result<cache::Archive> {
    cached_download(url, md5, job, Some(releases))
}

fn cached_download(
    url: &str,
    md5: &str,
    job: &Job<'_>,
    releases: Option<ReleaseLookup>,
) -> Result<cache::Archive> {
    let Some(dir) = cache_for_run(job) else {
        return download_unkept(url, md5, job, releases);
    };

    // Leftovers from runs that were killed mid-download; see `sweep_unfinished`.
    cache::sweep_unfinished(&dir);

    // The cache reports why it missed rather than printing about it: a rejected
    // file and an empty directory are the same outcome — download — and only
    // one of them is worth telling the reader about.
    match cache::lookup(&dir, url, md5, job)? {
        cache::Lookup::Hit(hit) => {
            job.report(Event::ArchiveFromCache { path: &hit });
            return Ok(cache::Archive::Cached(hit));
        }
        cache::Lookup::Rejected => job.report(Event::CachedArchiveRejected),
        cache::Lookup::Absent => {}
    }

    // The directory exists already: `cache::is_usable` created it to find out
    // whether it could be written to.
    let dest = dir.join(cache::archive_name(url, md5));
    download_archive(url, md5, &dest, job, releases)?;
    job.report(Event::ArchiveKept { path: &dest });
    // A new edition may reuse the previous archive name. Keep its verified bytes for offline use.
    if releases.is_some() {
        cache::prune(&dir, &dest);
    }
    Ok(cache::Archive::Cached(dest))
}

/// The cache directory to use this run, or `None` to do without one.
///
/// Two ways to have no cache, and neither is a reason to fail: a platform that
/// offers nowhere to keep files, and a directory that cannot be written to —
/// a restricted account, a read-only volume, a permissions repair gone wrong.
/// The second used to end the run with a permission error before a byte was
/// fetched, though the archive was there for the taking and the run needed the
/// cache for nothing but speed.
fn cache_for_run(job: &Job<'_>) -> Option<PathBuf> {
    let dir = cache::cache_dir()?;
    if cache::is_usable(&dir) {
        return Some(dir);
    }
    // Said out loud: the next run will pay the download again, and the reader
    // is the only one who can do anything about the directory.
    job.report(Event::CacheUnusable { dir: &dir });
    None
}

/// Download into a scratch directory this run owns, and does not keep.
///
/// Costs the download on every run, which is the price of having nowhere to put
/// the archive. [`run`] removes the directory when it is done with it.
fn download_unkept(
    url: &str,
    md5: &str,
    job: &Job<'_>,
    releases: Option<ReleaseLookup>,
) -> Result<cache::Archive> {
    let work_dir = work_dir_for_process();
    fs::create_dir_all(&work_dir).map_err(ArunaError::io(&work_dir))?;
    let dest = work_dir.join(cache::archive_name(url, md5));
    match download_archive(url, md5, &dest, job, releases) {
        Ok(()) => Ok(cache::Archive::Temporary(dest)),
        Err(err) => {
            // The file is already gone — `download::Scratch` drops a `.part`
            // that was never committed — but the directory this call made
            // outlived every failure, and nothing sweeps the temporary
            // directory. Without recursion, for the reason `cache::discard`
            // gives: the directory is the process's, not this call's.
            let _ = fs::remove_dir(&work_dir);
            Err(err)
        }
    }
}

/// Fetch the archive to `dest`, saying first what Zenodo publishes.
///
/// Both download paths come through here, so a run without a usable cache is
/// told about a republished archive exactly as a run with one is. The release
/// check is asked here and nowhere else: the network is required anyway at this
/// point and one small request costs nothing against 71 MiB, while a run served
/// from the cache stays offline and stays fast.
///
/// *Which* lookup is asked comes in as [`ReleaseLookup`] rather than being
/// named here, so a test driving this at a local server does not have to reach
/// Zenodo to do it.
fn download_archive(
    url: &str,
    md5: &str,
    dest: &Path,
    job: &Job<'_>,
    releases: Option<ReleaseLookup>,
) -> Result<()> {
    if let Some(variable) = download::unusable_proxy() {
        job.report(Event::ProxyUnusable { variable });
    }
    if let Some(lookup) = releases {
        announce_release(job, lookup);
    }
    job.report(Event::DownloadStarted);
    // The download lands through a scratch file and a rename, so an interrupted
    // run cannot leave half an archive under a name that promises a whole one.
    download::download_verified(url, dest, Some(md5), job)
}

/// Say what Zenodo publishes, when it differs from what this build expects.
///
/// Advisory in both directions: a repository that will not answer is not a
/// reason to refuse an archive it will happily serve, and what it says never
/// overrides the pinned digest — see [`zenodo::advice`].
fn announce_release(job: &Job<'_>, releases: ReleaseLookup) {
    match releases(ZENODO_RECORD) {
        Ok(latest) => {
            if let Some(notice) = zenodo::advice(ZENODO_RECORD, download::ZENODO_ZIP_MD5, &latest) {
                job.progress().report_zenodo_notice(&notice);
            }
        }
        Err(err) => {
            // The innermost cause, not the chain: our wrapper and the HTTP
            // client both name the URL, and this is an aside on the way to a
            // download that is about to report its own failures properly.
            let cause = std::error::Error::source(&err)
                .map_or_else(|| err.to_string(), std::string::ToString::to_string);
            job.report(Event::ZenodoUnreachable { cause: &cause });
        }
    }
}

/// Scratch directory for this process.
///
/// The path carries the process id: with a fixed name two concurrent runs
/// downloaded into the same file and each read the other's half-written bytes.
fn work_dir_for_process() -> PathBuf {
    std::env::temp_dir().join(format!("aruna-work.{}", std::process::id()))
}

/// The moment the inventory was generated, as the document prints it.
///
/// UTC, and named so. It said `local` while it had never formatted anything
/// but UTC — the one thing a reader comparing two inventories from different
/// machines has to be sure of. No chrono: the civil-date arithmetic below is
/// twenty lines and this is the only date the program handles.
fn format_now_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // Manual YYYY-MM-DD HH:MM:SS UTC from unix seconds (civil algorithm).
    let (y, m, d, hh, mm, ss) = civil_from_unix(secs);
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02} UTC")
}

/// Howard Hinnant civil-from-days algorithm (UTC).
fn civil_from_unix(secs: u64) -> (i32, u32, u32, u32, u32, u32) {
    let ss = (secs % 60) as u32;
    let mins = secs / 60;
    let mm = (mins % 60) as u32;
    let hours = mins / 60;
    let hh = (hours % 24) as u32;
    let days = (hours / 24) as i64;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64 + era * 400) as i32;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d, hh, mm, ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A proxy the run cannot use is said before anything is fetched.**
    ///
    /// nextest runs each test in its own process, so the variable set here
    /// reaches no other test. The address is a closed port: the download
    /// fails, and what matters is what was said first.
    #[test]
    fn an_unusable_proxy_is_said_before_the_download() {
        struct Told(std::sync::Mutex<Vec<String>>);
        impl crate::progress::Progress for Told {
            fn report(&self, event: Event<'_>) {
                if let Ok(mut told) = self.0.lock() {
                    told.push(event.to_string());
                }
            }
        }
        fn unreachable(_: u64) -> Result<zenodo::Release> {
            Err(ArunaError::EmptyArchive)
        }
        for name in download::PROXY_VARIABLES {
            std::env::remove_var(name);
        }
        std::env::set_var("ALL_PROXY", "socks5://127.0.0.1:9");
        let told = Told(std::sync::Mutex::new(Vec::new()));
        let cancel = crate::job::Cancel::new();
        let dir = tempfile::tempdir().expect("tempdir");
        let _ = download_archive(
            "http://127.0.0.1:9/archive.zip",
            "0",
            &dir.path().join("a.zip"),
            &Job::new(&told, &cancel),
            Some(unreachable),
        );
        std::env::remove_var("ALL_PROXY");
        let told = told.0.into_inner().expect("told");
        assert_eq!(
            told.first().map(String::as_str),
            Some("The proxy named in ALL_PROXY cannot be used; connecting directly."),
            "{told:#?}"
        );
    }

    /// Two runs must never share a scratch directory — that is the whole point
    /// of putting the process id in the name.
    #[test]
    fn work_dir_is_process_scoped() {
        let dir = work_dir_for_process();
        let name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .expect("work dir has a name");
        assert_eq!(name, format!("aruna-work.{}", std::process::id()));
        assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
        assert_eq!(dir, work_dir_for_process(), "must be stable within a run");
    }

    /// The attribution the reader sees must name the record the tool fetches.
    ///
    /// `SOURCE_LABEL` spells out the record number a second time, in prose, and
    /// nothing so far connected the two: republishing the archive means editing
    /// `ZENODO_ZIP_URL` and `ZENODO_ZIP_MD5` — the digest mismatch makes
    /// forgetting the second one loud — while a stale label goes on quietly
    /// crediting the old record on the page and in the catalog the site ships.
    /// Derive the number from the URL so that edit cannot be half-finished.
    ///
    /// The record number is written out three times — in the URL, in the
    /// attribution and as [`ZENODO_RECORD`] — and only the URL is load-bearing.
    /// Deriving the others from it is what keeps a republished archive from
    /// leaving one of them behind.
    #[test]
    fn the_pinned_record_is_the_one_downloaded() {
        let from_url: u64 = download::ZENODO_ZIP_URL
            .split("/records/")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .and_then(|id| id.parse().ok())
            .expect("the Zenodo URL names a record");
        assert_eq!(
            ZENODO_RECORD, from_url,
            "the record asked about is not the record downloaded from"
        );
    }

    /// The label no longer repeats the file name, so there is nothing else here
    /// to check: a reader cites the record, and the ZIP's name was noise in a
    /// line that has to fit on one.
    #[test]
    fn source_label_names_the_record_it_downloads() {
        let url = download::ZENODO_ZIP_URL;
        let record = url
            .split("/records/")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .expect("the Zenodo URL names a record");

        assert!(
            SOURCE_LABEL.contains(&format!("record {record}")),
            "SOURCE_LABEL credits a different record than {url} — it reads {SOURCE_LABEL:?}"
        );
    }

    /// The shape of the line, spelled out once so a change to it is a change
    /// someone made on purpose: names as a reader writes them, the city alone
    /// in the brackets, separated by commas.
    #[test]
    fn corpus_authors_line_names_each_author_with_their_city() {
        assert_eq!(
            editions::known_digest(download::ZENODO_ZIP_MD5)
                .expect("reference edition")
                .authors(),
            "Gerfrid Müller (Würzburg), Doris Prechel (Mainz), \
             Elisabeth Rieken (Marburg), Daniel Schwemer (Würzburg)"
        );
    }

    /// The brackets hold a place, not an employer. The Zenodo record gives an
    /// affiliation — `Johannes Gutenberg University Mainz` — and copying one
    /// across is the way this list would go wrong.
    #[test]
    fn no_author_is_credited_to_an_institution() {
        for (name, city) in CORPUS_AUTHORS {
            let lowered = city.to_lowercase();
            assert!(
                !["university", "universität", "institute", "academy"]
                    .iter()
                    .any(|word| lowered.contains(word)),
                "{name} is credited to an institution rather than a city: {city}"
            );
        }
    }

    #[test]
    fn civil_epoch() {
        let (y, m, d, hh, mm, ss) = civil_from_unix(0);
        assert_eq!((y, m, d, hh, mm, ss), (1970, 1, 1, 0, 0, 0));
    }

    #[test]
    fn civil_known_date() {
        // 2026-08-10 00:00:00 UTC
        // unix for 2026-01-01 00:00:00 = 1767225600 (approx) — compute via known
        // 2020-01-01 00:00:00 UTC = 1577836800
        let (y, m, d, ..) = civil_from_unix(1_577_836_800);
        assert_eq!((y, m, d), (2020, 1, 1));
    }
}
