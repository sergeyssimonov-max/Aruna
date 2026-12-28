use crate::dto::{BuildFailure, BuildReport};
/// Папка, выбранная человеком – проверенная здесь, а не там, где в нее пишут.
///
/// Окно файловых ручек не получает и путей не толкует: строка приходит с той
/// стороны, и первое, что с ней делается – проверка, что за ней есть каталог.
/// Отказ на этом месте – предложение выбрать другую папку, а не ошибка сборки,
/// которой не было. `None` означает папку загрузок, то есть поведение консоли.
///
/// **Уже этой границы не сделать, и это записано, а не упущено** (аудит
/// 21.09.2026). Папку называет человек в системном диалоге, и назвать он вправе
/// любую – в этом и смысл кнопки «Собрать в папку…». Имени, как у пакета и
/// описи, у папки назначения нет, область путей свелась бы к `**`. Что держит
/// запись: в выбранной папке ядро трогает только имена от `PACKAGE` – сам
/// пакет, промежуточный `.{PACKAGE}.build.*` с меткой владельца и отложенный
/// прежний `.{PACKAGE}.previous` (`aruna::export::build`); под другими именами
/// там ничего не переписывается и не удаляется.
pub(crate) fn chosen_destination(
    destination: Option<String>,
) -> Result<Option<std::path::PathBuf>, BuildFailure> {
    match destination {
        Some(given) => {
            let path = std::path::PathBuf::from(given);
            if !path.is_dir() {
                return Err(BuildFailure::shell(
                    "destination_missing",
                    "выбранной папки нет на месте",
                    false,
                ));
            }
            Ok(Some(path))
        }
        None => Ok(None),
    }
}

// Remember only the parent of a successfully published library. A disconnected
// external volume must never be created or populated automatically.
pub(super) fn remember_location(report: &mut BuildReport, config: Option<&std::path::Path>) {
    let parent = std::path::Path::new(&report.package).parent();
    if !config
        .zip(parent)
        .is_some_and(|(dir, parent)| save_library(dir, parent).is_ok())
    {
        report.warnings.push("Не удалось запомнить папку библиотеки. При следующем запуске может понадобиться выбрать ее снова.".into());
    }
}

fn save_library(config: &std::path::Path, parent: &std::path::Path) -> aruna::error::Result<()> {
    let file = config.join("last-library.json");
    let bytes =
        serde_json::to_vec(parent).map_err(|e| aruna::error::ArunaError::io(&file)(e.into()))?;
    aruna::paths::ensure_output_parent(&file)?;
    aruna::paths::write_atomic(&file, &bytes)
}

pub(crate) fn last_library(config: &std::path::Path) -> Option<std::path::PathBuf> {
    let file = config.join("last-library.json");
    let bytes = crate::read::read_regular(&file, 16 * 1024)?;
    let path: std::path::PathBuf = serde_json::from_slice(&bytes).ok()?;
    if !path.is_absolute() || !path.is_dir() {
        return None;
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_location_can_be_replaced_without_following_links() {
        let tmp = tempfile::tempdir().unwrap();
        let setting = tmp.path().join("last-library.json");
        let mut oversized = serde_json::to_vec(tmp.path()).unwrap();
        oversized.resize(16 * 1024 + 1, b' ');
        std::fs::write(&setting, oversized).unwrap();
        assert_eq!(last_library(tmp.path()), None);
        #[cfg(unix)]
        {
            let other = tmp.path().join("other");
            let original = serde_json::to_vec(tmp.path()).unwrap();
            std::fs::write(&other, &original).unwrap();
            std::fs::remove_file(&setting).unwrap();
            std::os::unix::fs::symlink(&other, &setting).unwrap();
            assert_eq!(last_library(tmp.path()), None);
            save_library(tmp.path(), &other).unwrap();
            assert_eq!(std::fs::read(other).unwrap(), original);
        }
        save_library(tmp.path(), tmp.path()).unwrap();
        assert_eq!(last_library(tmp.path()).as_deref(), Some(tmp.path()));
    }

    #[test]
    fn location_write_failure_preserves_the_previous_setting() {
        let tmp = tempfile::tempdir().unwrap();
        let blocked = tmp.path().join("config");
        std::fs::write(&blocked, b"keep").unwrap();
        assert!(save_library(&blocked, tmp.path()).is_err());
        assert_eq!(std::fs::read(blocked).unwrap(), b"keep");
        save_library(tmp.path(), tmp.path()).unwrap();
        assert_eq!(last_library(tmp.path()).as_deref(), Some(tmp.path()));
    }
}
