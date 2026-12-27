use super::*;
use aruna::sha256::sha256_hex;
use serde_json::{json, to_value};
use std::fs;

const XML_ERROR: &str = "Не удалось прочитать разметку этой рукописи.";

// Здесь важен и результат IPC после передачи задачи в пул блокирующих потоков.
fn corpus_tree(pkg: String) -> Result<Vec<CthNode>, String> {
    tauri::async_runtime::block_on(super::corpus_tree(pkg))
}

fn corpus_fragment(pkg: String, cth: Cth, id: String) -> Result<FragmentDoc, String> {
    tauri::async_runtime::block_on(super::corpus_fragment(pkg, cth, id))
}

#[test]
fn tree_command_retries_the_same_directory_after_a_read_error() {
    let (_dir, pkg) = fixture(FIXTURE);
    let path = Path::new(&pkg).join("manifest.json");
    let original = fs::read(&path).unwrap();
    fs::write(&path, "{").unwrap();
    assert_eq!(
        corpus_tree(pkg.clone()).err().as_deref(),
        Some("Не удалось прочитать каталог библиотеки.")
    );
    fs::write(&path, original).unwrap();
    assert_eq!(corpus_tree(pkg.clone()).unwrap().len(), 1);
    assert_eq!(
        corpus_fragment(pkg, FIRST, "missing".into())
            .err()
            .as_deref(),
        Some("Рукопись не найдена в этом издании.")
    );
}

const FIRST: Cth = Cth::Number(1);
const FIXTURE: &[u8] = include_bytes!("../../../../cli/fixtures/xml/valid/typical.xml");
const PDF: &[u8] = b"%PDF-1.7\nfixture\n%%EOF\n";

const NU: &[u8] = br#"<AOxml><text><lb lnr="1"/><w>nu</w></text></AOxml>"#;
const MA: &[u8] = br#"<AOxml><text><lb lnr="1"/><w>ma</w></text></AOxml>"#;

pub(super) fn fixture(xml: &[u8]) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("TLHdig_Beta_0.4");
    fs::create_dir_all(root.join("CTH 1")).unwrap();
    fs::write(root.join("CTH 1/test.xml"), xml).unwrap();
    fs::write(root.join("CTH 1/test.pdf"), PDF).unwrap();
    let entry = json!({"file":"CTH 1/test.xml","sha256":sha256_hex(xml),"pdf":"CTH 1/test.pdf",
        "siglum":"test","lang":"Hit","corpus":"HAnn","editor":"DS","year":"—"});
    let mut other = entry.clone();
    other["file"] = json!("CTH 1/second.xml");
    other["pdf"] = json!({"refused":"model"});
    fs::write(root.join("CTH 1/second.xml"), xml).unwrap();
    let m = json!({"package":"TLHdig_Beta_0.4","run":{"id":"run"},"groups":[{"label":"CTH 1","documents":[entry,other]}]});
    fs::write(root.join("manifest.json"), m.to_string()).unwrap();
    (dir, root.to_str().unwrap().into())
}

fn first_id(pkg: &str) -> String {
    corpus_tree(pkg.to_owned()).unwrap()[0].fragments[0]
        .id
        .clone()
}

#[test]
fn cached_tree_does_not_authorize_changed_xml_or_an_old_run() {
    let (_dir, pkg) = fixture(FIXTURE);
    let root = Path::new(&pkg);
    let tree = corpus_tree(pkg.clone()).unwrap();
    let id = &tree[0].fragments[0].id;
    let xml = root.join("CTH 1/test.xml");
    assert!(corpus_fragment(pkg.clone(), FIRST, id.clone()).unwrap().pdf);
    fs::remove_file(root.join("CTH 1/test.pdf")).unwrap();
    assert!(!corpus_fragment(pkg.clone(), FIRST, id.clone()).unwrap().pdf);
    fs::write(&xml, [FIXTURE, b" "].concat()).unwrap();
    assert_eq!(
        corpus_fragment(pkg.clone(), FIRST, id.clone())
            .err()
            .unwrap(),
        XML_ERROR
    );
    fs::write(xml, FIXTURE).unwrap();
    fs::write(root.join("CTH 1/test.pdf"), PDF).unwrap();
    let path = root.join("manifest.json");
    let next = root.join("new.json");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(
        &next,
        original.replace("\"run\":{\"id\":\"run\"}", "\"run\":{\"id\":\"new\"}"),
    )
    .unwrap();
    fs::rename(next, &path).unwrap();
    assert!(corpus_fragment(pkg.clone(), FIRST, id.clone()).is_err());
    assert!(save_with(root, FIRST, id, |_| panic!()).is_err());
    let fresh = first_id(&pkg);
    assert!(corpus_fragment(pkg, FIRST, fresh).unwrap().pdf);
}

