//! Checking a finished package against the model it was built from.
//!
//! Both directions, because one of them alone proves nothing useful. Every link
//! in the inventory has to reach a file that is there; every file that is there
//! has to belong to a document the inventory links, by its PDF or, where none
//! was built, by its XML. A package that satisfies only the first can hold
//! documents nobody can reach from it, and one that satisfies only the second
//! can promise documents it does not have.
//!
//! It reads the package rather than the build that produced it, so it is worth
//! running against a directory this program did not just write — which is what
//! the second call in [`super::build`] does, after the rename.

use super::manifest;
use super::naming::{dir_component, pdf_path, resolve};
use super::{inventory, Placed, MANIFEST};
use crate::diagnostics::text;
use crate::error::{ArunaError, Result};
use crate::job::{Job, Phase};
use crate::parse::{group_label, group_runs, ManuscriptRecord};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// How deep a package may be: the root, and one directory per group.
///
/// Generous by one, so a legitimate package is never near the limit and a tree
/// that trips it is definitely not one.
pub(super) const MAX_DEPTH: u32 = 4;

/// The most an inventory may be. The real one is 6.5 MiB for 24 000
/// manuscripts; a file at this size is not an inventory this program wrote.
const MAX_INVENTORY: u64 = 256 * 1024 * 1024;

/// The most a manifest may be. The real one is 8.3 MiB; the same reasoning as
/// [`MAX_INVENTORY`], and the same defence against being pointed at a file this
/// program did not write.
pub(crate) const MAX_MANIFEST: u64 = 64 * 1024 * 1024;

/// Read the inventory, refusing one too large to be one.
///
/// `read_to_string` on a path from outside is an unbounded read, and the
/// validator is meant to be pointed at directories this program did not write.
pub(super) fn read_inventory(path: &Path) -> Result<String> {
    read_bounded(path, MAX_INVENTORY)
}

/// Read a text file no larger than `limit`, or say which file failed and why.
///
/// **Refusing is the point, and it used to truncate instead.** `take(limit)`
/// stops reading and returns what it has, so a file one byte over the cap came
/// back as its first `limit` bytes with nothing to say it was cut — and the
/// caller then validated a document that does not exist on disk. An inventory
/// truncated mid-`<a>` loses links it has, which is a validation failure with a
/// false explanation; a manifest truncated mid-JSON parses as fewer entries,
/// which is the same. Both doc comments here already promised a refusal.
///
/// `limit + 1` is the whole of the fix: read one byte past the cap, and having
/// got it is proof the file is over.
pub(super) fn read_bounded(path: &Path, limit: u64) -> Result<String> {
    use std::io::Read as _;

    let file = fs::File::open(path).map_err(ArunaError::io(path))?;
    let mut text = String::new();
    file.take(limit.saturating_add(1))
        .read_to_string(&mut text)
        .map_err(ArunaError::io(path))?;
    if text.len() as u64 > limit {
        return Err(ArunaError::ExportInvalid {
            root: path.to_path_buf(),
            count: 1,
            first: format!(text!(PackageFileTooLarge), path.display(), limit),
        });
    }
    Ok(text)
}

/// What a clean package contains, counted while checking it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Validation {
    /// The links of the inventory to a document's file, its PDF or its XML:
    /// one per document on a clean package, 23 936 on the corpus.
    pub document_links: usize,
}

/// Check `root` against the records and placements it was built from, and
/// against `pdfs`, what became of each placed document's PDF.
///
/// Every problem is collected before any is reported: a package with four
/// hundred broken links should say so once, not four hundred times, and the
/// first failure is rarely the informative one. Every PDF built is on disk,
/// the one link of its document in the inventory and named in the manifest;
/// no other PDF is anywhere.
pub fn validate(
    root: &Path,
    records: &[ManuscriptRecord],
    placed: &[Placed],
    pdfs: &[super::PdfState],
) -> Result<Validation> {
    validate_named(
        root,
        records,
        placed,
        pdfs,
        &crate::editions::inventory_name(root),
        Pass::Published,
    )
}

/// Прервать можно лишь проверку временной копии. После переименования
/// от результата полной проверки зависит, нужно ли возвращать старый пакет.
#[derive(Clone, Copy)]
pub(super) enum Pass<'a> {
    Staged(&'a Job<'a>),
    Published,
    Recovery,
}

impl Pass<'_> {
    fn checkpoint(self) -> Result<()> {
        if let Self::Staged(job) = self {
            job.check(Phase::Validating)?;
        }
        Ok(())
    }
}

pub(super) fn validate_named(
    root: &Path,
    records: &[ManuscriptRecord],
    placed: &[Placed],
    pdfs: &[super::PdfState],
    inventory: &str,
    pass: Pass<'_>,
) -> Result<Validation> {
    let groups = group_runs(records).map(|run| PathBuf::from(dir_component(group_label(&run[0]))));
    validate_layout(root, placed, pdfs, inventory, groups, pass)
}

pub(super) fn validate_layout(
    root: &Path,
    placed: &[Placed],
    pdfs: &[super::PdfState],
    inventory: &str,
    groups: impl Iterator<Item = PathBuf>,
    pass: Pass<'_>,
) -> Result<Validation> {
    pass.checkpoint()?;
    let expected_pdfs: HashSet<PathBuf> = pdfs
        .iter()
        .filter_map(|s| s.built().map(Path::to_path_buf))
        .collect();
    let inventory_path = root.join(inventory);
    let html = read_inventory(&inventory_path)?;

    let mut errors: Vec<String> = Vec::new();
    let mut counts = Validation::default();
    // The inventory must link every placed document once, at its file…
    check_links(&html, root, placed, pdfs, &mut counts, &mut errors, pass)?;

    // …and the filesystem must hold exactly what was placed: the XML of every
    // document, linked or not, and the PDF of those that have one.
    let expected: HashSet<PathBuf> = placed.iter().map(|p| p.relative.clone()).collect();
    let mut on_disk: HashSet<PathBuf> = HashSet::new();
    let mut at_the_root: HashSet<String> = HashSet::new();
    let mut pdfs_on_disk: HashSet<PathBuf> = HashSet::new();
    walk(
        root,
        root,
        MAX_DEPTH,
        &mut Found {
            pass,
            inventory,
            files: &mut on_disk,
            pdfs: &mut pdfs_on_disk,
            at_the_root: &mut at_the_root,
        },
        &mut errors,
    )?;
    pass.checkpoint()?;
    let pdfs_against_disk = against_disk(&expected_pdfs, &pdfs_on_disk);
    for missing in &pdfs_against_disk.missing {
        errors.push(format!(text!(MissingPdf), missing.display()));
    }
    for stray in &pdfs_against_disk.orphans {
        errors.push(format!(text!(OrphanPdf), stray.display()));
    }
    pdfs_against_disk.twins_into(&mut errors, true);

    // Четыре корневых файла обязаны быть на месте. Обход их только терпел –
    // «это не сирота», – а требования не предъявлял никто: опись спрашивалась
    // чтением, манифест – сверкой, а шрифт и текст его условий не спрашивались
    // вовсе. Читается уже опубликованное дерево, и прежняя копия читателя
    // снимается после этой проверки, так что пропущенный файл значил бы пакет
    // без шрифта под готовым именем и нечем вернуть прежний.
    for required in super::root_files(inventory) {
        if !at_the_root.contains(required) {
            errors.push(format!(text!(PackageMissingFile), required));
        }
    }
    let documents_against_disk = against_disk(&expected, &on_disk);
    for orphan in &documents_against_disk.orphans {
        errors.push(format!(text!(OrphanFile), orphan.display()));
    }
    for absent in &documents_against_disk.missing {
        errors.push(format!(text!(MissingDocument), absent.display()));
    }
    documents_against_disk.twins_into(&mut errors, false);
    // The XML of a document with a PDF is linked from nowhere, so no link
    // opens it, and the pairing above forgives the disk its Unicode form. On a
    // disk that tells the forms apart – Linux – the file under another form
    // would pass both; it is asked to open by its name here, as the link of a
    // document without a PDF is asked in [`check_links`].
    let reported: HashSet<&PathBuf> = documents_against_disk
        .missing
        .iter()
        .chain(documents_against_disk.twins_placed.iter().map(|(a, _)| a))
        .collect();
    for (place, state) in placed.iter().zip(pdfs) {
        pass.checkpoint()?;
        if state.built().is_some()
            && !reported.contains(&place.relative)
            && !root.join(&place.relative).is_file()
        {
            errors.push(format!(text!(UnopenableDocument), place.relative.display()));
        }
    }

    // The manifest describes the same package, and is checked against the same
    // model rather than against the inventory: two documents agreeing with each
    // other prove nothing if both were written from a model that was wrong.
    pass.checkpoint()?;
    check_manifest(root, placed, &expected, &expected_pdfs, &mut errors);
    pass.checkpoint()?;

    // Groups: one directory each, and each one there. Nothing links a folder any
    // more, so this is checked against the filesystem rather than against the
    // links — a group whose folder never appeared would otherwise be reported
    // only as its documents going missing one by one.
    for group in groups {
        pass.checkpoint()?;
        if !root.join(&group).is_dir() {
            errors.push(format!(text!(MissingGroupFolder), group.display()));
        }
    }

    if errors.is_empty() {
        Ok(counts)
    } else {
        Err(ArunaError::ExportInvalid {
            root: root.to_path_buf(),
            count: errors.len(),
            first: errors.into_iter().take(10).collect::<Vec<_>>().join("; "),
        })
    }
}

