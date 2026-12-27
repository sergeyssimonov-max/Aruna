use super::*;
use crate::job::Job;
use serde_json::json;

mod standalone;

fn future(bytes: &[u8]) -> Edition {
    let mut v: Value = serde_json::from_str(BETA04).unwrap();
    // The order is the publisher's version index, not the record id or a Beta suffix.
    v["id"] = json!(19000000);
    v["doi"] = json!("10.5281/zenodo.19000000");
    v["metadata"]["relations"]["version"][0]["index"] = json!(3);
    v["metadata"]["title"] = json!("TLHdig, revised edition");
    v["metadata"]["publication_date"] = json!("2027-01-15");
    v["metadata"]["creators"] = json!([{"name":"Example <Editor>"}]);
    v["files"] = json!([{"key":"notes.txt"}, {"key":"edition.zip", "size":bytes.len(), "checksum":format!("md5:{}", crate::md5::md5_hex(bytes))}]);
    Edition::parse(&v.to_string()).unwrap()
}

#[test]
fn edition_scan_reuses_storage_but_never_the_previous_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(crate::export::MANIFEST);
    let mut buffer = Vec::new();
    let mut scan = || installed_in(dir.path(), crate::export::LEGACY_PACKAGE, &mut buffer);
    assert_eq!(scan().unwrap(), None);
    let edition = reference().unwrap();
    fs::write(
        &path,
        json!({"source": {"archive_md5": edition.md5, "zenodo": &edition}, "padding": "x".repeat(4096)}).to_string(),
    )
    .unwrap();
    assert_eq!(scan().unwrap(), Some(edition));
    fs::write(&path, "{}").unwrap();
    assert_eq!(scan().unwrap(), None);
    fs::write(&path, "{} garbage").unwrap();
    assert!(scan().is_err());
    fs::File::create(&path)
        .unwrap()
        .set_len(crate::export::validate::MAX_MANIFEST + 1)
        .unwrap();
    assert!(scan().is_err());
}

#[test]
fn the_two_deposits_are_editions_of_the_same_collection_and_their_references_are_distinct() {
    let old = Edition::parse(BETA03).unwrap();
    let new = reference().unwrap();
    assert_eq!((old.record, old.index, old.bytes), (20328284, 1, 74449198));
    assert_eq!((new.record, new.index, new.bytes), (24373727, 2, 78999594));
    assert_eq!(new.md5, "a31a1ac9808ac77432466a910ed85969");
    assert_eq!(new.caption(), "Издание корпуса – Beta 0.4 (2026-11-19).");
    assert!(new.citation().contains("10.5281/zenodo.24373727"));
    assert_eq!(old.package_name(), "TLHdig_Beta_0.3");
    assert_eq!(new.package_name(), "TLHdig_Beta_0.4");
    assert!(new.follows(&old).is_ok());
    assert!(matches!(
        old.follows(&new),
        Err(ArunaError::Edition(EditionIssue::Older))
    ));
}

#[test]
fn only_a_record_marked_current_by_zenodo_can_start_an_update() {
    let mut record: Value = serde_json::from_str(BETA04).unwrap();
    assert_eq!(
        current_record(&record.to_string()).unwrap().record,
        24373727
    );
    for marker in [json!(false), Value::Null] {
        record["metadata"]["relations"]["version"][0]["is_last"] = marker;
        assert!(matches!(
            current_record(&record.to_string()),
            Err(ArunaError::Edition(EditionIssue::Record))
        ));
        // It still identifies its own edition for offline use and citation.
        assert!(Edition::parse(&record.to_string()).is_some());
    }
}

#[test]
fn a_future_archive_name_is_encoded_as_one_url_segment_and_fits_the_cache() {
    let mut record: Value = serde_json::from_str(BETA04).unwrap();
    record["files"][0]["key"] = json!("Édition TLHdig #1%.zip");
    let edition = Edition::parse(&record.to_string()).unwrap();
    assert!(edition
        .url()
        .ends_with("/%C3%89dition%20TLHdig%20%231%25.zip?download=1"));
    record["files"][0]["key"] = json!(format!("{}.zip", "𒀀".repeat(60)));
    let edition = Edition::parse(&record.to_string()).unwrap();
    assert!(crate::cache::archive_name(&edition.url(), &edition.md5).len() <= 255);
}