#[test]
fn reordered_homonyms_with_the_same_run_reject_stale_tree_keys() {
    let (_dir, pkg) = fixture(NU);
    let root = Path::new(&pkg);
    let path = root.join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let docs = &mut manifest["groups"][0]["documents"];
    docs[1]["sha256"] = json!(sha256_hex(MA));
    docs[1]["pdf"] = json!("CTH 1/second.pdf");
    fs::write(root.join("CTH 1/second.xml"), MA).unwrap();
    fs::write(root.join("CTH 1/second.pdf"), PDF).unwrap();
    fs::write(&path, manifest.to_string()).unwrap();
    let old = corpus_tree(pkg.clone()).unwrap();
    let key = &old[0].fragments[0].id;
    let read = |id: &str| corpus_fragment(pkg.clone(), FIRST, id.to_owned());
    assert_eq!(read(key).unwrap().pages[0].lines[0].words[0][0].t, "nu");

    // Между двумя командами IPC, а не во время чтения одного снимка.
    manifest["groups"][0]["documents"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    let next = root.join("new.json");
    fs::write(&next, manifest.to_string()).unwrap();
    fs::rename(next, path).unwrap();
    assert!(read(key).is_err());
    assert!(save_with(root, FIRST, key, |_| panic!()).is_err());
    let new = corpus_tree(pkg.clone()).unwrap();
    for (before, after) in old[0].fragments.iter().zip(new[0].fragments.iter().rev()) {
        assert_eq!(before.fingerprint, after.fingerprint);
        assert_eq!(before.detail, after.detail);
    }
    let rows = &new[0].fragments;
    assert_eq!(
        read(&rows[0].id).unwrap().pages[0].lines[0].words[0][0].t,
        "ma"
    );
    assert_eq!(
        read(&rows[1].id).unwrap().pages[0].lines[0].words[0][0].t,
        "nu"
    );
}

#[test]
fn same_position_does_not_authorize_another_digest_file_or_siglum() {
    for (field, value) in [
        ("sha256", json!(sha256_hex(MA))),
        ("file", json!("CTH 1/moved.xml")),
        ("siglum", json!("another")),
    ] {
        let (_dir, pkg) = fixture(NU);
        let root = Path::new(&pkg);
        let old = first_id(&pkg);
        let path = root.join("manifest.json");
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["groups"][0]["documents"][0][field] = value;
        match field {
            "sha256" => fs::write(root.join("CTH 1/test.xml"), MA).unwrap(),
            "file" => {
                fs::rename(root.join("CTH 1/test.xml"), root.join("CTH 1/moved.xml")).unwrap()
            }
            _ => {}
        }
        fs::write(path, manifest.to_string()).unwrap();
        assert!(corpus_fragment(pkg.clone(), FIRST, old).is_err(), "{field}");
        let fresh = first_id(&pkg);
        assert!(corpus_fragment(pkg, FIRST, fresh).is_ok(), "{field}");
    }
}

#[test]
fn same_size_xml_substitution_is_rejected_before_and_after_caching() {
    let (original, changed) = (NU, MA);
    assert_eq!(original.len(), changed.len());

    // С собственным манифестом измененная рукопись успешно читается.
    let (_control, valid) = fixture(changed);
    let id = first_id(&valid);
    let doc = corpus_fragment(valid, FIRST, id).unwrap();
    assert_eq!(doc.pages[0].lines[0].words[0][0].t, "ma");

    let (_dir, pkg) = fixture(original);
    let id = first_id(&pkg);
    let xml = Path::new(&pkg).join("CTH 1/test.xml");
    let read = || corpus_fragment(pkg.clone(), FIRST, id.clone());

    // Меняем только XML на месте. Манифест и ключ кеша остаются прежними.
    fs::write(&xml, changed).unwrap();
    assert_eq!(read().err().as_deref(), Some(XML_ERROR));
    fs::write(&xml, original).unwrap();
    assert_eq!(read().unwrap().pages[0].lines[0].words[0][0].t, "nu");
    fs::write(&xml, changed).unwrap();
    assert_eq!(read().err().as_deref(), Some(XML_ERROR));
}

#[test]
fn changes_with_the_same_run_size_and_mtime_refresh_the_index() {
    let (_dir, pkg) = fixture(FIXTURE);
    let path = Path::new(&pkg).join("manifest.json");
    let tree = corpus_tree(pkg.clone()).unwrap();
    let id = &tree[0].fragments[0].id;
    let original = fs::read_to_string(&path).unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, original.replace("Hit", "Hat")).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let doc = corpus_fragment(pkg.clone(), FIRST, id.clone()).unwrap();
    assert_eq!(doc.meta.lang.as_deref(), Some("Hat"));
    fs::write(&path, "{").unwrap();
    assert!(corpus_tree(pkg.clone()).is_err());
    assert!(corpus_fragment(pkg.clone(), FIRST, id.clone()).is_err());
    fs::write(path, original).unwrap();
    let doc = corpus_fragment(pkg, FIRST, id.clone()).unwrap();
    assert_eq!(doc.meta.lang.as_deref(), Some("Hit"));
}

