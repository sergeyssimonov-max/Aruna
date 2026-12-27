//! Один индекс на читалку. Параллельные запросы к одной версии ждут только
//! первого разбора. Замок слота не удерживается при чтении файлов и разборе XML.
use super::{Package, ReaderError, ReaderResult};
use crate::read::PackageStamp as Stamp;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

pub(super) struct Cache(Mutex<Option<Arc<Snapshot>>>);

struct Snapshot {
    root: PathBuf,
    stamp: Stamp,
    package: OnceLock<ReaderResult<Package>>,
}

impl Cache {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn snapshot(&self, root: &Path, stamp: Stamp) -> ReaderResult<Arc<Snapshot>> {
        // На томах с секундной точностью две записи подряд неразличимы.
        if stamp.coarse_time() {
            return Ok(Arc::new(Snapshot::new(root, stamp)));
        }
        let mut slot = self.0.lock().map_err(|_| ReaderError::Package)?;
        if let Some(current) = slot.as_ref() {
            if current.root == root && current.stamp == stamp {
                return Ok(Arc::clone(current));
            }
        }
        let next = Arc::new(Snapshot::new(root, stamp));
        let previous = slot.replace(Arc::clone(&next));
        drop(slot);
        drop(previous);
        Ok(next)
    }

    pub(super) fn with<T>(
        &self,
        root: &Path,
        read: impl FnOnce(&Package) -> ReaderResult<T>,
    ) -> ReaderResult<T> {
        let snapshot = self.snapshot(root, Stamp::read(root).ok_or(ReaderError::Package)?)?;
        let package = snapshot.package.get_or_init(|| {
            let package = Package::read(root)?;
            snapshot.check()?;
            Ok(package)
        });
        let Ok(package) = package else {
            // Временный отказ чтения не должен мешать следующей попытке.
            let mut slot = self.0.lock().map_err(|_| ReaderError::Package)?;
            if slot.as_ref().is_some_and(|s| Arc::ptr_eq(s, &snapshot)) {
                *slot = None;
            }
            return Err(ReaderError::Package);
        };
        let result = read(package);
        // При смене пакета ошибка чтения тоже могла относиться к другой версии.
        snapshot.check()?;
        result
    }
}

impl Snapshot {
    fn new(root: &Path, stamp: Stamp) -> Self {
        Self {
            root: root.to_owned(),
            stamp,
            package: OnceLock::new(),
        }
    }

    fn check(&self) -> ReaderResult<()> {
        if Stamp::read(&self.root).ok_or(ReaderError::Package)? != self.stamp {
            return Err(ReaderError::Package);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::reader::tests::fixture;
    use aruna::export::MANIFEST;
    use std::fs;

    #[test]
    fn publication_during_failed_read_reports_the_changed_package() {
        let (dir, pkg) = fixture(b"xml");
        let root = Path::new(&pkg);
        let cache = Cache::new();
        let result = cache.with::<()>(root, |_| {
            fs::rename(root, dir.path().join("previous")).unwrap();
            Err(ReaderError::Xml)
        });
        assert_eq!(result.unwrap_err(), ReaderError::Package);
    }

    #[test]
    fn parallel_readers_share_one_index_without_holding_the_cache_lock() {
        let (_dir, pkg) = fixture(b"xml");
        let root = Path::new(&pkg);
        let cache = Cache::new();
        cache
            .with(root, |first| {
                let tree = first.tree()?;
                let id = &tree[0].fragments[1].id;
                std::thread::scope(|scope| {
                    scope
                        .spawn(|| {
                            cache.with(root, |second| {
                                assert!(std::ptr::eq(first, second));
                                assert_eq!(
                                    second.find(&tree[0].cth, id)?.file,
                                    Path::new("CTH 1/second.xml")
                                );
                                Ok(())
                            })
                        })
                        .join()
                        .unwrap()
                })
            })
            .unwrap();
    }

    #[test]
    fn publication_during_read_discards_the_result_even_with_the_same_run_id() {
        let (dir, pkg) = fixture(b"xml");
        let root = Path::new(&pkg);
        let cache = Cache::new();
        let result = cache.with(root, |package| {
            let old = dir.path().join("previous");
            fs::rename(root, &old).unwrap();
            fs::create_dir(root).unwrap();
            let json = fs::read_to_string(old.join(MANIFEST)).unwrap();
            fs::write(root.join(MANIFEST), json.replace("Hit", "Hur")).unwrap();
            package.tree()
        });
        assert_eq!(result.err().unwrap(), ReaderError::Package);
        let tree = cache.with(root, Package::tree).unwrap();
        assert_eq!(tree[0].fragments[0].lang.as_deref(), Some("Hur"));
    }

    #[test]
    fn failed_parse_is_not_retained() {
        let (_dir, pkg) = fixture(b"xml");
        let root = Path::new(&pkg);
        let cache = Cache::new();
        fs::write(root.join(MANIFEST), "{").unwrap();
        assert!(cache.with(root, Package::tree).is_err());
        assert!(cache.0.lock().unwrap().is_none());
    }
}