#[test]
fn an_unrelated_restricted_ambiguous_or_incomplete_publication_is_refused() {
    for (pointer, value) in [
        ("/conceptrecid", json!("999")),
        ("/doi", json!("10.5281/zenodo.1")),
        ("/status", json!("draft")),
        ("/metadata/access_right", json!("restricted")),
        ("/metadata/license/id", json!("other")),
        (
            "/metadata/relations/version/0/parent/pid_value",
            json!("999"),
        ),
        ("/metadata/publication_date", json!("2026-02-30")),
        ("/metadata/creators", json!([])),
        ("/files/0/key", json!("../foreign.zip")),
        ("/files/0/key", json!("archive.txt")),
        ("/files/0/size", json!(crate::download::MAX_DOWNLOAD + 1)),
        ("/files/0/checksum", json!("md5:12")),
        ("/files", json!([{"key":"one.zip"},{"key":"two.zip"}])),
    ] {
        let mut v: Value = serde_json::from_str(BETA04).unwrap();
        *v.pointer_mut(pointer).unwrap() = value;
        assert!(Edition::parse(&v.to_string()).is_none(), "{pointer}");
    }
}

fn unavailable() -> Result<Edition> {
    Err(ArunaError::Network {
        url: LATEST.into(),
        source: std::io::Error::other("offline").into(),
    })
}

#[test]
fn an_old_cache_hit_cannot_hide_a_new_edition_and_offline_uses_only_verified_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = b"archive of a later edition";
    let old = reference().unwrap();
    let later = future(bytes);
    let archive = dir
        .path()
        .join(crate::cache::archive_name(&later.url(), &later.md5));
    let (got, chosen) = select(
        Some(&old),
        &Job::unattended(),
        || Ok(later.clone()),
        Some(dir.path()),
        |e, _| {
            assert_eq!(e, &later);
            fs::write(&archive, bytes).unwrap();
            Ok(crate::cache::Archive::Cached(archive.clone()))
        },
    )
    .unwrap();
    assert_eq!(got.path(), archive);
    remember(dir.path(), &chosen).unwrap();
    for installed in [Some(&chosen), None] {
        let (got, e) = select(
            installed,
            &Job::unattended(),
            unavailable,
            Some(dir.path()),
            |_, _| panic!("offline made a request"),
        )
        .unwrap();
        assert_eq!(e, later);
        assert_eq!(fs::read(got.path()).unwrap(), bytes);
    }
    fs::write(archive, b"damaged copy").unwrap();
    assert!(matches!(
        select(
            Some(&chosen),
            &Job::unattended(),
            unavailable,
            Some(dir.path()),
            |_, _| panic!()
        ),
        Err(ArunaError::Edition(EditionIssue::Offline))
    ));
}

#[test]
fn bad_metadata_and_conflicting_or_older_records_never_start_the_download() {
    let old = future(b"old");
    let mut changed = old.clone();
    changed.md5 = "0".repeat(32);
    for response in [
        Err(EditionIssue::Record.into()),
        Ok(changed),
        Ok(reference().unwrap()),
    ] {
        assert!(matches!(
            select(
                Some(&old),
                &Job::unattended(),
                || response,
                None,
                |_, _| panic!("invalid edition fetched")
            ),
            Err(ArunaError::Edition(_))
        ));
    }
}

