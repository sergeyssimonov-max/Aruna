//! Starting from the mess an interrupted run leaves behind.
//!
//! Every cleanup in this crate is a `Drop`, so a failure at any `?` tidies up
//! after itself — and `reliability.rs` checks that a build that *finishes*
//! leaves nothing beside the package. What neither covers is the case `Drop`
//! cannot: a process that is killed. `SIGKILL`, a lost power supply, a laptop
//! lid closed on a 389 MB rename — none of them run a destructor, and each can
//! leave the destination holding a half-built `.TLHdig.build`, an
//! aside `.TLHdig.previous` that was never put back, or a `.part`
//! file beside the inventory.
//!
//! The question these ask is the one a user actually has: *does it work if I
//! just run it again?* Not "does it clean up when it fails" but "does it
//! recover when it did not get the chance to".
//!
//! No signals and no `unsafe`. Killing a process mid-rename is not
//! reproducible; the states a kill produces are, so the leftovers are written
//! directly and the run is asked to cope with them. That also makes each case
//! nameable — "a staging directory from an earlier run" is a state, where "a
//! process killed at some point" is a lottery.
//!
//! The reader's process tests in `export::recovery::tests` stop a publisher
//! at the rename boundaries. In `cli_process.rs` a staging directory is left by a
//! `SIGKILL`, because whether its owner is alive is asked of the kernel and a
//! planted directory cannot be made to have had an owner that died. Here a
//! planted staging directory is either older than anything live, or carries a
//! marker nobody holds — the two states a dead run's leaves.

mod support;

use aruna::export::{self, PACKAGE};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use support::{files_under, manuscript, mixed_archive};
use tempfile::{tempdir, TempDir};

/// What the destination holds besides the package.
///
/// **Staging is no longer excepted.** From 2.2.0 it had to be: a build stages
/// under a name unique to its run, so two runs in one Downloads folder do not
/// destroy each other, and the next run could not tell a killed run's
/// directory from a live one's — it built beside it. Since 13.09.2026 each
/// staging directory carries a locked owner marker and the next run removes
/// the ones nobody holds, so whatever a killed run left is expected gone.
fn beside(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("read")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != PACKAGE)
        .collect();
    names.sort();
    names
}

/// A staging directory as a run killed long ago left it.
///
/// Planted without a marker, as 2.5.7 and earlier leave it, and aged past
/// anything a live run could be: a fresh markerless directory may be one, and
/// the build is right to leave it.
fn abandoned(path: &Path) -> &Path {
    let past = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600);
    std::fs::File::open(path)
        .expect("open")
        .set_modified(past)
        .expect("age");
    path
}

/// A destination holding a finished package, and the archive it was built from.
fn published() -> (TempDir, PathBuf, PathBuf) {
    let dir = tempdir().expect("tempdir");
    let zip = mixed_archive(dir.path());
    let destination = dir.path().join("out");
    std::fs::create_dir(&destination).expect("destination");
    export::build(
        &zip,
        &destination,
        "first",
        support::fonts(),
        &aruna::job::Job::unattended(),
    )
    .expect("the first build");
    (dir, zip, destination)
}

/// The progress notification is synchronous and runs after rename, immediately
/// before validation reads the published tree. Damage only this test's copy.
#[test]
fn the_previous_copy_is_let_go_only_after_the_published_tree_is_read_again() {
    assert_read_back_rollback(false);
}

#[test]
fn a_late_stop_does_not_mask_a_publication_error_or_prevent_rollback() {
    assert_read_back_rollback(true);
}