#[cfg(unix)]
#[test]
fn cached_manifest_cannot_be_replaced_by_a_link() {
    let (dir, pkg) = fixture(FIXTURE);
    let id = first_id(&pkg);
    let root = Path::new(&pkg);
    let manifest = root.join("manifest.json");
    let outside = dir.path().join("other.json");
    fs::rename(&manifest, &outside).unwrap();
    std::os::unix::fs::symlink(outside, manifest).unwrap();
    assert!(corpus_tree(pkg.clone()).is_err());
    assert!(corpus_fragment(pkg.clone(), FIRST, id.clone()).is_err());
    assert!(save_with(root, FIRST, &id, |_| panic!()).is_err());
}

#[test]
fn tree_keeps_homonyms_separate_and_shares_inventory_aliases() {
    let (_dir, pkg) = fixture(FIXTURE);
    let tree = corpus_tree(pkg.clone()).unwrap();
    let first_id = &tree[0].fragments[0].id;
    let second_id = &tree[0].fragments[1].id;
    assert!(first_id.starts_with("run:1:0@"));
    assert!(second_id.starts_with("run:1:1@"));
    let row = json!({"id":first_id,"label":"test","fingerprint":sha256_hex(FIXTURE),"detail":"HAnn · № 2","lang":"Hit","corpus":"HAnn","editor":"DS","year":null,"editorAliases":["Daniel Schwemer"]});
    let mut second = row.clone();
    second["id"] = json!(second_id);
    second["detail"] = json!("HAnn · № 1");
    assert_eq!(
        to_value(&tree).unwrap(),
        json!([{"cth":1,"name":"Proclamation of Anitta","fragments":[row,second]}])
    );
    assert!(
        !corpus_fragment(pkg.clone(), FIRST, second_id.clone())
            .unwrap()
            .pdf
    );
    assert!(corpus_fragment(pkg.clone(), FIRST, "run:1:0".into()).is_err());
    assert!(corpus_fragment(pkg, FIRST, first_id.replacen("run:", "old:", 1)).is_err());
}

#[test]
fn fragment_dto_preserves_markup_and_missing_values() {
    let xml = r#"<AOxml><body><text><lb lnr="obv. 1" cu="𒀀▒"/><w><d>M</d>ḫa-a+na</w> <w><del_in/><sGr>DUMU</sGr><del_fin/></w><lb lnr="rev. 2"/>nu</text></body></AOxml>"#;
    let (_dir, pkg) = fixture(xml.as_bytes());
    let id = first_id(&pkg);
    let doc = corpus_fragment(pkg, FIRST, id.clone()).unwrap();
    assert_eq!(
        to_value(doc).unwrap(),
        json!({
            "key":{"cth":1,"id":id},"cth":1,"cthName":"Proclamation of Anitta","label":"test","pdf":true,"detail":"HAnn · № 2",
            "meta":{"lang":"Hit","corpus":"HAnn","editor":"DS","year":null},
            "pages":[{"side":"obv.","lines":[{"n":1,"cuneiform":"𒀀▒","words":[
                [{"t":"M","k":"det"},{"t":"ḫa-a+na","k":"syl"}],
                [{"t":"[","k":"lac"},{"t":"DUMU","k":"sum"},{"t":"]","k":"lac"}]]}]},
            {"side":"rev.","lines":[{"n":2,"cuneiform":null,"words":[[{"t":"nu","k":"syl"}]]}]}]
        })
    );
}

