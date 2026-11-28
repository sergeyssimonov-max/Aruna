//! An up-to-date view of a saved inventory, disposable like other cache files.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

pub(super) fn prepare(inventory: &Path, cache: &Path) -> Option<PathBuf> {
    let package = inventory.parent()?.canonicalize().ok()?;
    let base = tauri::Url::from_directory_path(&package).ok()?;
    let html = aruna::export::reader_inventory_html(inventory, base.as_str())?;

    cache_directory(cache).ok()?;
    let directory = cache.join("inventory-reader");
    cache_directory(&directory).ok()?;
    // One file per package location. Reopening refreshes the same browser URL,
    // even when two copies of the same edition sit in different folders.
    let key = aruna::sha256::sha256_hex(base.as_str().as_bytes());
    let view = directory.join(format!("{key}.html"));
    write_view(&view, html.as_bytes()).ok()?;
    Some(view)
}

fn cache_directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    if fs::symlink_metadata(path)?.is_dir() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "inventory cache",
        ))
    }
}

fn write_view(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let scratch = aruna::paths::scratch_sibling(path);
    let mut file = fs::File::create_new(&scratch)?;
    let written = file.write_all(bytes);
    drop(file);
    // A cache file can be regenerated after a crash. The browser must still
    // see a complete page, including when two opening requests arrive at once.
    let result = written.and_then(|()| fs::rename(&scratch, path));
    if result.is_err() {
        let _ = fs::remove_file(&scratch);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopening_a_saved_inventory_reuses_its_view_and_leaves_the_package_alone() {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join(aruna::export::PACKAGE);
        fs::create_dir(&package).unwrap();
        let inventory = package.join(aruna::paths::OUTPUT_FILE_NAME);
        let original = b"<html><table id=\"inv\"></table></html>";
        fs::write(&inventory, original).unwrap();
        let manifest = serde_json::json!({
            "package": aruna::export::PACKAGE,
            "inventory": aruna::paths::OUTPUT_FILE_NAME,
            "source": { "label": "Local archive", "archive_md5": "0123456789abcdef0123456789abcdef" },
            "groups": [],
        });
        fs::write(package.join(aruna::export::MANIFEST), manifest.to_string()).unwrap();
        let cache = dir.path().join("caches");

        let view = prepare(&inventory, &cache).expect("browser view");
        assert!(view.starts_with(&cache));
        assert_eq!(prepare(&inventory, &cache).as_ref(), Some(&view));
        assert_eq!(fs::read(&inventory).unwrap(), original);
        assert_eq!(fs::read_dir(&package).unwrap().count(), 2);
        let base = tauri::Url::from_directory_path(package.canonicalize().unwrap()).unwrap();
        let html = fs::read_to_string(view).unwrap();
        assert!(html.contains(&format!("<base href=\"{base}\"/>")));
        assert!(html.contains("TLHdig documents: 0"));
    }

    #[test]
    fn a_rejected_view_write_removes_only_its_own_scratch_file() {
        let cache = tempfile::tempdir().unwrap();
        let blocked = cache.path().join("view.html");
        fs::create_dir(&blocked).unwrap();
        fs::write(blocked.join("keep"), b"keep").unwrap();
        assert!(write_view(&blocked, b"new page").is_err());

        assert_eq!(fs::read_dir(cache.path()).unwrap().count(), 1);
        assert_eq!(fs::read(blocked.join("keep")).unwrap(), b"keep");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_not_used_as_the_view_directory() {
        let cache = tempfile::tempdir().unwrap();
        let dir = cache.path().join("inventory-reader");
        std::os::unix::fs::symlink(cache.path(), &dir).unwrap();
        assert!(cache_directory(&dir).is_err());
        assert_eq!(fs::read_dir(cache.path()).unwrap().count(), 1);
    }
}
