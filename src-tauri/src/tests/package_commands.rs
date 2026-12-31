use super::inventory::{locate_reader, reader_paths};
use super::read::{corpus_edition, corpus_overview, corpus_stats, corpus_xml};
use std::fs;
use tauri::async_runtime::block_on;

const OLDER_MANIFEST: &str = r#"{"schema":1,"counts":{"documents":7,"groups":2}}"#;

#[test]
fn the_window_can_read_counts_from_a_package_without_xml_statistics() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let package = dir.path().join(aruna::export::PACKAGE);
    fs::create_dir(&package).expect("package directory");
    fs::write(package.join(aruna::export::MANIFEST), OLDER_MANIFEST).expect("old manifest");
    let path = package.display().to_string();

    let stats = block_on(corpus_stats(path.clone())).expect("the old counts are available");
    let wire = serde_json::to_value(stats).expect("the response sent to the window");
    assert_eq!(wire["source"], "manifest");
    assert_eq!(wire["manuscripts"], 7);
    assert_eq!(wire["groups"], 2);
    assert_eq!(
        block_on(corpus_xml(path)).expect_err("this package predates XML statistics"),
        "манифест пакета не содержит сведений о разметке"
    );
}

#[test]
fn read_commands_refuse_a_manifest_outside_the_named_package() {
    let other = tempfile::tempdir().expect("directory with a different name");
    fs::write(other.path().join(aruna::export::MANIFEST), OLDER_MANIFEST).expect("old manifest");
    let path = other.path().display().to_string();

    assert_eq!(
        block_on(corpus_stats(path.clone())).expect_err("foreign directory"),
        "это не пакет корпуса"
    );
    assert_eq!(
        block_on(corpus_xml(path.clone())).expect_err("foreign directory"),
        "это не пакет корпуса"
    );
    assert_eq!(
        block_on(corpus_overview(path)).expect_err("foreign directory"),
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
    assert_eq!(
        startup.err().as_deref(),
        Some("Не удалось открыть библиотеку. Проблем при проверке – 1.")
    );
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

    let overview = serde_json::to_value(block_on(corpus_overview(path.clone())).unwrap()).unwrap();
    assert_eq!(overview["stats"]["status"], "ok");
    assert_eq!(
        overview["stats"]["data"],
        serde_json::to_value(block_on(corpus_stats(path.clone())).unwrap()).unwrap()
    );
    assert_eq!(
        overview["xml"],
        serde_json::to_value(block_on(corpus_xml(path.clone())).unwrap()).unwrap()
    );
    assert_eq!(
        overview["edition"],
        serde_json::to_value(block_on(corpus_edition(path.clone())).unwrap()).unwrap()
    );
    assert!(overview["edition"].as_str().unwrap().contains("Beta 0.3"));

    fs::write(&manifest, json.replace(xml, "false")).unwrap();
    let changed = serde_json::to_value(block_on(corpus_overview(path.clone())).unwrap()).unwrap();
    assert_eq!(changed["stats"], overview["stats"]);
    assert_eq!(changed["edition"], overview["edition"]);
    assert!(changed["xml"].is_null());

    fs::write(&manifest, json.replace(source, "false")).unwrap();
    let changed = serde_json::to_value(block_on(corpus_overview(path.clone())).unwrap()).unwrap();
    assert_eq!(changed["stats"], overview["stats"]);
    assert_eq!(changed["xml"], overview["xml"]);
    assert!(changed["edition"].is_null());

    fs::write(
        &manifest,
        json.replacen(r#""xml":"#, r#""xml":null,"xml":"#, 1),
    )
    .unwrap();
    let changed = serde_json::to_value(block_on(corpus_overview(path.clone())).unwrap()).unwrap();
    assert_eq!(changed["stats"], overview["stats"]);
    assert_eq!(changed["edition"], overview["edition"]);
    assert!(changed["xml"].is_null());

    fs::write(&manifest, format!("{json} trailing damage")).unwrap();
    let changed = serde_json::to_value(block_on(corpus_overview(path)).unwrap()).unwrap();
    assert!(changed["xml"].is_null());
    assert!(changed["edition"].is_null());
    assert_ne!(changed["stats"], overview["stats"]);
}

#[test]
fn invalid_groups_keep_the_xml_summary_and_fall_back_to_the_directory() {
    let dir = tempfile::tempdir().unwrap();
    let package = dir.path().join("TLHdig_Beta_0.3");
    fs::create_dir(&package).unwrap();
    let path = package.display().to_string();
    for groups in ["null", "false", r#"[{"label":"CTH 1","documents":false}]"#] {
        let text = format!(
            r#"{{"counts":{{"documents":7,"groups":2}},"groups":{groups},"xml":{{"documents":7,"well_formed":7,"not_well_formed":0}}}}"#
        );
        fs::write(package.join(aruna::export::MANIFEST), text).unwrap();
        let data = serde_json::to_value(block_on(corpus_overview(path.clone())).unwrap()).unwrap();
        assert_eq!(data["stats"]["data"]["source"], "walk");
        assert_eq!(data["xml"]["documents"], 7);
    }
}

#[test]
fn damaged_anomaly_counts_saturate_before_conversion_to_the_wire_type() {
    let dir = tempfile::tempdir().unwrap();
    let package = dir.path().join(aruna::export::PACKAGE);
    fs::create_dir(&package).unwrap();
    let huge = serde_json::json!({
        "counts": {"documents": 7, "groups": 2},
        "fonts": {"documents_not_in_nfc": 0, "documents_with_private_use": 0,
            "anomalies": {"one": usize::MAX, "two": 1}}
    });
    fs::write(package.join(aruna::export::MANIFEST), huge.to_string()).unwrap();
    let path = package.display().to_string();
    let overview = block_on(corpus_overview(path.clone())).unwrap();
    let stats = block_on(corpus_stats(path)).unwrap();
    let data = serde_json::to_value(overview).unwrap();
    assert_eq!(data["stats"]["data"], serde_json::to_value(stats).unwrap());
    assert_eq!(data["stats"]["data"]["fonts"]["anomalies"], u32::MAX);
}