#[test]
fn save_pdf_copies_only_a_ready_pdf_and_respects_cancel() {
    let (dir, pkg) = fixture(FIXTURE);
    let tree = corpus_tree(pkg.clone()).unwrap();
    let rows = &tree[0].fragments;
    let id = rows[0].id.clone();
    let root = Path::new(&pkg);
    let target = dir.path().join("saved.pdf");
    save_with(root, FIRST, &id, |_| Ok(None)).unwrap();
    assert!(!target.exists());
    save_with(root, FIRST, &id, |name| {
        assert_eq!(name, "test.pdf");
        Ok(Some(target.clone()))
    })
    .unwrap();
    assert_eq!(fs::read(target).unwrap(), PDF);
    assert_eq!(
        save_with(root, FIRST, &rows[1].id, |_| panic!()).unwrap_err(),
        ReaderError::NoPdf
    );
    fs::remove_file(root.join("CTH 1/test.pdf")).unwrap();
    assert!(!corpus_fragment(pkg.clone(), FIRST, id.clone()).unwrap().pdf);
    assert_eq!(
        save_with(root, FIRST, &id, |_| panic!()).unwrap_err(),
        ReaderError::NoPdf
    );
}

#[test]
fn incomplete_pdf_never_reaches_the_save_dialog() {
    let (_dir, pkg) = fixture(FIXTURE);
    let id = first_id(&pkg);
    let root = Path::new(&pkg);
    for broken in [
        b"%PDF-1.7\ntruncated".as_slice(),
        b"broken\n%%EOF",
        b"%PDF-1.7\n%%EOF\nmore",
    ] {
        fs::write(root.join("CTH 1/test.pdf"), broken).unwrap();
        assert_eq!(
            save_with(root, FIRST, &id, |_| panic!()).unwrap_err(),
            ReaderError::NoPdf
        );
    }
}

#[test]
fn failed_pdf_save_leaves_no_temporary_copy() {
    let (dir, pkg) = fixture(FIXTURE);
    let id = first_id(&pkg);
    let root = Path::new(&pkg);
    let output = dir.path().join("output");
    let target = output.join("saved.pdf");
    fs::create_dir_all(&target).unwrap();
    assert_eq!(
        save_with(root, FIRST, &id, |_| Ok(Some(target.clone()))).unwrap_err(),
        ReaderError::Save
    );
    assert_eq!(fs::read_dir(output).unwrap().count(), 1);
    assert!(target.is_dir());
    assert_eq!(fs::read(root.join("CTH 1/test.pdf")).unwrap(), PDF);
}

#[test]
fn damaged_xml_does_not_leak_the_path() {
    let (_dir, pkg) = fixture(b"<broken>");
    let id = first_id(&pkg);
    assert_eq!(
        corpus_fragment(pkg, FIRST, id.clone()).err().unwrap(),
        XML_ERROR
    );
}

#[cfg(unix)]
#[test]
fn linked_group_is_not_read_or_copied() {
    let (dir, pkg) = fixture(FIXTURE);
    let id = first_id(&pkg);
    let root = Path::new(&pkg);
    let outside = dir.path().join("other");
    fs::rename(root.join("CTH 1"), &outside).unwrap();
    std::os::unix::fs::symlink(outside, root.join("CTH 1")).unwrap();
    assert!(corpus_fragment(pkg.clone(), FIRST, id.clone()).is_err());
    assert_eq!(
        save_with(root, FIRST, &id, |_| panic!()).unwrap_err(),
        ReaderError::NoPdf
    );
}