#[test]
fn after_an_update_the_manifest_inventory_and_pdf_agree_and_failed_updates_leave_every_byte_in_place(
) {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("fixture.zip");
    let write_archive = |entries: &[(&str, &str)]| {
        let mut writer = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
        for &(name, xml) in entries {
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(xml.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    };
    let first_path = "test/CTH 1_XML_HFR/KBo 1.1.xml";
    let second_path = "test/CTH 2_XML_HFR/KBo 2.1.xml";
    let original = include_str!("../../fixtures/xml/valid/sections.xml");
    write_archive(&[(first_path, original)]);
    let bytes = fs::read(&zip).unwrap();
    let e = future(&bytes);
    let fonts =
        crate::pdf::Fonts::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/fonts"))
            .unwrap();
    let build = |e: &Edition| {
        crate::export::build_within(
            &zip,
            dir.path(),
            crate::export::Origin::Zenodo(e),
            &fonts,
            &Job::unattended(),
            crate::export::MAX_PACKAGE,
        )
    };
    let (report, published) = build(&e).unwrap();
    assert_eq!(
        published,
        dir.path().join("TLHdig_Edition_3_Zenodo_19000000")
    );
    assert_eq!((report.documents, report.pdfs.built), (1, 1));
    let (root, inventory) = library_paths(dir.path()).unwrap();
    assert_eq!(root, published);
    assert_eq!(installed(&root).unwrap(), Some(e.clone()));
    let html = fs::read_to_string(&inventory).unwrap();
    assert!(
        !html.contains("DOI 10.5281/zenodo.19000000")
            && !html.contains("CC BY 4.0")
            && html.contains("2027-01-15")
            && html.contains("Example &lt;Editor&gt;")
            && !html.contains("Beta 0.3")
    );
    fn snapshot(
        root: &Path,
        path: &Path,
        files: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>,
    ) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                snapshot(root, &path, files)
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut before = std::collections::BTreeMap::new();
    snapshot(&root, &root, &mut before);
    // Keep one manuscript's name but correct its text, and add another.
    let revised = original.replace("first section", "corrected reading");
    let added = include_str!("../../fixtures/xml/valid/minimal.xml").replace("KBo 1.1", "KBo 2.1");
    let unreadable = added.replace("</text>", "<x:y/></text>");
    write_archive(&[(first_path, &revised), (second_path, &unreadable)]);
    let mut next = future(&fs::read(&zip).unwrap());
    next.record += 2;
    next.index += 1;
    next.title = "Release 12.1-rc2".into();
    let (updated, next_root) = build(&next).unwrap();
    assert_eq!(
        (updated.documents, updated.pdfs.built, updated.pdfs.refused),
        (2, 1, 1)
    );
    assert_eq!(
        next_root,
        dir.path()
            .join("TLHdig_Label_Release_12.1-rc2_Zenodo_19000002")
    );
    let old_pdf = before
        .keys()
        .find(|p| p.extension().is_some_and(|s| s == "pdf"))
        .unwrap();
    assert_ne!(fs::read(next_root.join(old_pdf)).unwrap(), before[old_pdf]);
    assert_eq!(
        fs::read(next_root.join(old_pdf.with_extension("xml"))).unwrap(),
        crate::export::normalize_document(revised.as_bytes())
    );
    assert_eq!(library_paths(dir.path()).unwrap().0, next_root);
    let manifest: Value =
        serde_json::from_slice(&fs::read(next_root.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["package"], next.package_name());
    assert_eq!(manifest["inventory"], edition_inventory(Some(&next)));
    assert!(next_root.join(edition_inventory(Some(&next))).is_file());
    let inv = fs::read_to_string(next_root.join(edition_inventory(Some(&next)))).unwrap();
    let refused = crate::export::hrefs(&inv)
        .into_iter()
        .find(|s| s.ends_with(".xml"))
        .unwrap();
    // A hidden current edition must be found even while a different, older
    // working edition is still visible in the same destination.
    let backup = dir
        .path()
        .join(format!(".{}.previous", next.package_name()));
    fs::rename(&next_root, &backup).unwrap();
    let (restored, inventory) = crate::export::reader_paths(dir.path()).unwrap();
    assert_eq!(restored, next_root);
    assert_eq!(fs::read_to_string(inventory).unwrap(), inv);
    // The publisher reuses the label, withdraws the first document and repairs the second.
    write_archive(&[(second_path, &added)]);
    let mut final_edition = future(&fs::read(&zip).unwrap());
    final_edition.title.clone_from(&next.title);
    final_edition.record = next.record + 1;
    final_edition.index = next.index + 1;
    let (corrected, corrected_root) = build(&final_edition).unwrap();
    assert_ne!(corrected_root, next_root);
    assert_eq!(library_paths(dir.path()).unwrap().0, corrected_root);
    assert_eq!(
        (
            corrected.documents,
            corrected.pdfs.built,
            corrected.pdfs.refused
        ),
        (1, 1, 0)
    );
    assert!(!corrected_root.join(old_pdf).exists());
    let corrected_inventory =
        fs::read_to_string(corrected_root.join(edition_inventory(Some(&final_edition)))).unwrap();
    assert!(crate::export::hrefs(&corrected_inventory)
        .contains(&refused.replace(".xml", ".pdf").as_str()));
    fs::write(&zip, &bytes).unwrap();
    let mut stale = e.clone();
    stale.index -= 1;
    stale.record += 1;
    assert!(matches!(
        build(&stale),
        Err(ArunaError::Edition(EditionIssue::Older))
    ));
    let mut altered = e.clone();
    altered.md5 = "a".repeat(32);
    assert!(matches!(
        build(&altered),
        Err(ArunaError::ChecksumMismatch { .. })
    ));
    let mut changed = zip::ZipWriter::new_append(
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&zip)
            .unwrap(),
    )
    .unwrap();
    changed
        .start_file(
            "test/CTH 2_XML_TLH/a.xml",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
    changed.write_all(b"<unknown-transcription/>").unwrap();
    changed.finish().unwrap();
    let changed_edition = future(&fs::read(&zip).unwrap());
    assert!(matches!(
        build(&changed_edition),
        Err(ArunaError::Edition(EditionIssue::Markup))
    ));
    fs::write(&zip, b"not a ZIP").unwrap();
    assert!(build(&e).is_err());
    let mut after = std::collections::BTreeMap::new();
    snapshot(&root, &root, &mut after);
    assert_eq!(before, after);
}

#[test]
fn only_recognized_versions_can_be_used_as_path_components() {
    let mut e = future(b"test");
    for (title, name) in [
        ("Beta Version 0.12", "TLHdig_Beta_0.12_Zenodo_19000000"),
        (
            "Release 12.1-rc2",
            "TLHdig_Label_Release_12.1-rc2_Zenodo_19000000",
        ),
        ("Version 1.0", "TLHdig_Version_1.0_Zenodo_19000000"),
        ("Beta Version ../bad", "TLHdig_Edition_3_Zenodo_19000000"),
    ] {
        e.title = title.into();
        assert_eq!(e.package_name(), name);
        assert!(is_package_name(name));
    }
    let mut record: Value = serde_json::from_str(BETA04).unwrap();
    record["metadata"]["version"] = json!("Весеннее издание");
    let mut explicit = Edition::from_record(&record).unwrap();
    explicit.record = 77;
    assert_eq!(
        explicit.package_name(),
        "TLHdig_Label_Весеннее_издание_Zenodo_77"
    );
    assert!(is_package_name(&explicit.package_name()));
    for name in [
        "TLHdig_Label_a/b_Zenodo_7",
        "TLHdig_Beta_../bad_Zenodo_7",
        "TLHdig_Beta_0..5_Zenodo_7",
        "TLHdig_Edition_0_Zenodo_7",
        "TLHdig_Version_1_Zenodo_0",
    ] {
        assert!(!is_package_name(name));
    }
}

#[test]
fn a_versioned_copy_takes_precedence_over_the_same_edition_in_the_neutral_folder() {
    let dir = tempfile::tempdir().unwrap();
    let edition = reference().unwrap();
    for name in [crate::export::PACKAGE.to_owned(), edition.package_name()] {
        let root = dir.path().join(&name);
        fs::create_dir(&root).unwrap();
        fs::write(root.join(inventory_name(&root)), b"inventory").unwrap();
        fs::write(
            root.join(crate::export::MANIFEST),
            json!({"source":{"archive_md5": edition.md5, "zenodo":edition}}).to_string(),
        )
        .unwrap();
        assert_eq!(library_paths(dir.path()).unwrap().0, root);
    }
    assert!(dir.path().join("TLHdig/TLHdig.html").is_file());
}

#[test]
fn historical_paths_are_readable_and_a_working_current_inventory_takes_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join(crate::export::LEGACY_PACKAGE);
    fs::create_dir(&old).unwrap();
    fs::write(old.join(crate::export::MANIFEST), b"{\"counts\":{}}").unwrap();
    assert_eq!(installed(&old).unwrap(), None);
    let inv = old.join(crate::paths::LEGACY_INVENTORY);
    fs::write(&inv, b"original").unwrap();
    fs::write(
        old.join(crate::export::MANIFEST),
        json!({"source":{"archive_md5":crate::download::ZENODO_ZIP_MD5}}).to_string(),
    )
    .unwrap();
    assert_eq!(
        library_paths(dir.path()).unwrap(),
        (old.clone(), inv.clone())
    );
    assert_eq!(installed(&old).unwrap().unwrap().record, 20328284);
    assert_eq!(
        select_library(dir.path()).unwrap(),
        (old.clone(), installed(&old).unwrap())
    );
    let current = dir.path().join(crate::export::PACKAGE);
    fs::create_dir(&current).unwrap();
    assert_eq!(library_paths(dir.path()).unwrap().0, old);
    fs::write(current.join(crate::paths::OUTPUT_FILE_NAME), b"new").unwrap();
    assert_eq!(library_paths(dir.path()).unwrap().0, current);
    assert_eq!(select_library(dir.path()).unwrap(), (current, None));
    assert_eq!(fs::read(inv).unwrap(), b"original");
}

#[test]
fn a_blocked_receipt_directory_reports_the_write_failure() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join(RECEIPTS);
    fs::write(&blocked, b"keep").unwrap();
    assert!(remember(dir.path(), &future(b"archive")).is_err());
    assert_eq!(fs::read(blocked).unwrap(), b"keep");
}

#[test]
fn an_update_offer_expires_when_the_source_changes_at_the_same_path() {
    let dir = tempfile::tempdir().unwrap();
    let previous = reference().unwrap();
    let root = dir.path().join(previous.package_name());
    fs::create_dir(&root).unwrap();
    let inventory = root.join(inventory_name(&root));
    fs::write(&inventory, b"saved inventory").unwrap();
    let manifest = root.join(crate::export::MANIFEST);
    let source = |e: &Edition| json!({"archive_md5": e.md5, "zenodo": e});
    fs::write(&manifest, json!({"source": source(&previous)}).to_string()).unwrap();
    assert_eq!(library_paths(dir.path()).unwrap().0, root);
    let offer = Update {
        root: root.clone(),
        previous: previous.clone(),
        edition: future(b"next archive"),
    };

    let mut replaced = previous;
    replaced.date = "2026-11-20".into();
    let bytes = json!({"source": source(&replaced)}).to_string();
    fs::write(&manifest, &bytes).unwrap();
    assert_eq!(library_paths(dir.path()).unwrap().0, root);
    assert!(matches!(
        offer.build(&crate::app::CorpusRequest::default(), &Job::unattended()),
        Err(ArunaError::Edition(EditionIssue::Conflict))
    ));
    assert_eq!(fs::read_to_string(manifest).unwrap(), bytes);
    assert_eq!(fs::read(inventory).unwrap(), b"saved inventory");
}

#[test]
fn a_reader_caption_from_the_source_matches_the_installed_edition() {
    let dir = tempfile::tempdir().unwrap();
    for edition in [Edition::parse(BETA03).unwrap(), reference().unwrap()] {
        let name = edition.package_name();
        let root = dir.path().join(&name);
        fs::create_dir(&root).unwrap();
        let source = json!({"archive_md5": edition.md5, "zenodo": edition});
        fs::write(
            root.join(crate::export::MANIFEST),
            json!({"source": source}).to_string(),
        )
        .unwrap();
        let caption = caption_from_manifest_source(Some(&source.to_string()), &name).unwrap();
        assert_eq!(caption.as_deref(), Some(edition.caption().as_str()));
        assert_eq!(installed_caption(&root).unwrap(), caption);
    }
    assert_eq!(
        caption_from_manifest_source(None, crate::export::LEGACY_PACKAGE).unwrap(),
        None
    );
    assert!(matches!(
        caption_from_manifest_source(Some("{"), BETA04_PACKAGE),
        Err(ArunaError::Edition(EditionIssue::Installed))
    ));
}

#[test]
fn unusable_latest_metadata_uses_only_a_verified_cached_edition() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = b"verified archive";
    let edition = future(bytes);
    let archive = dir
        .path()
        .join(crate::cache::archive_name(&edition.url(), &edition.md5));
    remember(dir.path(), &edition).unwrap();
    let mut not_latest: Value = serde_json::from_str(BETA04).unwrap();
    not_latest["metadata"]["relations"]["version"][0]["is_last"] = json!(false);
    for body in [
        "<html>portal</html>".to_string(),
        "{\"id\":".into(),
        not_latest.to_string(),
    ] {
        for old in [Some(&edition), None] {
            fs::write(&archive, bytes).unwrap();
            let (got, chosen) = select(
                old,
                &Job::unattended(),
                || current_record(&body),
                Some(dir.path()),
                |_, _| panic!("must not download unverified metadata"),
            )
            .unwrap();
            assert_eq!(chosen, edition);
            assert_eq!(fs::read(got.path()).unwrap(), bytes);
            fs::write(&archive, b"damaged").unwrap();
            assert!(matches!(
                select(
                    old,
                    &Job::unattended(),
                    || current_record(&body),
                    Some(dir.path()),
                    |_, _| panic!()
                ),
                Err(ArunaError::Edition(EditionIssue::Offline))
            ));
        }
    }
    fs::write(&archive, bytes).unwrap();
    let (got, chosen) = select(
        Some(&edition),
        &Job::unattended(),
        || {
            Err(ArunaError::Oversized {
                url: LATEST.into(),
                limit: 4,
                got: 5,
            })
        },
        Some(dir.path()),
        |_, _| panic!(),
    )
    .unwrap();
    assert_eq!(chosen, edition);
    assert_eq!(fs::read(got.path()).unwrap(), bytes);
}

