use crate::dto::BuildFailure;
use crate::read::{read_regular, PackageStamp, MANIFEST_LIMIT};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

// Окно начинает обновление сразу после ответа. Длительность самой проверки
// Zenodo и время работы уже запущенной сборки в этот срок не входят.
const VALID_FOR: Duration = Duration::from_secs(5 * 60);

#[derive(PartialEq, Eq)]
struct UpdateStamp {
    package: PackageStamp,
    digest: Option<String>,
}

impl UpdateStamp {
    fn read(path: &Path) -> Option<Self> {
        let package = PackageStamp::read(path)?;
        // Когда время изменения округлено до секунды, одинаковый размер
        // и время еще не означают, что содержимое осталось прежним.
        let digest = if package.coarse_time() {
            let bytes = read_regular(&path.join(aruna::export::MANIFEST), MANIFEST_LIMIT)?;
            Some(aruna::sha256::sha256_hex(&bytes))
        } else {
            None
        };
        Some(Self { package, digest })
    }
}

struct Pending<U> {
    update: U,
    stamp: UpdateStamp,
    expires: Instant,
}

pub(crate) struct PendingUpdates<U = aruna::editions::Update>(Mutex<HashMap<PathBuf, Pending<U>>>);

impl<U> Default for PendingUpdates<U> {
    fn default() -> Self {
        Self(Mutex::new(HashMap::new()))
    }
}