#[test]
#[ignore = "requires an exported TLHdig package in ARUNA_READER_PACKAGE"]
fn installed_reader() {
    let pkg = std::env::var("ARUNA_READER_PACKAGE").unwrap();
    let tree = corpus_tree(pkg.clone()).unwrap();
    let count: usize = tree.iter().map(|g| g.fragments.len()).sum();
    let first = tree
        .iter()
        .find(|g| g.cth == FIRST)
        .unwrap()
        .fragments
        .iter()
        .find(|f| f.label == "KBo 3.22")
        .unwrap();
    assert_eq!(first.corpus.as_deref(), Some("HAnn"));
    let doc = corpus_fragment(pkg.clone(), FIRST, first.id.clone()).unwrap();
    let page = doc
        .pages
        .iter()
        .find(|p| p.side.as_deref() == Some("obv."))
        .unwrap();
    for n in [1, 10] {
        let line = page.lines.iter().find(|l| l.n == Some(n)).unwrap();
        assert!(line.cuneiform.as_ref().unwrap().contains('▒'));
        let text: String = line.words.iter().flatten().map(|p| p.t.as_str()).collect();
        assert!(text.contains("ḫa-a+na"));
    }
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("copy.pdf");
    save_with(Path::new(&pkg), FIRST, &first.id, |_| {
        Ok(Some(target.clone()))
    })
    .unwrap();
    assert_eq!(
        fs::read(target).unwrap(),
        fs::read(Path::new(&pkg).join("CTH 1/KBo 3.22.pdf")).unwrap()
    );
    // Сравниваем и порядок записей, и все поля, которые получает окно.
    println!(
        "corpus_tree SHA-256 {}",
        sha256_hex(&serde_json::to_vec(&tree).unwrap())
    );
    println!(
        "KBo 3.22 SHA-256 {}",
        sha256_hex(&serde_json::to_vec(&doc).unwrap())
    );
    println!(
        "{} groups, {count} documents, {} pages, KBo 3.22 obv. 1/10, PDF identical",
        tree.len(),
        doc.pages.len()
    );
}

#[test]
fn rich_text_keeps_line_labels_indices_and_notes_at_their_anchors() {
    let xml = r#"<AOxml><text><Manuscripts>header<note c="title note"/></Manuscripts><lb lnr="rev. 1′" cu="𒀀&lt;corr c='x'/&gt;"/>A<subscr c="7"/><materlect c="a"/><note c="&lt;P_f_1&gt;first paragraph&lt;/P_f_1&gt;&lt;P_f_2&gt;B&lt;subscr c='2'/&gt;&lt;/P_f_2&gt;"/>C</text></AOxml>"#;
    let (_dir, pkg) = fixture(xml.as_bytes());
    let id = first_id(&pkg);
    let doc = corpus_fragment(pkg, FIRST, id.clone()).unwrap();
    let line = &doc.pages[0].lines[0];
    assert_eq!(doc.notes[0].t, "title note");
    assert_eq!(doc.pages.len(), 1);
    assert_eq!(doc.pages[0].side.as_deref(), Some("rev."));
    assert_eq!(line.label.as_deref(), Some("1′"));
    assert_eq!(line.cuneiform.as_deref(), Some("𒀀x"));
    assert_eq!(
        to_value(&line.cu_parts).unwrap(),
        json!([{"k":"syl","t":"𒀀"},{"k":"sup","t":"x"}])
    );
    assert_eq!(
        to_value(&line.words).unwrap(),
        json!([[
            {"k":"syl","t":"A"},{"k":"sub","t":"7"},{"k":"sup","t":"a"},
            {"k":"note","t":"first paragraph\nB2","note":[
                [{"k":"syl","t":"first paragraph"}],
                [{"k":"syl","t":"B"},{"k":"sub","t":"2"}]
            ]},{"k":"syl","t":"C"}
        ]])
    );
}

