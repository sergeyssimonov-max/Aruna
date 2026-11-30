use super::inventory::{check_inventory_for_opening, locate_reader, reader_paths};
use super::read::{corpus_edition, corpus_overview, corpus_stats, corpus_xml};
use std::fs;

const OLDER_MANIFEST: &str = r#"{"schema":1,"counts":{"documents":7,"groups":2}}"#;

#[test]
fn the_window_can_read_counts_from_a_package_without_xml_statistics() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let package = dir.path().join(aruna::export::PACKAGE);
    fs::create_dir(&package).expect("package directory");
    fs::write(package.join(aruna::export::MANIFEST), OLDER_MANIFEST).expect("old manifest");
    let path = package.display().to_string();

    let stats = corpus_stats(path.clone()).expect("the old counts are available");
    let wire = serde_json::to_value(stats).expect("the response sent to the window");
    assert_eq!(wire["source"], "manifest");
    assert_eq!(wire["manuscripts"], 7);
    assert_eq!(wire["groups"], 2);
    assert_eq!(
        corpus_xml(path).expect_err("this package predates XML statistics"),
        "манифест пакета не содержит сведений о разметке"
    );
}

#[test]
fn read_commands_refuse_a_manifest_outside_the_named_package() {
    let other = tempfile::tempdir().expect("directory with a different name");
    fs::write(other.path().join(aruna::export::MANIFEST), OLDER_MANIFEST).expect("old manifest");
    let path = other.path().display().to_string();

    assert_eq!(
        corpus_stats(path.clone()).expect_err("foreign directory"),
        "это не пакет корпуса"
    );
    assert_eq!(
        corpus_xml(path.clone()).expect_err("foreign directory"),
        "это не пакет корпуса"
    );
    assert_eq!(
        corpus_overview(path).expect_err("foreign directory"),
        "это не пакет корпуса"
    );
}

#[test]
fn location_reports_a_broken_edition_without_falling_back_to_downloads() {
    let downloads = tempfile::tempdir().unwrap();
    let chosen = tempfile::tempdir().unwrap();
    let package = chosen.path().join("TLHdig_Beta_0.4");
    fs::create_dir(&package).unwrap();
    fs::write(package.join("TLHdig_Beta_0.4.html"), b"inventory").unwrap();
    fs::write(package.join(aruna::export::MANIFEST), b"{broken").unwrap();
    let result = locate_reader(downloads.path(), Some(chosen.path().to_owned()));
    assert_eq!(
        result.err().as_deref(),
        Some("Не удалось проверить папку библиотеки. По описи и сопроводительным сведениям не удалось установить издание библиотеки.")
    );
}

#[test]
fn recovery_errors_keep_backup_paths_out_of_the_window() {
    let downloads = tempfile::tempdir().unwrap();
    let chosen = tempfile::tempdir().unwrap();
    let backup = chosen
        .path()
        .join(format!(".{}.previous", aruna::export::PACKAGE));
    fs::create_dir(&backup).unwrap();
    let detail = aruna::export::reader_paths(chosen.path()).unwrap_err();
    assert!(detail.to_string().contains(backup.to_str().unwrap()));

    let startup = locate_reader(downloads.path(), Some(chosen.path().to_owned()));
    let inventory = chosen
        .path()
        .join(aruna::export::PACKAGE)
        .join(aruna::paths::OUTPUT_FILE_NAME);
    let opening =
        check_inventory_for_opening(&inventory, Some(chosen.path()), Some(downloads.path()));
    for message in [startup.err(), opening.err()] {
        assert_eq!(
            message.as_deref(),
            Some("Не удалось открыть библиотеку. Проблем при проверке – 1.")
        );
    }
    assert!(backup.is_dir());
}