impl<U> PendingUpdates<U> {
    fn entries(&self) -> MutexGuard<'_, HashMap<PathBuf, Pending<U>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn check(
        &self,
        path: &Path,
        check: impl FnOnce(&Path) -> Result<Option<U>, String>,
    ) -> Result<bool, String> {
        // Даже при ошибке новой проверки прежнее подтверждение не годится.
        let now = Instant::now();
        self.entries()
            .retain(|key, entry| key != path && entry.expires > now);
        let before = UpdateStamp::read(path);
        let Some(update) = check(path)? else {
            return Ok(false);
        };
        let Some(stamp) = before.filter(|s| UpdateStamp::read(path).as_ref() == Some(s)) else {
            return Err(
                "За время проверки библиотека изменилась. Проверьте обновления еще раз.".into(),
            );
        };
        let pending = Pending {
            update,
            stamp,
            expires: Instant::now() + VALID_FOR,
        };
        self.entries().insert(path.to_owned(), pending);
        Ok(true)
    }

    pub(super) fn take(&self, path: &Path) -> Result<U, BuildFailure> {
        let pending = self.entries().remove(path).ok_or_else(|| {
            BuildFailure::shell("edition", "Нет подтвержденного нового издания.", false)
        })?;
        if UpdateStamp::read(path) != Some(pending.stamp) || Instant::now() >= pending.expires {
            return Err(BuildFailure::shell(
                "edition",
                "Подтверждение устарело. Проверьте обновления еще раз.",
                false,
            ));
        }
        Ok(pending.update)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::{in_slot, Building};
    use aruna::export::MANIFEST;
    use std::fs;

    const ORIGINAL: &[u8] = br#"{"source":{},"run":{"id":"a"}}"#;
    const CHANGED: &[u8] = br#"{"source":{},"run":{"id":"b"}}"#;

    fn package() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(MANIFEST), ORIGINAL).unwrap();
        dir
    }

    fn confirm(pending: &PendingUpdates<&'static str>, path: &Path, update: &'static str) {
        assert!(pending.check(path, |_| Ok(Some(update))).unwrap());
    }

    #[test]
    fn changed_manifest_invalidates_the_confirmed_update() {
        let dir = package();
        let path = dir.path();
        let manifest = path.join(MANIFEST);
        let pending = PendingUpdates::default();
        confirm(&pending, path, "verified");
        fs::write(&manifest, CHANGED).unwrap();
        assert_eq!(pending.take(path).unwrap_err().code, "edition");
        assert_eq!(fs::read(&manifest).unwrap(), CHANGED);
        assert!(pending.entries().is_empty());
        confirm(&pending, path, "fresh");
        assert_eq!(pending.take(path).unwrap(), "fresh");
    }

    #[test]
    fn replacement_during_check_cannot_authorize_another_package() {
        let dir = package();
        let path = dir.path();
        let pending = PendingUpdates::default();
        let result = pending.check(path, |root| {
            let replacement = root.join("new.json");
            fs::write(&replacement, ORIGINAL).unwrap();
            fs::rename(replacement, root.join(MANIFEST)).unwrap();
            Ok(Some("old"))
        });
        assert!(result.is_err());
        assert_eq!(pending.take(path).unwrap_err().code, "edition");
    }

    #[test]
    fn replacing_the_directory_invalidates_even_the_same_manifest_file() {
        let parent = tempfile::tempdir().unwrap();
        let path = parent.path().join("package");
        let next = parent.path().join("next");
        fs::create_dir(&path).unwrap();
        fs::create_dir(&next).unwrap();
        fs::write(path.join(MANIFEST), ORIGINAL).unwrap();
        fs::hard_link(path.join(MANIFEST), next.join(MANIFEST)).unwrap();
        let pending = PendingUpdates::default();
        confirm(&pending, &path, "old");
        fs::rename(&path, parent.path().join("old")).unwrap();
        fs::rename(next, &path).unwrap();
        assert_eq!(pending.take(&path).unwrap_err().code, "edition");
    }

    #[test]
    fn missing_manifest_or_expired_confirmation_requires_another_check() {
        let dir = package();
        let path = dir.path();
        let pending = PendingUpdates::default();
        confirm(&pending, path, "old");
        pending.entries().get_mut(path).unwrap().expires = Instant::now();
        assert_eq!(pending.take(path).unwrap_err().code, "edition");
        confirm(&pending, path, "new");
        fs::remove_file(path.join(MANIFEST)).unwrap();
        assert_eq!(pending.take(path).unwrap_err().code, "edition");
    }

    #[test]
    fn update_checks_and_claims_are_scoped_to_the_package() {
        let pending = PendingUpdates::default();
        let a = package();
        let b = package();
        let (first, second) = (a.path(), b.path());
        confirm(&pending, first, "first");
        assert_eq!(pending.take(second).unwrap_err().code, "edition");
        confirm(&pending, second, "second");
        assert_eq!(pending.take(first).unwrap(), "first");
        assert_eq!(pending.take(second).unwrap(), "second");
        assert_eq!(pending.take(first).unwrap_err().code, "edition");

        confirm(&pending, first, "first");
        confirm(&pending, second, "second");
        assert!(!pending.check(second, |_| Ok(None)).unwrap());
        assert_eq!(pending.take(second).unwrap_err().code, "edition");
        confirm(&pending, second, "second");
        assert!(pending.check(second, |_| Err("offline".into())).is_err());
        assert_eq!(pending.take(second).unwrap_err().code, "edition");
        assert_eq!(pending.take(first).unwrap(), "first");
    }

    #[test]
    fn a_busy_build_does_not_consume_the_confirmed_update() {
        let building = Building::default();
        let held = building.claim(aruna::job::Cancel::new()).unwrap();
        let pending = std::sync::Arc::new(PendingUpdates::default());
        let dir = package();
        let path = dir.path();
        let worker_path = path.to_owned();
        confirm(&pending, path, "verified");

        let request = pending.clone();
        let failure = tauri::async_runtime::block_on(in_slot(
            &building,
            aruna::job::Cancel::new(),
            move || {
                let _ = request.take(&worker_path)?;
                panic!("a busy build must not run its worker");
            },
        ))
        .unwrap_err();
        assert_eq!(failure.code, "busy");
        drop(held);
        assert_eq!(pending.take(path).unwrap(), "verified");
    }
}