#[test]
fn verified_cache_does_not_hide_conflicting_or_older_editions() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = b"verified archive";
    let old = future(bytes);
    fs::write(
        dir.path()
            .join(crate::cache::archive_name(&old.url(), &old.md5)),
        bytes,
    )
    .unwrap();
    for issue in [EditionIssue::Conflict, EditionIssue::Older] {
        let result = select(
            Some(&old),
            &Job::unattended(),
            || Err(issue.into()),
            Some(dir.path()),
            |_, _| panic!(),
        );
        assert!(matches!(result, Err(ArunaError::Edition(got)) if got == issue));
    }
}

#[test]
fn reader_reports_a_damaged_newer_manifest_instead_of_opening_an_older_edition() {
    let dir = tempfile::tempdir().unwrap();
    let old = reference().unwrap();
    let new = future(b"new");
    for e in [&old, &new] {
        let root = dir.path().join(e.package_name());
        fs::create_dir(&root).unwrap();
        fs::write(root.join(inventory_name(&root)), b"inventory").unwrap();
        fs::write(
            root.join(crate::export::MANIFEST),
            json!({"source":{"archive_md5":e.md5,"zenodo":e}}).to_string(),
        )
        .unwrap();
    }
    assert_eq!(
        crate::export::reader_paths(dir.path()).unwrap().0,
        dir.path().join(new.package_name())
    );
    assert_eq!(
        select_library(dir.path()).unwrap(),
        (dir.path().join(new.package_name()), Some(new.clone()))
    );
    let bad = dir
        .path()
        .join(new.package_name())
        .join(crate::export::MANIFEST);
    fs::write(&bad, b"{broken").unwrap();
    assert!(matches!(
        crate::export::reader_paths(dir.path()),
        Err(ArunaError::Edition(EditionIssue::Installed))
    ));
    assert_eq!(fs::read(bad).unwrap(), b"{broken");
    assert_eq!(
        fs::read(
            dir.path()
                .join(old.package_name())
                .join(inventory_name(&dir.path().join(old.package_name())))
        )
        .unwrap(),
        b"inventory"
    );
}