/// What placed and what the disk lists, once set against each other.
#[derive(Debug, Default, PartialEq, Eq)]
struct AgainstDisk {
    /// Placed, and on the disk under no spelling of its name.
    missing: Vec<PathBuf>,
    /// On the disk, and placed under no spelling of its name.
    orphans: Vec<PathBuf>,
    /// Two placed paths that differ only in Unicode form, and one file on the
    /// disk for both.
    twins_placed: Vec<(PathBuf, PathBuf)>,
    /// Two files on the disk whose names differ only in Unicode form.
    twins_on_disk: Vec<(PathBuf, PathBuf)>,
}

impl AgainstDisk {
    /// The two kinds of twin as errors, the placed ones named as documents or
    /// as PDFs. Separate keys keep the English noun out of the data captured
    /// by the console's Russian translation.
    fn twins_into(&self, errors: &mut Vec<String>, pdfs: bool) {
        for (a, b) in &self.twins_placed {
            let (a, b) = (a.display(), b.display());
            errors.push(if pdfs {
                format!(text!(PdfUnicodeTwins), a, b)
            } else {
                format!(text!(DocumentUnicodeTwins), a, b)
            });
        }
        for (a, b) in &self.twins_on_disk {
            errors.push(format!(text!(DiskUnicodeTwins), a.display(), b.display()));
        }
    }
}

/// Set the paths placed against the names the walk found: byte for byte
/// first, and in NFC for what that leaves, one to one.
///
/// **The disk may hand a name back in another Unicode form than it was
/// written in.** HFS+ stores every name decomposed, so the walk reads
/// `Mu◌̈nchen 3.xml` where the export wrote `München 3.xml`; compared byte for
/// byte, the twelve documents of the corpus whose sigla are composed were
/// reported missing and their files orphans – 24 errors on a whole package,
/// and the build refused (task hfs-validate-1, 04.10.2026). APFS keeps the form
/// it was given, which is why this was never seen on the build machine.
///
/// Only this pairing is form-blind, and only for names left without a pair by
/// bytes. What is held strictly stays strict: the inventory's links and the
/// manifest's entries are set against the placed paths byte for byte above and
/// in [`check_manifest`], since both are written here from one model; and a
/// document still has to open through the filesystem by its name (`is_file` on
/// its link in [`check_links`], and on the XML of a document with a PDF in
/// [`validate`]), so on a disk that does tell the forms apart – Linux – a
/// document written under another form is still refused.
///
/// Nothing may merge on the way. Two placed paths that differ only in form
/// over one file, or two files of one name in two forms, are reported as
/// such: one to one, or an error. On Linux the first are two real files and
/// pair byte for byte, as [`super::place`] allows there.
///
/// NFC is computed only when bytes leave something unpaired, which on a clean
/// package on APFS is never.
fn against_disk(expected: &HashSet<PathBuf>, on_disk: &HashSet<PathBuf>) -> AgainstDisk {
    use std::collections::BTreeMap;
    use unicode_normalization::UnicodeNormalization as _;

    let mut found = AgainstDisk::default();
    let placed_left: Vec<&PathBuf> = expected.difference(on_disk).collect();
    let disk_left: Vec<&PathBuf> = on_disk.difference(expected).collect();
    if placed_left.is_empty() && disk_left.is_empty() {
        return found;
    }

    let key = |path: &Path| path.to_string_lossy().nfc().collect::<String>();
    let by_key = |paths: &mut dyn Iterator<Item = &PathBuf>| {
        let mut map: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for path in paths {
            map.entry(key(path)).or_default().push(path.clone());
        }
        for list in map.values_mut() {
            list.sort();
        }
        map
    };
    // Every name on each side by its key, paired or not – what makes a
    // leftover a twin rather than simply absent or extra. Built once: asked
    // per leftover, a package of a thousand orphans would have normalised the
    // whole corpus a thousand times.
    let all_placed = by_key(&mut expected.iter());
    let all_disk = by_key(&mut on_disk.iter());
    let twin_of = |all: &BTreeMap<String, Vec<PathBuf>>, one: &Path, of: &str| {
        all.get(of)
            .and_then(|names| names.iter().find(|other| other.as_path() != one))
            .cloned()
    };
    let mut disk_left = by_key(&mut disk_left.into_iter());

    for (of, placed) in by_key(&mut placed_left.into_iter()) {
        let disk = disk_left.remove(&of).unwrap_or_default();
        // The one case this is for: one name, spelled by the disk in another
        // form.
        if placed.len() == 1 && disk.len() == 1 {
            continue;
        }
        // A twin only where the disk holds a file of this name at all; two
        // placed names with nothing behind either are simply missing.
        let on_the_disk = all_disk.contains_key(&of);
        for path in placed {
            match twin_of(&all_placed, &path, &of).filter(|_| on_the_disk) {
                Some(twin) => found.twins_placed.push((path, twin)),
                None => found.missing.push(path),
            }
        }
        for path in disk {
            match twin_of(&all_disk, &path, &of) {
                Some(twin) => found.twins_on_disk.push((path, twin)),
                None => found.orphans.push(path),
            }
        }
    }
    for (of, disk) in disk_left {
        for path in disk {
            match twin_of(&all_disk, &path, &of) {
                Some(twin) => found.twins_on_disk.push((path, twin)),
                None => found.orphans.push(path),
            }
        }
    }
    found
}

/// Hold every link of the inventory to the document whose row it sits in.
///
/// One link per document, on its name (owner's decision of 2026-10-19): at
/// its PDF when the PDF was built, at its XML when it was refused, and at a
/// file of the package that is there. The rows come in the order of
/// `placed`, which is the order the inventory is rendered in, and `pdfs` is
/// parallel to both. Each link is counted as a document link once it names a
/// document's kind of file.
///
/// The first section of [`validate`], taken out whole: what it reports still
/// comes first among the errors.
fn check_links(
    html: &str,
    root: &Path,
    placed: &[Placed],
    pdfs: &[super::PdfState],
    counts: &mut Validation,
    errors: &mut Vec<String>,
    pass: Pass<'_>,
) -> Result<()> {
    pass.checkpoint()?;
    let (outside, rows) = inventory::links_by_row(html);
    pass.checkpoint()?;
    for href in outside {
        errors.push(format!(text!(InventoryOutsideRows), href));
    }
    if rows.len() != placed.len() {
        errors.push(format!(
            text!(InventoryDocumentCount),
            rows.len(),
            placed.len()
        ));
    }
    // Whose file each name is, so that a link to the wrong one can say whose.
    let mut owner: HashMap<PathBuf, &Path> = HashMap::new();
    for place in placed {
        owner.insert(place.relative.clone(), &place.relative);
        owner.insert(pdf_path(&place.relative), &place.relative);
    }
    for ((links, place), state) in rows.iter().zip(placed).zip(pdfs) {
        pass.checkpoint()?;
        let document = place.relative.display();
        match links.len() {
            0 => errors.push(format!(text!(MissingInventoryLink), document)),
            1 => {}
            n => errors.push(format!(text!(MultipleInventoryLinks), document, n)),
        }
        let built = state.built();
        let pdf = built.map_or_else(|| pdf_path(&place.relative), Path::to_path_buf);
        for href in links {
            let Some(relative) = resolve(href) else {
                errors.push(format!(text!(LinkOutsidePackage), document, href));
                continue;
            };
            // A group heading carried a link to a page inside each CTH folder
            // until 2026-08-23; that page is no longer written and nothing may
            // link to one, so anything that is not a document's file is a
            // fault rather than another kind of link.
            if !(href.ends_with(".pdf") || href.ends_with(".xml")) {
                errors.push(format!(text!(LinkNotDocument), document, href));
                continue;
            }
            counts.document_links += 1;
            if relative == pdf && built.is_none() {
                errors.push(format!(text!(LinkToRefusedPdf), document, href));
            } else if relative == place.relative && built.is_some() {
                errors.push(format!(text!(LinkToXmlWithPdf), document, href));
            } else if relative != pdf && relative != place.relative {
                match owner.get(&relative) {
                    Some(other) => errors.push(format!(
                        text!(LinkToOtherDocument),
                        document,
                        other.display(),
                        href
                    )),
                    None => errors.push(format!(text!(LinkToUnownedFile), document, href)),
                }
            } else if !root.join(&relative).is_file() {
                errors.push(format!(text!(LinkMissingFile), document, href));
            }
        }
    }
    Ok(())
}