#[test]
fn opening_through_a_library_folder_alias_restores_the_previous_package() {
    use std::io::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("library");
    fs::create_dir(&library).unwrap();
    let archive = dir.path().join("fixture.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    zip.start_file(
        "root/CTH 1_XML_HFR/KBo 1.1.xml",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(include_bytes!(
        "../../../cli/fixtures/xml/valid/sections.xml"
    ))
    .unwrap();
    zip.finish().unwrap();
    let fonts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../cli/resources/fonts");
    aruna::export::build(
        &archive,
        &library,
        "test",
        &aruna::app::load_fonts(Some(&fonts)).unwrap(),
        &aruna::job::Job::unattended(),
    )
    .unwrap();

    let package = library.join(aruna::export::PACKAGE);
    let backup = library.join(format!(".{}.previous", aruna::export::PACKAGE));
    let inventory_name = aruna::paths::OUTPUT_FILE_NAME;
    let original = fs::read(package.join(inventory_name)).unwrap();
    let alias = dir.path().join("library-alias");
    std::os::unix::fs::symlink(&library, &alias).unwrap();
    let inventory = alias.join(aruna::export::PACKAGE).join(inventory_name);

    for (chosen, downloads) in [
        (Some(library.as_path()), None),
        (None, Some(library.as_path())),
    ] {
        fs::rename(&package, &backup).unwrap();
        assert!(!inventory.exists());
        check_inventory_for_opening(&inventory, chosen, downloads)
            .expect("opening must recover the library through its alias");
        assert_eq!(fs::read(&inventory).unwrap(), original);
        assert!(!backup.exists());
    }
}

#[test]
fn opening_a_standalone_inventory_does_not_recover_its_folder() {
    let chosen = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let package = outside.path().join(aruna::export::PACKAGE);
    fs::create_dir(&package).unwrap();
    let inventory = package.join(aruna::paths::OUTPUT_FILE_NAME);
    fs::write(&inventory, b"<html></html>").unwrap();
    let backup = outside
        .path()
        .join(format!(".{}.previous", aruna::export::PACKAGE));
    fs::create_dir(&backup).unwrap();

    // Recovery would reject this incomplete package and prevent opening.
    check_inventory_for_opening(&inventory, Some(chosen.path()), None).unwrap();
    assert_eq!(fs::read(inventory).unwrap(), b"<html></html>");
    assert!(backup.is_dir());
}

#[test]
fn location_keeps_a_system_error_and_its_path_out_of_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("not-a-directory");
    fs::write(&parent, b"file").unwrap();
    assert_eq!(
        reader_paths(&parent).unwrap_err(),
        "Не удалось проверить папку библиотеки."
    );
}

#[test]
fn overview_keeps_independent_sections_and_observes_manifest_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let package = dir.path().join("TLHdig_Beta_0.3");
    fs::create_dir(&package).unwrap();
    let manifest = package.join(aruna::export::MANIFEST);
    let path = package.display().to_string();
    let source = r#"{"archive_md5":"f9acbc8db3111cc7dd88d82f7819a912"}"#;
    let xml = r#"{"documents":7,"well_formed":7,"not_well_formed":0}"#;
    let json =
        format!(r#"{{"source":{source},"counts":{{"documents":7,"groups":2}},"xml":{xml}}}"#);
    fs::write(&manifest, &json).unwrap();

    let overview = serde_json::to_value(corpus_overview(path.clone()).unwrap()).unwrap();
    assert_eq!(overview["stats"]["status"], "ok");
    assert_eq!(
        overview["stats"]["data"],
        serde_json::to_value(corpus_stats(path.clone()).unwrap()).unwrap()
    );
    assert_eq!(
        overview["xml"],
        serde_json::to_value(corpus_xml(path.clone()).unwrap()).unwrap()
    );
    assert_eq!(
        overview["edition"],
        serde_json::to_value(corpus_edition(path.clone()).unwrap()).unwrap()
    );
    assert!(overview["edition"].as_str().unwrap().contains("Beta 0.3"));

    fs::write(&manifest, json.replace(xml, "false")).unwrap();
    let changed = serde_json::to_value(corpus_overview(path.clone()).unwrap()).unwrap();
    assert_eq!(changed["stats"], overview["stats"]);
    assert_eq!(changed["edition"], overview["edition"]);
    assert!(changed["xml"].is_null());

    fs::write(&manifest, json.replace(source, "false")).unwrap();
    let changed = serde_json::to_value(corpus_overview(path.clone()).unwrap()).unwrap();
    assert_eq!(changed["stats"], overview["stats"]);
    assert_eq!(changed["xml"], overview["xml"]);
    assert!(changed["edition"].is_null());

    fs::write(
        &manifest,
        json.replacen(r#""xml":"#, r#""xml":null,"xml":"#, 1),
    )
    .unwrap();
    let changed = serde_json::to_value(corpus_overview(path.clone()).unwrap()).unwrap();
    assert_eq!(changed["stats"], overview["stats"]);
    assert_eq!(changed["edition"], overview["edition"]);
    assert!(changed["xml"].is_null());

    fs::write(&manifest, format!("{json} trailing damage")).unwrap();
    let changed = serde_json::to_value(corpus_overview(path).unwrap()).unwrap();
    assert!(changed["xml"].is_null());
    assert!(changed["edition"].is_null());
    assert_ne!(changed["stats"], overview["stats"]);
}