#[test]
fn latest_retries_metadata_failures_once_and_accepts_a_valid_second_answer() {
    for first in [
        Ok("<html>portal</html>".to_string()),
        Ok("{\"id\":".into()),
        Err(ArunaError::Network {
            url: LATEST.into(),
            source: std::io::Error::other("offline").into(),
        }),
        Err(ArunaError::Http {
            url: LATEST.into(),
            status: 503,
            retry_after: None,
        }),
        Err(ArunaError::Oversized {
            url: LATEST.into(),
            limit: 4,
            got: 5,
        }),
    ] {
        let mut answers = [first, Ok(BETA04.to_string())].into_iter();
        let mut routes = Vec::new();
        let chosen = latest_with(&Job::unattended(), |url, timeout| {
            assert_eq!(timeout, Duration::from_secs(60));
            routes.push(url.to_owned());
            answers.next().expect("at most one retry")
        })
        .unwrap();
        assert_eq!(routes, [COLLECTION_URL, LATEST]);
        assert_ne!(COLLECTION_URL, LATEST);
        assert_eq!(chosen, reference().unwrap());
    }
    let mut calls = 0;
    let err = latest_with(&Job::unattended(), |_, _| {
        calls += 1;
        Ok("<html>still unavailable</html>".into())
    });
    assert_eq!(calls, 2);
    assert!(matches!(
        err,
        Err(ArunaError::Edition(EditionIssue::Record))
    ));
}