/// The manifest must name exactly the documents the package holds.
///
/// Read back from the file rather than from the string that was written, for
/// the same reason the inventory is: what a converter opens is the file.
fn check_manifest(
    root: &Path,
    placed: &[Placed],
    expected: &HashSet<PathBuf>,
    expected_pdfs: &HashSet<PathBuf>,
    errors: &mut Vec<String>,
) {
    let path = root.join(MANIFEST);
    let json = match read_bounded(&path, MAX_MANIFEST) {
        Ok(json) => json,
        Err(err) => {
            errors.push(format!(text!(UnreadableManifest), err));
            return;
        }
    };

    // Both directions for both names. Counting them and checking they are
    // distinct is not the same question: a manifest whose PDF names are all
    // wrong but all different passed that, which is the manifest agreeing with
    // itself rather than with the package.
    // `pdf` names the PDFs this build made – every one, and nothing else: a
    // document without one has no such string, whatever the reason.
    for (key, expected) in [("file", expected.clone()), ("pdf", expected_pdfs.clone())] {
        let named: HashSet<PathBuf> = manifest::values_of(&json, key)
            .into_iter()
            .map(PathBuf::from)
            .collect();
        for missing in expected.difference(&named) {
            errors.push(format!(text!(MissingManifestEntry), key, missing.display()));
        }
        for extra in named.difference(&expected) {
            errors.push(format!(text!(ExtraManifestEntry), key, extra.display()));
        }
        let documents = if key == "pdf" {
            expected.len()
        } else {
            placed.len()
        };
        if named.len() != documents {
            errors.push(format!(
                text!(ManifestNameCount),
                named.len(),
                key,
                documents
            ));
        }
    }

    // Every package carries PDFs: the manifest has its `pdfs` section, and
    // every document it names has a PDF entry – the path of one built, or why
    // one was refused.
    if !json.contains("\n  \"pdfs\": {\n") {
        errors.push(text!(MissingPdfsSection).to_string());
    }
    let refusals = manifest::values_of(&json, "refused").len();
    let without = placed.len().saturating_sub(expected_pdfs.len());
    if refusals != without {
        errors.push(format!(text!(PdfRefusalCount), refusals, without));
    }
}

/// Every `.xml` under `root`, relative to it; anything else is an error.
///
/// The package is meant to hold the inventory and normalised documents and
/// nothing else, so a stray file is reported rather than ignored — that is how
/// a leftover from an earlier build, or a `.DS_Store` the Finder dropped in,
/// gets noticed.
/// What a walk collects.
struct Found<'a> {
    inventory: &'a str,
    pass: Pass<'a>,
    files: &'a mut HashSet<PathBuf>,
    /// The PDFs beside the documents.
    pdfs: &'a mut HashSet<PathBuf>,
    at_the_root: &'a mut HashSet<String>,
}

fn walk(
    root: &Path,
    dir: &Path,
    depth: u32,
    found: &mut Found<'_>,
    errors: &mut Vec<String>,
) -> Result<()> {
    // A package is two levels deep and nothing else is allowed in it, so a tree
    // that keeps going is not one of ours. `is_dir` follows symbolic links, so
    // without a bound a link pointing at its own parent would recurse until the
    // stack ran out — which is a crash rather than a report.
    if depth == 0 {
        errors.push(format!(text!(PackageTooDeep), dir.display()));
        return Ok(());
    }
    let Ok(entries) = fs::read_dir(dir) else {
        errors.push(format!(text!(UnreadableDirectory), dir.display()));
        return Ok(());
    };
    let at_root = dir == root;
    for entry in entries.flatten() {
        found.pass.checkpoint()?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        // The inventory and the manifest are part of the package by contract, at
        // the root and nowhere else. Inside a CTH folder there is nothing but
        // XML: the `index.html` that used to open each folder is no longer
        // written, so one appearing here is either a leftover from an older
        // export or a regression, and both are worth failing on.
        let belongs = at_root && super::is_root_file(&name, found.inventory);
        // **`symlink_metadata`, not `is_dir`.** `is_dir` follows the link, so a
        // symlinked directory inside the package sent the walk out of the
        // package and validated whatever it pointed at as if the export had
        // written it. The export never creates a link, so anything the walk
        // meets is either a leftover or someone else's doing; either way it is
        // not a directory this validator descends into. `check_destination`
        // also checks the type of the entry itself before allowing replacement.
        //
        // The type comes from the directory entry, not from a second `lstat`:
        // `DirEntry::file_type` does not follow a link either, and on macOS it
        // is the `d_type` the listing already returned – std falls back to
        // `lstat` itself only when the filesystem leaves it unknown. Measured
        // 26.09.2026: 2.9–3.2 % fewer instructions over the package's 23 941 files.
        let kind = entry.file_type().ok();
        if matches!(found.pass, Pass::Recovery)
            && name == ".DS_Store"
            && kind.is_some_and(|t| t.is_file())
        {
            continue;
        }
        let is_link = kind.is_some_and(|t| t.is_symlink());
        if is_link {
            errors.push(format!(text!(PackageSymlink), path.display()));
        } else if kind.is_some_and(|t| t.is_dir()) {
            walk(root, &path, depth - 1, found, errors)?;
        } else if belongs {
            // Запомнить, а не просто стерпеть: «этот файл здесь уместен» и «этот
            // файл здесь есть» – разные утверждения, и второе спрашивается ниже
            // по собранному множеству. Отдельный обход ради него был бы вторым
            // ответом на вопрос, который этот обход уже задал.
            found.at_the_root.insert(name);
            continue;
        } else if name.ends_with(".pdf") && !at_root {
            if let Ok(relative) = path.strip_prefix(root) {
                found.pdfs.insert(relative.to_path_buf());
            }
        } else if !name.ends_with(".xml") {
            errors.push(format!(text!(UnexpectedPackageFile), path.display()));
        } else if let Ok(relative) = path.strip_prefix(root) {
            found.files.insert(relative.to_path_buf());
        }
    }
    Ok(())
}

