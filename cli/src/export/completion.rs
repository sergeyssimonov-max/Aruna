//! Resume cleanup after a publisher completed read-back but was interrupted.
//! A receipt authorizes only unchanged trees from that publication.

use super::{staging::RecoverySlot, validate};
use crate::sha256::Sha256;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write as _;
use std::os::unix::{ffi::OsStrExt as _, fs::MetadataExt as _};
use std::path::{Path, PathBuf};

const MAX_RECEIPT: u64 = 16 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Completion {
    target: String,
    backups: BTreeMap<PathBuf, String>,
}

impl Completion {
    // Capture before read-back so changes made during or after it are not
    // authorized by the completion of that read-back.
    pub(super) fn capture(target: &Path, backups: &[PathBuf]) -> Option<Self> {
        let parent = target.parent()?;
        let backups = backups
            .iter()
            .map(|path| Some((path.strip_prefix(parent).ok()?.to_owned(), stamp(path)?)))
            .collect::<Option<BTreeMap<_, _>>>()?;
        if backups.is_empty() {
            return None;
        }
        Some(Self {
            target: stamp(target)?,
            backups,
        })
    }

    pub(super) fn record(&self, target: &Path) -> Option<PathBuf> {
        let path = receipt_path(target)?;
        let temp = path.with_extension(format!("complete.{}.part", crate::paths::run_tag()));
        let bytes = serde_json::to_vec(self).ok()?;
        let replace_receipt = read_receipt(&path).is_some();
        let mut file = File::create_new(&temp).ok()?;
        let written = file.write_all(&bytes).is_ok();
        drop(file);
        let installed = written
            && if replace_receipt {
                // The previous publisher may have stopped after deleting its
                // backups but before unlinking its receipt.
                fs::rename(&temp, &path).is_ok()
            } else {
                super::recovery::restore_name(&temp, &path).is_ok()
            };
        if !installed {
            let _ = fs::remove_file(temp);
            return None;
        }
        Some(path)
    }
}

fn read_receipt(path: &Path) -> Option<Completion> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    serde_json::from_str(&validate::read_bounded(path, MAX_RECEIPT).ok()?).ok()
}

fn receipt_path(target: &Path) -> Option<PathBuf> {
    Some(target.with_file_name(format!(
        ".{}.publish-complete",
        target.file_name()?.to_str()?
    )))
}

/// Called under the publisher's verified lock after checking the working copy.
/// The complete set of recognized backups must still match the receipt.
pub(super) fn finish(target: &Path, name: &str, saved: &[PathBuf]) -> Option<()> {
    let path = receipt_path(target)?;
    let receipt = read_receipt(&path)?;
    if receipt.backups.len() != saved.len() {
        return None;
    }
    let parent = target.parent()?;
    for copy in saved {
        if !fs::symlink_metadata(copy.parent()?).ok()?.is_dir() {
            return None;
        }
        let expected = receipt.backups.get(copy.strip_prefix(parent).ok()?)?;
        if &stamp(copy)? != expected {
            return None;
        }
    }
    if stamp(target)? != receipt.target {
        return None;
    }

    // Retire a slot before its predecessor so its hard-link witness can still
    // be recognized. RecoverySlot never recursively removes unrelated siblings.
    let (previous, slots): (Vec<_>, Vec<_>) =
        saved.iter().partition(|copy| copy.parent() == Some(parent));
    for copy in slots {
        let slot = RecoverySlot(copy.parent()?.to_owned(), name.to_owned());
        let mut left = Vec::new();
        slot.retire(&mut left);
        if !left.is_empty() {
            return None;
        }
    }
    for copy in previous {
        fs::remove_dir_all(copy).ok()?;
    }
    let _ = fs::remove_file(path);
    Some(())
}

// Include names and filesystem identity and change times for every member,
// rather than treating an unchanged manifest as proof of an unchanged tree.
// Avoid following links, crossing devices or scanning arbitrarily deep trees.
fn stamp(root: &Path) -> Option<String> {
    fn visit(path: &Path, device: u64, depth: u32, sum: &mut Sha256) -> Option<()> {
        let meta = fs::symlink_metadata(path).ok()?;
        if meta.dev() != device || depth > validate::MAX_DEPTH {
            return None;
        }
        sum.update(&[u8::from(meta.is_dir())]);
        for value in [
            meta.ino(),
            meta.len(),
            meta.ctime().cast_unsigned(),
            meta.ctime_nsec().cast_unsigned(),
            meta.mtime().cast_unsigned(),
            meta.mtime_nsec().cast_unsigned(),
        ] {
            sum.update(&value.to_le_bytes());
        }
        if meta.is_dir() {
            let mut entries = fs::read_dir(path)
                .ok()?
                .collect::<std::io::Result<Vec<_>>>()
                .ok()?;
            entries.sort_by_cached_key(fs::DirEntry::file_name);
            for entry in entries {
                let name = entry.file_name();
                let bytes = name.as_bytes();
                sum.update(&bytes.len().to_le_bytes());
                sum.update(bytes);
                visit(&entry.path(), device, depth + 1, sum)?;
            }
            sum.update(&0_usize.to_le_bytes());
        } else if !meta.is_file() {
            return None;
        }
        Some(())
    }

    let meta = fs::symlink_metadata(root).ok()?;
    if !meta.is_dir() {
        return None;
    }
    let mut sum = Sha256::new();
    sum.update(&meta.dev().to_le_bytes());
    visit(root, meta.dev(), 0, &mut sum)?;
    Some(sum.finish_hex())
}