#[test]
fn latest_does_not_retry_valid_conflicts_or_a_cancelled_request() {
    let mut conflict: Value = serde_json::from_str(BETA04).unwrap();
    conflict["files"][0]["checksum"] = json!(format!("md5:{}", "0".repeat(32)));
    let mut older: Value = serde_json::from_str(BETA03).unwrap();
    older["metadata"]["relations"]["version"][0]["is_last"] = json!(true);
    for (body, expected) in [
        (conflict.to_string(), EditionIssue::Conflict),
        (older.to_string(), EditionIssue::Older),
    ] {
        let mut calls = 0;
        let err = latest_with(&Job::unattended(), |_, _| {
            calls += 1;
            Ok(body.clone())
        });
        assert_eq!(calls, 1);
        assert!(matches!(err, Err(ArunaError::Edition(issue)) if issue == expected));
    }
    let cancel = crate::job::Cancel::new();
    let job = Job::new(&crate::progress::Silent, &cancel);
    let mut calls = 0;
    let err = latest_with(&job, |_, _| {
        calls += 1;
        cancel.cancel();
        Ok("<html>portal</html>".into())
    });
    assert_eq!(calls, 1);
    assert!(matches!(
        err,
        Err(ArunaError::Cancelled {
            phase: Phase::Obtaining
        })
    ));
}