/// Refuse to overwrite something that is not one of our own builds.
///
/// The destination is inside someone's Downloads folder, and a recursive delete
/// aimed at the wrong directory is not a mistake that can be taken back. A
/// package this exporter wrote is recognisable — an inventory of the right name
/// beside directories of CTH groups — and anything else is left alone with an
/// explanation.
pub(crate) fn check_destination(root: &Path) -> Result<()> {
    let refuse = |reason: String| {
        Err(ArunaError::ExportDestination {
            path: root.to_path_buf(),
            reason,
        })
    };
    let foreign = |name: &str| {
        refuse(format!(
            text!(DestinationForeignFile),
            format_args!("{name:?}")
        ))
    };

    // `symlink_metadata`, not `exists`: `exists` follows links, so it answers
    // about the target and says "nothing there" for a link that dangles. Either
    // answer is the wrong one to act on — what gets renamed over, and what a
    // recursive delete would walk into, is the link.
    let Some(meta) = super::target_metadata(root)? else {
        return Ok(());
    };
    if meta.file_type().is_symlink() {
        return refuse(text!(DestinationSymlink).to_string());
    }
    if !meta.is_dir() {
        return refuse(text!(DestinationFile).to_string());
    }

    let inventory = crate::editions::inventory_name(root);
    match super::target_metadata(&root.join(&inventory))? {
        Some(meta) if meta.is_file() => {}
        Some(meta) if meta.file_type().is_symlink() => return foreign(&inventory),
        _ => return refuse(format!(text!(DestinationMissingInventory), inventory)),
    }
    // The name the writer gives the group of documents the corpus files under
    // no CTH number: `dir_component` of the missing-value dash. Taken from the
    // writer's own rule rather than written out here, because that is what
    // decides it — and until this line existed the exporter refused to replace
    // a package it had written itself, naming that folder as something it did
    // not put there.
    let ungrouped = dir_component(crate::parse::MISSING);

    let entries = fs::read_dir(root).map_err(ArunaError::io(root))?;
    for entry in entries {
        let entry = entry.map_err(ArunaError::io(root))?;
        let name = entry.file_name().to_string_lossy().to_string();
        // A name only identifies a package entry if its type also matches.
        // Finder metadata is allowed as a regular file.
        let kind = entry
            .file_type()
            .map_err(|err| ArunaError::io(entry.path())(err))?;
        let ours = (kind.is_file()
            && (super::is_root_file(&name, &inventory) || name == ".DS_Store"))
            || (kind.is_dir() && (name.starts_with("CTH") || name == ungrouped));
        if !ours {
            return foreign(&name);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    // `PACKAGE` is imported here rather than at the top of the file on
    // purpose. The working code above joins `paths::OUTPUT_FILE_NAME`, the
    // one place the inventory is named; these tests spell the name the
    // other way — after the package — so that the two ways of saying it
    // are still compared by something, and by a test rather than by
    // coincidence.
    use crate::export::{
        place, render_package_inventory, tests_support::fragment, PdfState, PACKAGE,
    };
    use tempfile::tempdir;

    /// A package built by hand, so the validator can be shown things a real
    /// build would never produce.
    /// What became of each placed document's PDF: built, but for the indices
    /// in `refused`.
    fn states(placed: &[Placed], refused: &[usize]) -> Vec<PdfState> {
        placed
            .iter()
            .enumerate()
            .map(|(i, place)| {
                if refused.contains(&i) {
                    PdfState::Refused("the document model: a fixture".into())
                } else {
                    PdfState::Built(crate::export::naming::pdf_path(&place.relative))
                }
            })
            .collect()
    }

    /// Every PDF of [`package`]: each document has one.
    fn pdfs_of(placed: &[Placed]) -> Vec<PdfState> {
        states(placed, &[])
    }

    fn package(dir: &Path, fragments: &[crate::export::Fragment]) -> Vec<Placed> {
        package_refusing(dir, fragments, &[]).0
    }

    /// A package whose documents at `refused` got no PDF.
    fn package_refusing(
        dir: &Path,
        fragments: &[crate::export::Fragment],
        refused: &[usize],
    ) -> (Vec<Placed>, Vec<PdfState>) {
        let placed = place(fragments).expect("placed");
        let pdfs = states(&placed, refused);
        let records: Vec<ManuscriptRecord> = fragments.iter().map(|f| f.record.clone()).collect();
        write_documents(dir, &placed, &pdfs);
        write_root(dir, &records, &placed, &pdfs);
        (placed, pdfs)
    }

    /// The XML of every placed document and the PDF of those built.
    fn write_documents(dir: &Path, placed: &[Placed], pdfs: &[PdfState]) {
        for (place, state) in placed.iter().zip(pdfs) {
            let path = dir.join(&place.relative);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(
                &path,
                b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<AOxml/>",
            )
            .expect("write");
            if let Some(pdf) = state.built() {
                fs::write(dir.join(pdf), b"%PDF-1.7 fixture").expect("pdf");
            }
        }
    }

    /// The files at the root of a package: the inventory, the manifest, the
    /// font and the two texts of terms.
    fn write_root(dir: &Path, records: &[ManuscriptRecord], placed: &[Placed], pdfs: &[PdfState]) {
        fs::write(
            dir.join(format!("{PACKAGE}.html")),
            render_package_inventory(records, placed, "test", pdfs),
        )
        .expect("inventory");
        // The manifest is part of a package too, and the validator now says so.
        fs::write(
            dir.join(MANIFEST),
            manifest::render_manifest(
                records,
                placed,
                &manifest::Source {
                    label: "test",
                    archive_md5: "0",
                    not_manuscripts: &[],
                },
                &Default::default(),
                &Default::default(),
                &Default::default(),
                &[],
                pdfs,
            ),
        )
        .expect("manifest");
        // Шрифт и его условия – такие же корневые файлы пакета, как опись и
        // манифест, с 17.09.2026. Фикстура их не писала, и валидатор этого не
        // замечал; теперь пишет, и замечает.
        fs::write(
            dir.join(crate::fonts::PACKAGED_FONT),
            crate::fonts::PACKAGED_FONT_BYTES,
        )
        .expect("font");
        fs::write(
            dir.join(crate::fonts::PACKAGED_TERMS),
            crate::fonts::PACKAGED_TERMS_BYTES,
        )
        .expect("terms");
        fs::write(
            dir.join(crate::cth_titles::PACKAGED_TERMS),
            crate::cth_titles::PACKAGED_TERMS_BYTES,
        )
        .expect("CTH terms");
    }

    /// The inventory of the package at `dir`, rewritten by `edit`, which has
    /// to change it.
    fn rewrite_inventory(dir: &Path, edit: impl FnOnce(&str) -> String) {
        let path = dir.join(format!("{PACKAGE}.html"));
        let html = fs::read_to_string(&path).expect("read");
        let edited = edit(&html);
        assert_ne!(edited, html, "the inventory was not changed");
        fs::write(&path, edited).expect("write");
    }

    /// The anchor the inventory writes for `href` and `name`.
    fn anchor(href: &str, name: &str) -> String {
        format!("<a href=\"{href}\" target=\"_blank\" rel=\"noopener\">{name}</a>")
    }

    /// The link the inventory writes to `path`.
    fn link_to(path: &Path) -> String {
        crate::export::naming::href(path)
    }

    /// The error `validate` gives the package at `dir`, as text.
    fn refusal(
        dir: &Path,
        fragments: &[crate::export::Fragment],
        placed: &[Placed],
        pdfs: &[PdfState],
    ) -> String {
        let err = validate(dir, &records(fragments), placed, pdfs).expect_err("refused");
        format!("{err}")
    }

    fn sample() -> Vec<crate::export::Fragment> {
        vec![
            fragment("KBo 1.1", "CTH 5", "root/CTH 5_XML_HFR/a.xml"),
            fragment("Bo 2023/23", "CTH 5", "root/CTH 5_XML_HFR/b.xml"),
            fragment("KUB 2.1", "CTH 9", "root/CTH 9_XML_TLH/c.xml"),
        ]
    }

    fn records(fragments: &[crate::export::Fragment]) -> Vec<ManuscriptRecord> {
        fragments.iter().map(|f| f.record.clone()).collect()
    }

    /// **Ссылка на каталог не уводит проверку из пакета.**
    ///
    /// `is_dir` идет за ссылкой, и подложенная в пакет ссылка на чужой каталог
    /// заставляла валидатор читать то, чего экспорт не писал, и судить об этом
    /// как о своем. Экспорт ссылок не создает вовсе, поэтому встреченная –
    /// либо чужая работа, либо остаток, и в обоих случаях это повод отказать,
    /// а не повод пойти по ней.
    #[test]
    fn a_symlinked_directory_in_the_package_is_refused_rather_than_followed() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path().join(PACKAGE);
        let outside = dir.path().join("elsewhere");
        fs::create_dir_all(root.join("CTH 5")).expect("mkdir");
        fs::create_dir_all(&outside).expect("mkdir");
        fs::write(outside.join("stranger.xml"), b"<x/>").expect("write");
        std::os::unix::fs::symlink(&outside, root.join("CTH 6")).expect("symlink");

        let mut files = std::collections::HashSet::new();
        let mut at_the_root = std::collections::HashSet::new();
        let mut errors = Vec::new();
        walk(
            &root,
            &root,
            MAX_DEPTH,
            &mut Found {
                pass: Pass::Published,
                inventory: crate::paths::OUTPUT_FILE_NAME,
                files: &mut files,
                pdfs: &mut Default::default(),
                at_the_root: &mut at_the_root,
            },
            &mut errors,
        )
        .expect("обход опубликованной копии");

        assert!(
            errors.iter().any(|e| e.contains("symbolic link")),
            "ссылка не названа: {errors:?}"
        );
        assert!(
            !files
                .iter()
                .any(|f| f.to_string_lossy().contains("stranger")),
            "проверка ушла по ссылке наружу пакета: {files:?}"
        );
    }

    /// **Ссылка на файл – тоже отказ, а не документ.** С 26.09.2026 тип берется
    /// из записи каталога (`DirEntry::file_type`, на macOS – `d_type`), а не
    /// отдельным `lstat`; ссылка при этом остается ссылкой и за собой не ведет.
    /// Ссылка-каталог проверена тестом выше, этот держит ссылку-файл с именем
    /// документа – ту, что прошла бы как XML, если бы тип брался по цели.
    #[test]
    fn a_symlinked_file_in_the_package_is_refused_rather_than_read_as_a_document() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path().join(PACKAGE);
        fs::create_dir_all(root.join("CTH 5")).expect("mkdir");
        let outside = dir.path().join("stranger.xml");
        fs::write(&outside, b"<x/>").expect("write");
        std::os::unix::fs::symlink(&outside, root.join("CTH 5").join("KBo 1.1.xml"))
            .expect("symlink");

        let mut files = std::collections::HashSet::new();
        let mut at_the_root = std::collections::HashSet::new();
        let mut errors = Vec::new();
        walk(
            &root,
            &root,
            MAX_DEPTH,
            &mut Found {
                pass: Pass::Published,
                inventory: crate::paths::OUTPUT_FILE_NAME,
                files: &mut files,
                pdfs: &mut Default::default(),
                at_the_root: &mut at_the_root,
            },
            &mut errors,
        )
        .expect("обход опубликованной копии");

        assert!(
            errors.iter().any(|e| e.contains("symbolic link")),
            "ссылка на файл не названа: {errors:?}"
        );
        assert!(files.is_empty(), "ссылка засчитана документом: {files:?}");
    }

    #[test]
    fn a_package_that_matches_its_model_passes() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let placed = package(dir.path(), &fragments);

        let counts =
            validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed)).expect("valid");
        assert_eq!(counts.document_links, 3);
    }

    /// **One link per document, by what became of its PDF** (owner's decision
    /// of 2026-10-19): built, refused, built – the PDF, the XML, the PDF – and
    /// the count is one per document, whichever file it names.
    #[test]
    fn a_package_whose_pdfs_are_mixed_passes_with_one_link_per_document() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[1]);

        let counts = validate(dir.path(), &records(&fragments), &placed, &pdfs).expect("valid");
        assert_eq!(counts.document_links, placed.len());
        let html = fs::read_to_string(dir.path().join(format!("{PACKAGE}.html"))).expect("read");
        let (outside, rows) = inventory::links_by_row(&html);
        assert!(outside.is_empty(), "{outside:?}");
        let wanted = [
            link_to(&pdf_path(&placed[0].relative)),
            link_to(&placed[1].relative),
            link_to(&pdf_path(&placed[2].relative)),
        ];
        assert_eq!(
            rows,
            wanted.iter().map(|h| vec![h.as_str()]).collect::<Vec<_>>()
        );
    }

    /// A document whose row has no link, with every file in its place.
    #[test]
    fn a_document_without_a_link_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[]);
        let own = anchor(&link_to(&pdf_path(&placed[0].relative)), "KBo 1.1");
        rewrite_inventory(dir.path(), |html| html.replacen(&own, "KBo 1.1", 1));

        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains("CTH 5/KBo 1.1.xml has no link in the inventory"),
            "{text}"
        );
    }

    /// Two links in one row, the PDF and the XML of the same document.
    #[test]
    fn a_document_with_two_links_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[]);
        let own = anchor(&link_to(&pdf_path(&placed[0].relative)), "KBo 1.1");
        let both = format!("{own} {}", anchor(&link_to(&placed[0].relative), "XML"));
        rewrite_inventory(dir.path(), |html| html.replacen(&own, &both, 1));

        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains("CTH 5/KBo 1.1.xml has 2 links in the inventory"),
            "{text}"
        );
    }

    /// A document with a PDF linked at its XML: the file is there, and it is
    /// the wrong one.
    #[test]
    fn a_document_with_a_pdf_linked_at_its_xml_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[]);
        let pdf = link_to(&pdf_path(&placed[0].relative));
        let xml = link_to(&placed[0].relative);
        rewrite_inventory(dir.path(), |html| html.replacen(&pdf, &xml, 1));

        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains(&format!(
                "CTH 5/KBo 1.1.xml links its XML, and its PDF was built: {xml}"
            )),
            "{text}"
        );
    }

    /// A document whose PDF was refused, linked at a PDF.
    #[test]
    fn a_document_with_a_refused_pdf_linked_at_a_pdf_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[1]);
        let xml = link_to(&placed[1].relative);
        let pdf = link_to(&pdf_path(&placed[1].relative));
        rewrite_inventory(dir.path(), |html| html.replacen(&xml, &pdf, 1));

        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains(&format!(
                "{} links a PDF, and its PDF was refused: {pdf}",
                placed[1].relative.display()
            )),
            "{text}"
        );
    }

    /// A document linked at the PDF of another: its own PDF is there and
    /// unlinked, the other's is linked twice, and the row says whose file it
    /// names.
    #[test]
    fn a_document_linked_at_the_file_of_another_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[]);
        let own = link_to(&pdf_path(&placed[0].relative));
        let other = link_to(&pdf_path(&placed[1].relative));
        rewrite_inventory(dir.path(), |html| html.replacen(&own, &other, 1));

        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains(&format!(
                "CTH 5/KBo 1.1.xml links a file of {}: {other}",
                placed[1].relative.display()
            )),
            "{text}"
        );
    }

    /// The public error still carries the root, full count and joined English
    /// reasons. Link errors precede disk errors, independently of translation.
    #[test]
    fn validation_keeps_the_error_fields_wording_and_order() {
        use std::error::Error as _;

        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[]);
        let own = link_to(&pdf_path(&placed[0].relative));
        rewrite_inventory(dir.path(), |html| {
            html.replacen(&own, "./CTH%205/nobody.pdf", 1)
        });
        fs::remove_file(dir.path().join(crate::fonts::PACKAGED_FONT)).expect("remove font");

        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs)
            .expect_err("invalid package");
        let expected = "CTH 5/KBo 1.1.xml links a file of no document: ./CTH%205/nobody.pdf; the package is missing UllikummiA.ttf";
        let ArunaError::ExportInvalid { root, count, first } = &err else {
            panic!("wrong public variant: {err:?}");
        };
        assert_eq!(root, dir.path());
        assert_eq!(*count, 2);
        assert_eq!(first, expected);
        assert_eq!(
            err.to_string(),
            format!(
                "{} failed validation with 2 problem(s): {expected}",
                dir.path().display()
            )
        );
        assert!(err.source().is_none());
    }

    /// A link at a name of no document of the package, and a row missing:
    /// the table is held to the placement row by row, and a link before the
    /// first row belongs to none.
    #[test]
    fn a_link_to_no_document_a_link_outside_the_rows_and_a_missing_row_fail() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[]);
        let own = link_to(&pdf_path(&placed[2].relative));
        rewrite_inventory(dir.path(), |html| {
            html.replacen(&own, "./CTH%209/KUB%202.9.pdf", 1)
        });
        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains("CTH 9/KUB 2.1.xml links a file of no document: ./CTH%209/KUB%202.9.pdf"),
            "{text}"
        );

        let dir = tempdir().expect("tempdir");
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[]);
        rewrite_inventory(dir.path(), |html| {
            let last = html.rfind("<tr>").expect("a row");
            let end = last + html[last..].find("</tr>").expect("closed") + "</tr>".len();
            let stray = anchor("./CTH%205/KBo%201.1.pdf", "KBo 1.1");
            format!("{}{}", &html[..last], &html[end..]).replacen(
                "<body",
                &format!("{stray}<body"),
                1,
            )
        });
        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains(
                "the inventory links something outside its rows: ./CTH%205/KBo%201.1.pdf"
            ),
            "{text}"
        );
        assert!(
            text.contains("the inventory lists 2 documents, and 3 were placed"),
            "{text}"
        );
    }

    /// `CTH 470/München 3.xml` with the `ü` composed, as the corpus spells it.
    const NFC_PATH: &str = "CTH 470/M\u{fc}nchen 3.xml";
    /// The same name as HFS+ lists it: `u` and a combining diaeresis.
    const NFD_PATH: &str = "CTH 470/Mu\u{308}nchen 3.xml";

    fn paths(list: &[&str]) -> HashSet<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    /// **Сборка на HFS+ не дает ложных ошибок** (задание hfs-validate-1,
    /// 04.10.2026). HFS+ хранит имя в NFD, что бы в него ни записали, и обход
    /// получает назад `Mu◌̈nchen 3.xml` на месте записанного `München 3.xml`.
    /// Сравнение байт в байт объявляло такой документ потерянным, а имя на
    /// диске сиротой: 24 ошибки на корпусе, 12 NFC-шифров, и сборка
    /// отказывала при целом пакете.
    #[test]
    fn a_listing_in_nfd_matches_the_paths_placed_in_nfc() {
        let found = against_disk(
            &paths(&[NFC_PATH, "CTH 5/KBo 1.1.xml"]),
            &paths(&[NFD_PATH, "CTH 5/KBo 1.1.xml"]),
        );
        assert_eq!(found, AgainstDisk::default());
    }

    /// Отличие формы не прощает отсутствия: файла нет ни в какой форме.
    #[test]
    fn a_document_absent_in_every_form_is_still_missing() {
        let found = against_disk(
            &paths(&[NFC_PATH, "CTH 5/KBo 1.1.xml"]),
            &paths(&[NFD_PATH]),
        );
        assert_eq!(found.missing, vec![PathBuf::from("CTH 5/KBo 1.1.xml")]);
        assert!(found.orphans.is_empty(), "{found:?}");
    }

    /// Другое имя – не другая форма: `Munchen` без знака не `München`.
    #[test]
    fn a_name_that_differs_in_more_than_form_is_still_an_orphan() {
        let found = against_disk(&paths(&[NFC_PATH]), &paths(&["CTH 470/Munchen 3.xml"]));
        assert_eq!(found.missing, vec![PathBuf::from(NFC_PATH)]);
        assert_eq!(found.orphans, vec![PathBuf::from("CTH 470/Munchen 3.xml")]);
    }

    /// Два размещенных пути, различающихся только формой, при одном файле на
    /// диске – коллизия, а не молчаливое слияние: один документ из двух
    /// пропал бы, и ни одно сравнение «по форме» не должно этого скрыть.
    #[test]
    fn two_placed_paths_that_differ_only_in_form_over_one_file_are_a_collision() {
        let found = against_disk(&paths(&[NFC_PATH, NFD_PATH]), &paths(&[NFD_PATH]));
        assert_eq!(
            found.twins_placed,
            vec![(PathBuf::from(NFC_PATH), PathBuf::from(NFD_PATH))]
        );
        let mut errors = Vec::new();
        found.twins_into(&mut errors, false);
        assert!(
            errors
                .iter()
                .any(|e| e.contains("differ only in Unicode form")),
            "{errors:?}"
        );
    }

    /// Два файла на диске, различающиеся только формой, при одном размещенном
    /// пути – ошибка: второй экспорт не писал.
    #[test]
    fn two_files_on_the_disk_that_differ_only_in_form_are_an_error() {
        let found = against_disk(&paths(&[NFC_PATH]), &paths(&[NFC_PATH, NFD_PATH]));
        assert_eq!(
            found.twins_on_disk,
            vec![(PathBuf::from(NFD_PATH), PathBuf::from(NFC_PATH))]
        );
        assert!(
            found.missing.is_empty() && found.orphans.is_empty(),
            "{found:?}"
        );
        let mut errors = Vec::new();
        found.twins_into(&mut errors, false);
        assert_eq!(
            errors,
            vec![format!(
                "two files on the disk differ only in Unicode form: {NFD_PATH} and {NFC_PATH}"
            )]
        );
    }

    /// `ệ` пишется тремя способами: составной U+1EC7, `e` с U+0323 и U+0302,
    /// и `ê` с U+0323 – все три сводятся к одному NFC.
    const DOT_NFC: &str = "CTH 1/K\u{1ec7} 1.xml";
    const DOT_NFD: &str = "CTH 1/Ke\u{323}\u{302} 1.xml";
    const DOT_MIXED: &str = "CTH 1/K\u{ea}\u{323} 1.xml";

    /// Неоднозначность не разрешается догадкой: два размещенных пути одного
    /// ключа против одного имени на диске – оба называются близнецами, а
    /// имя на диске, которому пары не досталось, – сиротой. Для PDF фраза
    /// своя, целиком.
    #[test]
    fn two_placed_paths_against_one_name_of_a_third_form_are_not_paired_by_guess() {
        let found = against_disk(&paths(&[DOT_NFC, DOT_NFD]), &paths(&[DOT_MIXED]));
        assert_eq!(
            found.twins_placed,
            vec![
                (PathBuf::from(DOT_NFD), PathBuf::from(DOT_NFC)),
                (PathBuf::from(DOT_NFC), PathBuf::from(DOT_NFD)),
            ]
        );
        assert_eq!(found.orphans, vec![PathBuf::from(DOT_MIXED)]);
        assert!(found.missing.is_empty(), "{found:?}");
        let mut errors = Vec::new();
        found.twins_into(&mut errors, true);
        assert!(
            errors.iter().all(|e| e.starts_with("two PDFs differ only")),
            "{errors:?}"
        );
    }

    /// И в обратную сторону: один размещенный путь против двух имен на диске
    /// того же ключа – путь не найден, оба имени на диске – близнецы.
    #[test]
    fn one_placed_path_against_two_names_of_other_forms_is_not_paired_by_guess() {
        let found = against_disk(&paths(&[DOT_NFC]), &paths(&[DOT_NFD, DOT_MIXED]));
        assert_eq!(found.missing, vec![PathBuf::from(DOT_NFC)]);
        assert_eq!(found.twins_on_disk.len(), 2, "{found:?}");
        assert!(
            found.orphans.is_empty() && found.twins_placed.is_empty(),
            "{found:?}"
        );
    }

    /// Целый пакет, документ которого лежит на диске под NFD-именем, – то,
    /// что обход видит на HFS+. На APFS имя NFC открывает тот же файл, и
    /// пакет цел; на Linux это два разных имени, и ссылка описи ведет в
    /// пустоту – отказ, как и был.
    #[test]
    fn a_package_whose_document_the_disk_lists_in_nfd_passes_where_the_name_opens_it() {
        let dir = tempdir().expect("tempdir");
        let fragments = vec![
            fragment("M\u{fc}nchen 3", "CTH 470", "root/CTH 470_XML_TLH/a.xml"),
            fragment("KBo 1.1", "CTH 5", "root/CTH 5_XML_HFR/b.xml"),
        ];
        let placed = package(dir.path(), &fragments);
        assert_eq!(placed[0].relative, PathBuf::from(NFC_PATH));
        let body = fs::read(dir.path().join(NFC_PATH)).expect("read");
        fs::remove_file(dir.path().join(NFC_PATH)).expect("remove");
        fs::write(dir.path().join(NFD_PATH), body).expect("write");

        let checked = validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed));
        if cfg!(target_os = "macos") {
            let counts = checked.expect("the disk's spelling of a placed name is that name");
            assert_eq!(counts.document_links, 2);
        } else {
            // Its PDF is what the inventory links, so it is the document's
            // own name that is asked to open.
            let err = checked.expect_err("a document under a name the disk does not have");
            assert!(
                format!("{err}").contains(&format!(
                    "expected document does not open by its name: {NFC_PATH}"
                )),
                "{err}"
            );
        }
    }

    /// Опись и манифест – наши артефакты, форма у них одна, и сверяются они с
    /// моделью строго: строка манифеста в другой форме – ошибка.
    #[test]
    fn the_manifest_is_held_to_the_placed_form_byte_for_byte() {
        let dir = tempdir().expect("tempdir");
        let fragments = vec![fragment(
            "M\u{fc}nchen 3",
            "CTH 470",
            "root/CTH 470_XML_TLH/a.xml",
        )];
        let placed = package(dir.path(), &fragments);
        let path = dir.path().join(MANIFEST);
        let json = fs::read_to_string(&path).expect("read");
        let turned = json.replace(NFC_PATH, NFD_PATH);
        assert_ne!(turned, json, "the entry was not turned");
        fs::write(&path, turned).expect("write");

        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed))
            .expect_err("refused");
        assert!(format!("{err}").contains("manifest"), "{err}");
    }

    /// И ссылка описи в другой форме – ошибка, хотя на APFS она открывает тот
    /// же файл: опись обязана называть размещенный путь его байтами.
    #[test]
    fn an_inventory_link_is_held_to_the_placed_form_byte_for_byte() {
        let dir = tempdir().expect("tempdir");
        let fragments = vec![fragment(
            "M\u{fc}nchen 3",
            "CTH 470",
            "root/CTH 470_XML_TLH/a.xml",
        )];
        let placed = package(dir.path(), &fragments);
        let path = dir.path().join(format!("{PACKAGE}.html"));
        let html = fs::read_to_string(&path).expect("read");
        let turned = html.replace("M%C3%BCnchen", "Mu%CC%88nchen");
        assert_ne!(turned, html, "the link was not turned");
        fs::write(&path, turned).expect("write");

        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed))
            .expect_err("refused");
        let text = format!("{err}");
        // Was: «not linked» or «points at nothing», by the order of the checks.
        // Now the turned link names no document's file on either system.
        assert!(text.contains("links a file of no document"), "{text}");
    }

    /// Прочитанное заново дерево должно нести все четыре корневых файла.
    ///
    /// Обход их только терпел: `is_root_file` отвечал «это не сирота», и
    /// отсутствие шрифта или текста его условий проходило молча. А читает
    /// валидатор уже опубликованное дерево, и **после** него снимается прежняя
    /// копия читателя: пакет без шрифта объявлялся готовым, страница не могла
    /// нарисовать `U+100000`, условия шрифта не ехали никуда, и вернуть
    /// прежнюю копию было уже нечем.
    #[test]
    fn a_package_missing_a_root_file_is_refused_rather_than_read_as_whole() {
        for missing in [
            crate::fonts::PACKAGED_FONT,
            crate::fonts::PACKAGED_TERMS,
            crate::cth_titles::PACKAGED_TERMS,
        ] {
            let dir = tempdir().unwrap();
            let root = dir.path();
            let fragments = sample();
            let records: Vec<ManuscriptRecord> =
                fragments.iter().map(|f| f.record.clone()).collect();
            let placed = package(root, &fragments);

            fs::remove_file(root.join(missing)).expect("remove");

            let refused = validate(root, &records, &placed, &pdfs_of(&placed));
            assert!(
                refused.is_err(),
                "a package without {missing} was read back as whole"
            );
        }
    }

    /// The failure this whole check exists for: the inventory promises a
    /// document that is not there. Its link is its PDF, so the PDF is what is
    /// taken away, and for a document without a PDF, the XML.
    #[test]
    fn a_link_with_no_file_behind_it_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[1]);
        let pdf = pdf_path(&placed[0].relative);
        fs::remove_file(dir.path().join(&pdf)).expect("remove");

        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains(&format!(
                "the link of CTH 5/KBo 1.1.xml points at nothing: {}",
                link_to(&pdf)
            )),
            "{text}"
        );
        assert!(
            text.contains(&format!("PDF built but not on disk: {}", pdf.display())),
            "{text}"
        );

        let dir = tempdir().expect("tempdir");
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[1]);
        fs::remove_file(dir.path().join(&placed[1].relative)).expect("remove");
        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains(&format!(
                "the link of {} points at nothing: {}",
                placed[1].relative.display(),
                link_to(&placed[1].relative)
            )),
            "{text}"
        );
    }

    /// The XML of a document with a PDF is linked from nowhere, and is still
    /// required: the package holds the XML of every document.
    #[test]
    fn the_xml_of_a_document_with_a_pdf_is_required_though_nothing_links_it() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[]);
        fs::remove_file(dir.path().join(&placed[0].relative)).expect("remove");

        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains("expected document missing: CTH 5/KBo 1.1.xml"),
            "{text}"
        );
        assert!(!text.contains("link"), "its link is whole: {text}");
    }

    /// A PDF on the disk that no document built: refused, as it always was.
    #[test]
    fn a_pdf_of_no_document_on_the_disk_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[1]);
        // The PDF the refused document would have had.
        let stray = pdf_path(&placed[1].relative);
        fs::write(dir.path().join(&stray), b"%PDF-1.7 stray").expect("write");

        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        assert!(
            text.contains(&format!(
                "PDF on disk that no document built: {}",
                stray.display()
            )),
            "{text}"
        );
    }

    /// **Two PDFs that differ only in Unicode form over one file** are the
    /// refusal they always were, now that each is its document's link.
    /// Placed by hand: [`place`] does not place the pair where the disk
    /// would merge it.
    #[test]
    fn two_pdfs_that_differ_only_in_form_over_one_file_are_refused_on_their_links() {
        let dir = tempdir().expect("tempdir");
        let fragments = vec![
            fragment("M\u{fc}nchen 3", "CTH 470", "root/CTH 470_XML_TLH/a.xml"),
            fragment("Mu\u{308}nchen 3", "CTH 470", "root/CTH 470_XML_TLH/b.xml"),
        ];
        let placed: Vec<Placed> = [NFC_PATH, NFD_PATH]
            .into_iter()
            .map(|path| Placed {
                relative: PathBuf::from(path),
                label: Path::new(path)
                    .file_stem()
                    .expect("a stem")
                    .to_string_lossy()
                    .into_owned(),
            })
            .collect();
        let pdfs = pdfs_of(&placed);
        // One file for both, as a disk that merges the forms would hold.
        write_documents(dir.path(), &placed[..1], &pdfs[..1]);
        write_root(dir.path(), &records(&fragments), &placed, &pdfs);
        let html = fs::read_to_string(dir.path().join(format!("{PACKAGE}.html"))).expect("read");
        let (_, rows) = inventory::links_by_row(&html);
        assert!(
            rows.iter()
                .all(|links| links.len() == 1 && links[0].ends_with(".pdf")),
            "{rows:?}"
        );

        let text = refusal(dir.path(), &fragments, &placed, &pdfs);
        let (nfc, nfd) = (pdf_path(Path::new(NFC_PATH)), pdf_path(Path::new(NFD_PATH)));
        assert!(
            text.contains(&format!(
                "two PDFs differ only in Unicode form and the disk holds one file for both: {} and {}",
                nfc.display(),
                nfd.display()
            )) || text.contains(&format!(
                "two PDFs differ only in Unicode form and the disk holds one file for both: {} and {}",
                nfd.display(),
                nfc.display()
            )),
            "{text}"
        );
    }

    /// The other direction: a document nobody can reach from the inventory.
    #[test]
    fn a_file_no_link_reaches_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let placed = package(dir.path(), &fragments);
        fs::write(dir.path().join("CTH 5").join("stowaway.xml"), b"<a/>").expect("write");

        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed))
            .expect_err("must fail");
        assert!(format!("{err}").contains("orphan"), "{err}");
    }

    #[test]
    fn a_file_that_is_not_a_document_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let placed = package(dir.path(), &fragments);
        fs::write(dir.path().join("CTH 5").join("notes.txt"), b"scratch").expect("write");

        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed))
            .expect_err("must fail");
        assert!(format!("{err}").contains("unexpected file"), "{err}");
    }

    #[test]
    fn a_package_without_a_manifest_is_not_a_package() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let placed = package(dir.path(), &fragments);
        fs::remove_file(dir.path().join(MANIFEST)).expect("remove");

        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed))
            .expect_err("refused");
        assert!(format!("{err}").contains("manifest"), "{err}");
    }

    #[test]
    fn a_manifest_that_describes_a_different_package_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let placed = package(dir.path(), &fragments);

        // The one failure the inventory cannot catch: the manifest promising a
        // document nobody placed, and omitting one that is there.
        let path = dir.path().join(MANIFEST);
        let json = fs::read_to_string(&path).expect("read");
        let first = placed[0].relative.to_string_lossy().to_string();
        fs::write(&path, json.replace(&first, "CTH 5/invented.xml")).expect("write");

        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed))
            .expect_err("refused");
        let text = format!("{err}");
        assert!(text.contains("invented.xml"), "{text}");
        assert!(text.contains(&first), "{text}");
    }

    /// A document whose PDF was refused has no `pdf` path in the manifest:
    /// one that names a PDF the build did not make describes another package.
    #[test]
    fn a_manifest_naming_a_pdf_the_build_did_not_make_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[0]);
        validate(dir.path(), &records(&fragments), &placed, &pdfs).expect("the fixture is whole");

        let path = dir.path().join(MANIFEST);
        let json = fs::read_to_string(&path).expect("read");
        let pdf = crate::export::naming::pdf_path(&placed[0].relative)
            .to_string_lossy()
            .to_string();
        let file = placed[0].relative.to_string_lossy().to_string();
        let named = json.replacen(
            &format!("\"file\": \"{file}\","),
            &format!("\"file\": \"{file}\",\n          \"pdf\": \"{pdf}\","),
            1,
        );
        assert_ne!(named, json, "the entry was not planted");
        fs::write(&path, named).expect("write");

        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs).expect_err("refused");
        let text = format!("{err}");
        assert!(text.contains("pdf"), "{text}");
        assert!(
            text.contains(&pdf),
            "the PDF named is the one to say: {text}"
        );
    }

    /// **Every package carries its PDF record.** A manifest without the
    /// `pdfs` section, or one that drops the reason a document's PDF was
    /// refused, describes a package this program does not build.
    #[test]
    fn a_manifest_without_its_pdf_record_fails() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let (placed, pdfs) = package_refusing(dir.path(), &fragments, &[1]);
        let path = dir.path().join(MANIFEST);
        let whole = fs::read_to_string(&path).expect("read");

        let without_section = whole.replacen("\n  \"pdfs\": {\n", "\n  \"pdfs_\": {\n", 1);
        assert_ne!(without_section, whole, "the section was not removed");
        fs::write(&path, &without_section).expect("write");
        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs).expect_err("refused");
        assert!(format!("{err}").contains("pdfs section"), "{err}");

        let at = whole.find("\"refused\": \"").expect("a reason is there");
        let without_reason = format!("{}\"refuse_\": \"{}", &whole[..at], &whole[at + 13..]);
        fs::write(&path, &without_reason).expect("write");
        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs).expect_err("refused");
        assert!(
            format!("{err}").contains("reasons for a refused PDF"),
            "{err}"
        );
    }

    #[test]
    fn an_index_page_is_no_longer_part_of_a_package_anywhere() {
        let fragments = sample();
        for at in ["", "CTH 5"] {
            let dir = tempdir().expect("tempdir");
            let placed = package(dir.path(), &fragments);
            let path = dir.path().join(at).join("index.html");
            fs::write(&path, b"<html/>").expect("write");

            let err = validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed))
                .expect_err("refused");
            assert!(
                format!("{err}").contains("index.html"),
                "an index.html in {at:?} was accepted: {err}"
            );
        }
    }

    #[test]
    fn a_second_manifest_inside_a_group_does_not_pass_either() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let placed = package(dir.path(), &fragments);
        fs::write(dir.path().join("CTH 5").join(MANIFEST), b"{}").expect("write");

        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed))
            .expect_err("refused");
        assert!(format!("{err}").contains(MANIFEST), "{err}");
    }

    #[test]
    fn a_destination_this_exporter_did_not_write_is_left_alone() {
        let dir = tempdir().expect("tempdir");

        // A folder of someone's own that happens to carry the name: refused on
        // the inventory that is not in it, before anything is looked at twice.
        let named = dir.path().join("theirs").join(PACKAGE);
        fs::create_dir_all(&named).expect("mkdir");
        fs::write(named.join("thesis.docx"), b"years of work").expect("write");
        let err = check_destination(&named).expect_err("must refuse");
        assert!(format!("{err}").contains("no TLHdig.html"), "{err}");

        // One that looks like ours until something of theirs is found in it.
        let mixed = dir.path().join("mixed").join(PACKAGE);
        fs::create_dir_all(mixed.join("CTH 1")).expect("mkdir");
        fs::write(mixed.join(format!("{PACKAGE}.html")), b"<html>").expect("write");
        fs::write(mixed.join("thesis.docx"), b"years of work").expect("write");
        let err = check_destination(&mixed).expect_err("must refuse");
        assert!(format!("{err}").contains("thesis.docx"), "{err}");

        // …and one it did write is fine to rebuild over.
        let ours = dir.path().join("ours").join(PACKAGE);
        fs::create_dir_all(ours.join("CTH 1")).expect("mkdir");
        fs::write(ours.join(format!("{PACKAGE}.html")), b"<html>").expect("write");
        fs::write(ours.join(".DS_Store"), b"Finder metadata").expect("write");
        check_destination(&ours).expect("our own build may be replaced");
    }

    #[test]
    fn symbolic_links_with_package_names_are_foreign_at_the_destination() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path().join(PACKAGE);
        fs::create_dir(&root).expect("package");
        let inventory = crate::editions::inventory_name(&root);
        fs::write(root.join(&inventory), b"<html>").expect("inventory");

        let folder = dir.path().join("directory");
        fs::create_dir(&folder).expect("directory");
        let file = dir.path().join("file");
        fs::write(&file, b"reader's file").expect("file");
        let missing = dir.path().join("missing");
        let ungrouped = dir_component(crate::parse::MISSING);

        for (name, target) in [
            ("CTH 1", &folder),
            (ungrouped.as_str(), &folder),
            (MANIFEST, &file),
            (".DS_Store", &file),
            (inventory.as_str(), &missing),
        ] {
            let link = root.join(name);
            if name == inventory {
                fs::remove_file(&link).expect("remove the regular test inventory");
            }
            std::os::unix::fs::symlink(target, &link).expect("test link");
            let err = check_destination(&root).expect_err("a link belongs to the reader");
            let ArunaError::ExportDestination { path, reason } = err else {
                panic!("wrong error: {err}");
            };
            assert_eq!(path, root);
            assert!(reason.contains(&format!("{name:?}")), "{reason}");
            assert_eq!(fs::read_link(&link).expect("link preserved"), *target);
            fs::remove_file(link).expect("remove the test link");
        }
        assert_eq!(fs::read(file).expect("file preserved"), b"reader's file");
    }

    #[test]
    fn a_foreign_filename_keeps_debug_quoting_in_the_public_error() {
        use std::error::Error as _;

        let dir = tempdir().expect("tempdir");
        fs::write(dir.path().join(crate::paths::OUTPUT_FILE_NAME), b"<html>").expect("inventory");
        let foreign = dir.path().join("чужой \"𒀭\".txt");
        fs::write(&foreign, b"reader's file").expect("foreign file");

        let err = check_destination(dir.path()).expect_err("foreign file");
        let expected = "it contains \"чужой \\\"𒀭\\\".txt\", which this exporter did not put there";
        let ArunaError::ExportDestination { path, reason } = &err else {
            panic!("wrong public variant: {err:?}");
        };
        assert_eq!(path, dir.path());
        assert_eq!(reason, expected);
        assert_eq!(
            err.to_string(),
            format!("refusing to replace {}: {expected}", dir.path().display())
        );
        assert!(err.source().is_none());
        assert_eq!(fs::read(foreign).expect("preserved"), b"reader's file");
    }

    /// The folder a package makes for documents the corpus files under no CTH
    /// number is this exporter's own too.
    ///
    /// Every other group directory is named `CTH …`, and the check recognised
    /// its own work by that prefix alone — so a package holding one
    /// unclassified document could not be rebuilt over. The second run refused
    /// the destination the first had written a minute earlier, naming the
    /// missing-value dash as something "this exporter did not put there", and
    /// advised the reader to move their package aside. Reproduced end to end
    /// with the release binary on a three-document archive carrying no CTH
    /// number in either its paths or its documents.
    ///
    /// TLHdig Beta 0.3 files all 663 of its groups under a number, so nothing
    /// in the corpus as it stands reaches this. A republished edition with one
    /// unclassified document does.
    #[test]
    fn the_folder_for_documents_without_a_cth_number_is_ours_as_well() {
        let dir = tempdir().expect("tempdir");
        let root = dir.path().join(PACKAGE);
        fs::create_dir_all(&root).expect("mkdir");

        let fragments = vec![fragment(
            "KBo 1.1",
            crate::parse::MISSING,
            "root/x_XML_HFR/a.xml",
        )];
        let placed = package(&root, &fragments);

        let ungrouped = dir_component(crate::parse::MISSING);
        assert_eq!(
            placed[0].relative.parent().and_then(|p| p.to_str()),
            Some(ungrouped.as_str()),
            "the writer files an unclassified document under the missing-value dash"
        );
        check_destination(&root).expect("a package this exporter wrote may be rebuilt over");
    }

    #[test]
    fn a_destination_that_does_not_exist_is_not_a_problem() {
        let dir = tempdir().expect("tempdir");
        check_destination(&dir.path().join("nothing-here")).expect("nothing to refuse");
    }

    /// The validator is pointed at trees it did not write, and a link to its own
    /// parent used to be unbounded recursion — a stack overflow instead of a
    /// report. `MAX_DEPTH` bounded it; since 2026-08-30 the walk does not follow
    /// a directory link at all, so the loop is refused at its first link instead
    /// of after fifteen descents.
    ///
    /// The assertion moved with the behaviour and did not soften: it used to
    /// accept "nested deeper", the message of a bound reached, and now demands
    /// the link be named. Reaching the bound would still be a pass in the old
    /// wording and is not one here.
    #[cfg(unix)]
    #[test]
    fn a_looping_directory_is_reported_rather_than_followed_forever() {
        let dir = tempdir().expect("tempdir");
        let fragments = sample();
        let placed = package(dir.path(), &fragments);

        let group = dir.path().join("CTH 5");
        std::os::unix::fs::symlink(&group, group.join("loop")).expect("symlink");

        // The process survives and says what is wrong; without either guard this
        // never returns.
        let err = validate(dir.path(), &records(&fragments), &placed, &pdfs_of(&placed))
            .expect_err("must fail");
        assert!(
            format!("{err}").contains("symbolic link"),
            "the loop was not the thing reported: {err}"
        );
    }

    /// An inventory too large to be one is refused instead of being read whole.
    #[test]
    fn an_oversized_inventory_is_not_read_into_memory() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join(format!("{PACKAGE}.html"));
        fs::write(&path, b"<html>").expect("write");
        // A normal inventory arrives whole.
        assert_eq!(read_inventory(&path).expect("read"), "<html>");

        // And the cap itself, at the only two sizes where it can be wrong.
        // This used to say that proving the other half would mean writing
        // 256 MiB — it does not: the limit is an argument, so a six-byte file
        // and a limit of six answer the same question for a fraction of a
        // millisecond. Truncation at exactly the cap is what `take` did and what
        // the caller could not detect.
        assert_eq!(read_bounded(&path, 6).expect("exactly the cap"), "<html>");
        let over = read_bounded(&path, 5).expect_err("one byte over the cap");
        assert!(
            matches!(over, ArunaError::ExportInvalid { count: 1, .. }),
            "an oversized file is refused, not truncated: {over}"
        );
    }
}