#[test]
fn duplicate_sigla_show_only_the_needed_source_details() {
    let (_dir, pkg) = fixture(FIXTURE);
    let path = Path::new(&pkg).join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let docs = manifest["groups"][0]["documents"].as_array_mut().unwrap();
    docs[0]["corpus"] = json!("TLH");
    docs[1]["corpus"] = json!("SVH");
    let mut last = docs[1].clone();
    last["source_entry"] = json!("archive/CTH 76_XML_SVH/KBo 19.73a+.xml");
    docs.push(last);
    fs::write(path, manifest.to_string()).unwrap();
    let tree = corpus_tree(pkg.clone()).unwrap();
    let labels: Vec<_> = tree[0]
        .fragments
        .iter()
        .map(|f| f.detail.as_deref())
        .collect();
    assert_eq!(
        labels,
        [Some("TLH"), Some("SVH"), Some("SVH · KBo 19.73a+")]
    );
    let doc = corpus_fragment(pkg, FIRST, tree[0].fragments[2].id.clone()).unwrap();
    assert_eq!(doc.detail.as_deref(), labels[2]);
}

#[test]
fn missing_metadata_is_normalized_before_distinguishing_sigla() {
    let (_dir, pkg) = fixture(FIXTURE);
    let path = Path::new(&pkg).join("manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let docs = manifest["groups"][0]["documents"].as_array_mut().unwrap();
    docs[0]["corpus"] = json!("  ");
    docs[0]["source_entry"] = json!("archive/first.xml");
    docs[1]["corpus"] = json!("—");
    docs[1]["source_entry"] = json!("archive/second.xml");
    for doc in docs {
        doc["lang"] = json!(" — ");
        doc["editor"] = json!("");
    }
    fs::write(path, manifest.to_string()).unwrap();

    let tree = corpus_tree(pkg.clone()).unwrap();
    let rows = &tree[0].fragments;
    assert_eq!(rows[0].detail.as_deref(), Some("first"));
    assert_eq!(rows[1].detail.as_deref(), Some("second"));
    for row in rows {
        assert!(row.lang.is_none() && row.corpus.is_none() && row.editor.is_none());
        assert!(row.editor_aliases.is_empty());
        let doc = corpus_fragment(pkg.clone(), FIRST, row.id.clone()).unwrap();
        assert_eq!(doc.detail, row.detail);
        assert!(doc.meta.lang.is_none() && doc.meta.corpus.is_none() && doc.meta.editor.is_none());
    }
}

#[test]
fn subdivision_does_not_break_the_tree_or_merge_with_its_parent() {
    let (dir, pkg) = fixture(NU);
    let root = Path::new(&pkg);
    let path = root.join("manifest.json");
    let mut m: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let records = [
        "CTH 547_XML_TLH/a.xml",
        "CTH 547.1_XML_TLH/b.xml",
        "CTH 547.10_XML_TLH/c.xml",
        "unknown.xml",
    ]
    .map(|path| aruna::parse::parse_manuscript(path, "<AOxml/>"));
    let groups = m["groups"].as_array_mut().unwrap();
    let labels = records
        .iter()
        .map(aruna::parse::group_label)
        .chain(["CTH 547/e", "CTH A12"]);
    for label in labels {
        let folder = aruna::export::naming::dir_component(label);
        fs::create_dir(root.join(&folder)).unwrap();
        fs::write(root.join(&folder).join("test.xml"), NU).unwrap();
        fs::write(
            root.join(&folder).join("test.pdf"),
            format!("%PDF-1.7\n{label}\n%%EOF\n"),
        )
        .unwrap();
        let mut entry = groups[0]["documents"][0].clone();
        entry["file"] = json!(format!("{folder}/test.xml"));
        entry["pdf"] = json!(format!("{folder}/test.pdf"));
        groups.push(json!({"label": label, "documents": [entry]}));
    }
    assert_eq!(groups[2]["label"], "CTH 547.1");
    fs::write(path, m.to_string()).unwrap();
    let tree = corpus_tree(pkg.clone()).unwrap();
    let keys: Vec<_> = tree.iter().map(|g| &g.cth).collect();
    assert_eq!(
        to_value(keys).unwrap(),
        json!([1, 547, "547.1", "547.10", "—", "547/e", "A12"])
    );
    assert!(tree[1].name.starts_with("Liver models"));
    assert_eq!(tree[2].name, format!("{} (title of CTH 547)", tree[1].name));
    assert!(tree[4].name.is_empty() && tree[6].name.is_empty());
    for group in &tree {
        let id = &group.fragments[0].id;
        let cth: Cth = serde_json::from_value(to_value(&group.cth).unwrap()).unwrap();
        let doc = corpus_fragment(pkg.clone(), cth, id.clone()).unwrap();
        assert_eq!(doc.cth, group.cth);
        assert_eq!(doc.key.cth, group.cth);
        assert_eq!(doc.cth_name, group.name);
        assert!(doc.pdf);
    }
    let child = &tree[2].fragments[0].id;
    assert!(corpus_fragment(pkg.clone(), tree[1].cth.clone(), child.clone()).is_err());
    assert!(save_with(root, tree[3].cth.clone(), child, |_| panic!()).is_err());
    let copy = dir.path().join("copy.pdf");
    save_with(root, tree[2].cth.clone(), child, |_| Ok(Some(copy.clone()))).unwrap();
    assert_eq!(
        fs::read_to_string(copy).unwrap(),
        "%PDF-1.7\nCTH 547.1\n%%EOF\n"
    );
}

#[test]
fn group_keys_preserve_the_run_and_original_directory_spelling() {
    let (_dir, pkg) = fixture(NU);
    let root = Path::new(&pkg);
    let path = root.join("manifest.json");
    let mut m: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    m["run"]["id"] = json!("run:copy@2");
    m["groups"][0]["label"] = json!("CTH 01");
    m["groups"][0]["documents"][0]["file"] = json!("CTH 01/test.xml");
    m["groups"][0]["documents"][0]["pdf"] = json!("CTH 01/test.pdf");
    fs::rename(root.join("CTH 1"), root.join("CTH 01")).unwrap();
    // В другом каталоге тоже лежит правильный XML с тем же SHA-256.
    // Отказ должен зависеть от пути, а не от отсутствия файла.
    fs::create_dir(root.join("CTH 1")).unwrap();
    fs::write(root.join("CTH 1/second.xml"), NU).unwrap();
    fs::write(path, m.to_string()).unwrap();

    let tree = corpus_tree(pkg.clone()).unwrap();
    assert_eq!(tree[0].cth, FIRST);
    let id = &tree[0].fragments[0].id;
    assert!(id.starts_with("run:copy@2:1:0@"));
    assert!(corpus_fragment(pkg.clone(), FIRST, id.clone()).unwrap().pdf);
    assert!(corpus_fragment(pkg.clone(), FIRST, id.replace("run:copy@2", "copy@2")).is_err());
    // У второй записи остался путь с другим написанием каталога.
    let second = &tree[0].fragments[1].id;
    assert!(corpus_fragment(pkg, FIRST, second.clone()).is_err());
}

#[test]
fn ambiguous_cth_cannot_open_another_groups_document() {
    let (_dir, pkg) = fixture(FIXTURE);
    let id = first_id(&pkg);
    let path = Path::new(&pkg).join("manifest.json");
    let mut m: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut another = m["groups"][0].clone();
    another["label"] = json!("CTH 01");
    another["documents"][0]["siglum"] = json!("unrelated");
    m["groups"].as_array_mut().unwrap().push(another);
    fs::write(path, m.to_string()).unwrap();
    assert!(corpus_tree(pkg.clone()).is_err());
    assert!(corpus_fragment(pkg.clone(), FIRST, id.clone()).is_err());
    assert!(save_with(Path::new(&pkg), FIRST, &id, |_| panic!()).is_err());
}

#[test]
fn pdf_is_checked_before_the_dialog_and_saved_from_the_same_snapshot() {
    let (dir, pkg) = fixture(FIXTURE);
    let id = first_id(&pkg);
    let root = Path::new(&pkg);
    let xml = root.join("CTH 1/test.xml");
    let target = dir.path().join("chosen.pdf");
    corpus_fragment(pkg.clone(), FIRST, id.clone()).unwrap();
    fs::write(&xml, b"changed").unwrap();
    assert_eq!(
        save_with(root, FIRST, &id, |_| panic!()).unwrap_err(),
        ReaderError::Xml
    );
    fs::write(xml, FIXTURE).unwrap();
    save_with(root, FIRST, &id, |_| {
        fs::write(root.join("CTH 1/test.pdf"), b"%PDF-new").unwrap();
        Ok(Some(target.clone()))
    })
    .unwrap();
    assert_eq!(fs::read(target).unwrap(), PDF);
}