#[test]
fn archive_download_failures_do_not_fall_back_to_an_older_cache() {
    let dir = tempfile::tempdir().unwrap();
    let old = reference().unwrap();
    let next = future(b"new archive");
    let result = select(
        Some(&old),
        &Job::unattended(),
        || Ok(next),
        Some(dir.path()),
        |e, _| {
            Err(ArunaError::Oversized {
                url: e.url(),
                limit: 1,
                got: 2,
            })
        },
    );
    assert!(matches!(result, Err(ArunaError::Oversized { .. })));
}

#[test]
fn collection_redirect_selects_a_future_edition_without_a_second_request() {
    let mut record: Value = serde_json::from_str(BETA04).unwrap();
    record["id"] = json!(29000001);
    record["doi"] = json!("10.5281/zenodo.29000001");
    record["metadata"]["relations"]["version"][0]["index"] = json!(3);
    record["files"][0]["key"] = json!("latest-corpus.zip");
    let selected = latest_with(&Job::unattended(), |url, _| {
        assert_eq!(url, "https://zenodo.org/api/records/15459133");
        Ok(record.to_string())
    })
    .unwrap();
    assert_eq!(
        selected.url(),
        "https://zenodo.org/records/29000001/files/latest-corpus.zip?download=1"
    );
}

#[test]
fn offline_never_reverts_to_an_older_verified_archive() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = Edition::parse(BETA03).unwrap();
    assert_eq!(
        newest_known(None, Some(&legacy)).unwrap(),
        reference().unwrap()
    );
    let bytes = b"previous archive";
    let previous = future(bytes);
    let mut newer = future(b"newer archive");
    newer.index += 1;
    newer.record += 1;
    remember(dir.path(), &previous).unwrap();
    remember(dir.path(), &newer).unwrap();
    fs::write(
        dir.path()
            .join(crate::cache::archive_name(&previous.url(), &previous.md5)),
        bytes,
    )
    .unwrap();
    for old in [None, Some(&previous)] {
        assert!(matches!(
            select(
                old,
                &Job::unattended(),
                unavailable,
                Some(dir.path()),
                |_, _| panic!("unexpected download")
            ),
            Err(ArunaError::Edition(EditionIssue::Offline))
        ));
    }
}

#[test]
fn cancelled_lookup_does_not_wait_for_or_consume_a_late_record() {
    let cancel = crate::job::Cancel::new();
    let job = Job::new(&crate::progress::Silent, &cancel);
    let (send, receive) = std::sync::mpsc::channel();
    cancel.cancel();
    assert!(matches!(
        wait_for_record(&job, COLLECTION_URL, receive),
        Err(ArunaError::Cancelled {
            phase: Phase::Obtaining
        })
    ));
    assert!(send.send(Ok(BETA04.to_owned())).is_err());
}