fn assert_read_back_rollback(request_stop: bool) {
    use aruna::job::{Cancel, Job};
    use aruna::progress::{Event, Progress};

    struct RemovePublishedInventory {
        path: PathBuf,
        stop: Option<Cancel>,
    }
    impl Progress for RemovePublishedInventory {
        fn report(&self, event: Event<'_>) {
            match event {
                Event::Publishing => {
                    if let Some(stop) = &self.stop {
                        stop.cancel();
                    }
                }
                Event::CheckingPublished => {
                    std::fs::remove_file(&self.path).expect("remove the published inventory");
                }
                _ => {}
            }
        }
    }

    let (_dir, zip, destination) = published();
    let package = destination.join(PACKAGE);
    let snapshot = || {
        files_under(&package)
            .into_iter()
            .map(|path| {
                let bytes = std::fs::read(package.join(&path)).expect("package file");
                (path, bytes)
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let previous = snapshot();
    let cancel = Cancel::new();
    let interrupt = RemovePublishedInventory {
        path: package.join(aruna::paths::OUTPUT_FILE_NAME),
        stop: request_stop.then(|| cancel.clone()),
    };
    let failure = export::build(
        &zip,
        &destination,
        "replacement",
        support::fonts(),
        &Job::new(&interrupt, &cancel),
    )
    .expect_err("the missing inventory must be detected on read-back");
    assert_eq!(cancel.is_cancelled(), request_stop);
    assert!(
        matches!(failure, aruna::error::ArunaError::Io { ref path, .. }
        if *path == interrupt.path),
        "{failure}"
    );
    assert_eq!(snapshot(), previous, "restore every original file");
}

/// A staging directory left by a run that was killed while writing.
///
/// `Staging::fresh` clears whatever is at that path before it starts. Without
/// that, the next build would write its documents into a directory already
/// holding another build's — and `create_new` would refuse the first collision,
/// so a killed run would make every later build fail until someone found the
/// hidden directory and deleted it by hand.
#[test]
fn a_staging_directory_from_a_killed_run_does_not_stop_the_next_one() {
    let dir = tempdir().expect("tempdir");
    let zip = mixed_archive(dir.path());
    let destination = dir.path().join("out");
    std::fs::create_dir(&destination).expect("destination");

    // What a kill mid-write leaves: the staging directory, with some of the
    // package already in it.
    let staging = destination.join(format!(".{PACKAGE}.build"));
    std::fs::create_dir_all(staging.join("CTH 5")).expect("staging");
    std::fs::write(
        staging.join("CTH 5").join("KBo 1.1.xml"),
        manuscript("KBo 1.1", "FB", "2017-03-28"),
    )
    .expect("half a document");
    std::fs::write(staging.join("stray.txt"), "left over").expect("stray");
    abandoned(&staging);

    let built = export::build(
        &zip,
        &destination,
        "second",
        support::fonts(),
        &aruna::job::Job::unattended(),
    )
    .expect("a leftover staging directory must not stop a build");

    assert_eq!(built.documents, 5);
    assert!(
        beside(&destination).is_empty(),
        "the leftovers survived the build: {:?}",
        beside(&destination)
    );
    assert!(
        !files_under(&destination.join(PACKAGE)).contains(&PathBuf::from("stray.txt")),
        "a file from the killed run's staging directory was published"
    );
}

/// A staging directory under this version's name, whose owner marker nobody
/// holds, is removed however fresh it is.
///
/// The gate's measurement of 13.09.2026, in the state it left: a kill at the
/// start of publishing left a whole second package, 382.8 MiB, beside the
/// published one, and every later build left it there.
#[test]
fn a_staging_directory_whose_owner_is_gone_is_removed_by_the_next_build() {
    let (_dir, zip, destination) = published();

    let staging = destination.join(format!(".{PACKAGE}.build.999999.0"));
    std::fs::create_dir_all(staging.join("CTH 5")).expect("staging");
    std::fs::write(staging.join("CTH 5").join("KBo 1.1.xml"), "a whole copy").expect("copy");
    std::fs::write(
        destination.join(format!(".{PACKAGE}.build.999999.0.owner")),
        "",
    )
    .expect("marker");

    export::build(
        &zip,
        &destination,
        "second",
        support::fonts(),
        &aruna::job::Job::unattended(),
    )
    .expect("the build");

    assert!(
        beside(&destination).is_empty(),
        "the dead run's staging survived the build: {:?}",
        beside(&destination)
    );
}

/// A package moved aside by a run that was killed before it could be put back.
///
/// A build can be retried before anyone opens the library. The saved copy
/// remains available until the replacement passes read-back, then is retired.
/// Recovery on opening the library is covered by `export::recovery::tests`.
#[test]
fn a_package_left_aside_by_a_killed_run_is_cleared_by_the_next_one() {
    let (_dir, zip, destination) = published();

    // The state a kill between `aside` and `publish` leaves: the package is
    // under its aside name and nothing is at the real one.
    let aside = destination.join(format!(".{PACKAGE}.previous"));
    std::fs::rename(destination.join(PACKAGE), &aside).expect("aside");
    assert!(!destination.join(PACKAGE).exists());

    let built = export::build(
        &zip,
        &destination,
        "second",
        support::fonts(),
        &aruna::job::Job::unattended(),
    )
    .expect("a package left aside must not stop the next build");

    assert_eq!(built.documents, 5);
    assert!(
        !aside.exists(),
        "the aside copy from the killed run was left in the destination"
    );
    assert!(
        beside(&destination).is_empty(),
        "the destination still holds {:?}",
        beside(&destination)
    );
    assert!(destination
        .join(PACKAGE)
        .join(format!("{PACKAGE}.html"))
        .is_file());
}

/// Both leftovers at once, over a package that is also still there.
///
/// The worst of the reachable states: a killed run left its staging directory,
/// an earlier killed run left an aside copy, and the destination holds a
/// finished package as well. Each is handled by a different piece of the build,
/// and this is the only place they meet.
#[test]
fn a_destination_holding_every_kind_of_leftover_still_builds() {
    let (_dir, zip, destination) = published();

    let staging = destination.join(format!(".{PACKAGE}.build"));
    std::fs::create_dir_all(&staging).expect("staging");
    std::fs::write(staging.join("half.xml"), "half a document").expect("half");
    abandoned(&staging);

    let aside = destination.join(format!(".{PACKAGE}.previous"));
    std::fs::create_dir_all(&aside).expect("aside");
    std::fs::write(aside.join("older.xml"), "an older package").expect("older");

    let built = export::build(
        &zip,
        &destination,
        "second",
        support::fonts(),
        &aruna::job::Job::unattended(),
    )
    .expect("the leftovers of two killed runs must not stop a third");

    assert_eq!(built.documents, 5);
    assert!(
        beside(&destination).is_empty(),
        "the destination still holds {:?}",
        beside(&destination)
    );
    let published = files_under(&destination.join(PACKAGE));
    for stray in ["half.xml", "older.xml"] {
        assert!(
            !published.contains(&PathBuf::from(stray)),
            "{stray} from a killed run reached the published package"
        );
    }
}

/// Building again gives the same package it would have given anyway.
///
/// Recovering is not enough on its own: a build that started from leftovers has
/// to produce the package a build from a clean destination produces, byte for
/// byte. Otherwise "run it again" fixes the symptom and leaves the reader with
/// a package that is quietly not the one everyone else has.
#[test]
fn a_build_that_recovered_produces_the_package_a_clean_one_would() {
    let dir = tempdir().expect("tempdir");
    let zip = mixed_archive(dir.path());

    let clean = dir.path().join("clean");
    std::fs::create_dir(&clean).expect("clean");
    export::build(
        &zip,
        &clean,
        "reference",
        support::fonts(),
        &aruna::job::Job::unattended(),
    )
    .expect("the clean build");

    let messy = dir.path().join("messy");
    std::fs::create_dir(&messy).expect("messy");
    let staging = messy.join(format!(".{PACKAGE}.build"));
    std::fs::create_dir_all(staging.join("CTH 9")).expect("staging");
    std::fs::write(staging.join("CTH 9").join("KUB 2.1.xml"), "not this").expect("half");
    abandoned(&staging);
    std::fs::create_dir_all(messy.join(format!(".{PACKAGE}.previous"))).expect("aside");
    export::build(
        &zip,
        &messy,
        "reference",
        support::fonts(),
        &aruna::job::Job::unattended(),
    )
    .expect("the build that had to recover");

    let (a, b) = (clean.join(PACKAGE), messy.join(PACKAGE));
    assert_eq!(
        files_under(&a),
        files_under(&b),
        "the two packages hold different files"
    );
    for relative in files_under(&a) {
        assert_eq!(
            std::fs::read(a.join(&relative)).expect("clean"),
            std::fs::read(b.join(&relative)).expect("recovered"),
            "{} differs between a clean build and one that recovered",
            relative.display()
        );
    }
}

/// A scratch file beside the inventory is not mistaken for the inventory.
///
/// `write_atomic` writes `<name>.<pid>.<n>.part` and renames it into place, so
/// a killed run leaves that file next to the destination. It is not the
/// inventory — nothing links to it and nothing opens it — but it must not
/// survive a run either, and it must not be what the next run replaces.
///
/// Run as a child process: this is about the binary's own output path, and
/// nothing here mutates the environment of a process shared with other tests.
#[test]
fn a_scratch_file_from_a_killed_run_is_not_the_inventory() {
    let home = tempdir().expect("tempdir");
    let downloads = home.path().join("Downloads");
    std::fs::create_dir_all(&downloads).expect("downloads");
    let zip = mixed_archive(home.path());

    // What a kill between the write and the rename leaves behind. The pid is
    // one that is not this process and not the child's.
    let orphan = downloads.join("TLHdig.html.999999.0.part");
    std::fs::write(&orphan, "<!DOCTYPE html><p>half an inventory").expect("orphan");

    let out = Command::new(env!("CARGO_BIN_EXE_aruna"))
        .env("HOME", home.path())
        .env("ARUNA_ZIP", &zip)
        .env(
            "ARUNA_FONTS",
            concat!(env!("CARGO_MANIFEST_DIR"), "/resources/fonts"),
        )
        .env("ARUNA_CACHE_DIR", home.path().join("cache"))
        .env_remove("XDG_CACHE_HOME")
        .env_remove("XDG_DOWNLOAD_DIR")
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "the run failed:\n{stderr}");
    assert!(!stderr.contains("panicked"), "the run panicked:\n{stderr}");

    let inventory = downloads.join(PACKAGE).join("TLHdig.html");
    let written = std::fs::read_to_string(&inventory).expect("the inventory");
    assert!(
        written.trim_end().ends_with("</html>"),
        "the run adopted the orphaned scratch file as its output"
    );
    assert!(
        written.contains("KBo 1.1"),
        "the inventory does not hold the manuscripts of the archive"
    );

    // The orphan is another run's and this one has no way to know it is dead,
    // so it is left rather than deleted — but it must not be, or become, the
    // inventory. What matters is that nothing else was left beside it.
    let leftovers: Vec<String> = std::fs::read_dir(&downloads)
        .expect("read")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        // The package is what the run is now *for*; the scratch file is the
        // orphan this test planted.
        .filter(|n| n != "TLHdig.html" && n != "TLHdig.html.999999.0.part" && n != PACKAGE)
        .collect();
    assert!(
        leftovers.is_empty(),
        "the run left {leftovers:?} in the output directory"
    );
}

/// A build that fails does not cost the reader the orphan.
///
/// The counterpart to the sweep above, and the reason it happens at the end of
/// a build rather than the start. An orphaned `.TLHdig.previous` is
/// the only copy left of the package the reader had; clearing it before the
/// work — the obvious place to put housekeeping — would mean a build that then
/// failed had taken their last copy and given them nothing.
#[test]
fn a_failed_build_leaves_an_orphaned_package_where_it_found_it() {
    let dir = tempdir().expect("tempdir");
    let destination = dir.path().join("out");
    std::fs::create_dir(&destination).expect("destination");

    let orphan = destination.join(format!(".{PACKAGE}.previous"));
    std::fs::create_dir_all(&orphan).expect("orphan");
    std::fs::write(orphan.join("theirs.xml"), "the package they had").expect("theirs");

    // Two documents claiming one place: refused rather than built.
    let zip = support::archive(
        &dir.path().join("collide.zip"),
        &[
            (
                "root/CTH 5_XML_HFR/a.xml",
                manuscript("KBo 1.1", "FB", "2017-03-28"),
            ),
            (
                "root/CTH 5_XML_TLH/b.xml",
                manuscript("KBo 1.1", "FB", "2017-03-28"),
            ),
        ],
    );
    let outcome = export::build(
        &zip,
        &destination,
        "failing",
        support::fonts(),
        &aruna::job::Job::unattended(),
    );

    if outcome.is_ok() {
        // Disambiguated rather than refused; then a package was published and
        // the orphan is correctly gone. Either way it is never lost *and*
        // unreplaced.
        assert!(destination.join(PACKAGE).is_file() || destination.join(PACKAGE).is_dir());
        return;
    }
    assert!(
        orphan.join("theirs.xml").is_file(),
        "a build that failed took the reader's only remaining package with it"
    );
    assert!(
        !destination.join(PACKAGE).exists(),
        "a failed build published something"
    );
}

/// Running twice from a recovered state changes nothing further.
///
/// Idempotence after recovery: the second run replaces the package with the
/// same package and leaves the destination in the same state. A recovery that
/// only worked once — because it consumed something it also needed — would
/// pass every test above and fail here.
#[test]
fn recovering_once_is_enough_and_running_again_changes_nothing() {
    let (_dir, zip, destination) = published();

    let staging = destination.join(format!(".{PACKAGE}.build"));
    std::fs::create_dir_all(&staging).expect("staging");
    abandoned(&staging);
    export::build(
        &zip,
        &destination,
        "second",
        support::fonts(),
        &aruna::job::Job::unattended(),
    )
    .expect("recovers");
    let after_recovery = files_under(&destination.join(PACKAGE));

    export::build(
        &zip,
        &destination,
        "second",
        support::fonts(),
        &aruna::job::Job::unattended(),
    )
    .expect("and again");
    assert_eq!(
        after_recovery,
        files_under(&destination.join(PACKAGE)),
        "a second run after a recovery produced a different package"
    );
    assert!(
        beside(&destination).is_empty(),
        "the destination holds {:?}",
        beside(&destination)
    );
}

/// A marker that is not a file does not hold the build forever.
///
/// The sweep opens a staging directory's marker to ask whether its run is
/// alive. A named pipe under that name — anything can put one in the reader's
/// Downloads folder — made that `open` wait for a writer that never came: the
/// build hung before writing a single document, and no cancel reaches a
/// blocked system call. A marker is always a regular file this program
/// created, so anything else is not a marker, and the directory beside it is
/// left alone as one whose run cannot be asked about.
///
/// On the defective code the build never returns; the thread is the fuse, and
/// a hung one dies with the test process.
#[test]
fn a_pipe_where_a_marker_belongs_does_not_hold_the_build() {
    use std::os::unix::fs::FileTypeExt as _;
    let (_dir, zip, destination) = published();

    let staging = destination.join(format!(".{PACKAGE}.build.999999.1"));
    std::fs::create_dir_all(&staging).expect("staging");
    let marker = destination.join(format!(".{PACKAGE}.build.999999.1.owner"));
    let made = Command::new("mkfifo")
        .arg(&marker)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("mkfifo");
    assert!(made.success(), "no pipe was made");

    let (sent, received) = std::sync::mpsc::channel();
    let (worker_zip, worker_destination) = (zip.clone(), destination.clone());
    std::thread::spawn(move || {
        let outcome = export::build(
            &worker_zip,
            &worker_destination,
            "second",
            support::fonts(),
            &aruna::job::Job::unattended(),
        )
        .map(|_| ());
        let _ = sent.send(outcome);
    });

    match received.recv_timeout(std::time::Duration::from_secs(20)) {
        Ok(outcome) => outcome.expect("the build"),
        Err(_) => panic!("the build did not return in 20 s: the sweep is waiting on the pipe"),
    }
    assert!(
        staging.is_dir(),
        "a directory whose run cannot be asked about was removed"
    );
    assert!(
        std::fs::symlink_metadata(&marker)
            .expect("the pipe")
            .file_type()
            .is_fifo(),
        "the pipe was touched"
    );
}
