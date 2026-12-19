//! Жизненный цикл сборки окна: занятость, отмена, рабочий поток и события.

use crate::dto::{counted, BuildFailure, BuildProgress, BuildReport, PdfReport};
mod location;
mod progress;
mod slot;
use crate::FONT_RESOURCES;
use location::remember_location;
pub(crate) use location::{chosen_destination, last_library};
use progress::WindowProgress;
pub(crate) use slot::{in_slot, Building};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A check can only replace or clear the result for its own installed package.
pub(super) struct PendingUpdates<U = aruna::editions::Update>(Mutex<HashMap<PathBuf, U>>);

impl<U> Default for PendingUpdates<U> {
    fn default() -> Self {
        Self(Mutex::new(HashMap::new()))
    }
}

impl<U> PendingUpdates<U> {
    fn entries(&self) -> MutexGuard<'_, HashMap<PathBuf, U>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn remember(&self, path: PathBuf, update: Option<U>) {
        let mut entries = self.entries();
        if let Some(update) = update {
            entries.insert(path, update);
        } else {
            entries.remove(&path);
        }
    }

    fn take(&self, path: &Path) -> Result<U, BuildFailure> {
        self.entries().remove(path).ok_or_else(|| {
            BuildFailure::shell("edition", "Нет подтвержденного нового издания.", false)
        })
    }
}

pub(super) async fn start(
    app: tauri::AppHandle,
    state: &Building,
    destination: Option<String>,
    update_path: Option<PathBuf>,
) -> Result<BuildReport, BuildFailure> {
    use tauri::Manager as _;

    let chosen = chosen_destination(destination)?;
    let request = window_request(app.path().resource_dir().ok());
    let cancel = aruna::job::Cancel::new();

    let handle = app.clone();
    let flag = cancel.clone();
    // Задание строится внутри замыкания, и иначе нельзя: `Job<'a>` заимствует
    // и синк, и флаг, поэтому оно не может жить дольше вызова, который его
    // создал. Через границу потока переходят владеющие половины.
    in_slot(state, cancel, move || {
        let id = aruna::job::JobId::next();
        let sink = WindowProgress {
            emit: |progress: BuildProgress| {
                use tauri_specta::Event as _;
                let _ = progress.emit(&handle);
            },
            job: counted(id.get()),
            built: std::sync::Mutex::new(None),
        };
        let mut report = if let Some(path) = update_path {
            // A busy refusal never runs this closure. Only a build which has
            // claimed the slot may consume the check for this exact package.
            let update = handle.state::<PendingUpdates>().take(&path)?;
            let job = aruna::job::Job::with_id(id, &sink, &flag);
            build_report(update.build(&request, &job))
        } else {
            build_once(id, &request, chosen.as_deref(), &flag, &sink)
        }?;
        remember_location(&mut report, handle.path().app_config_dir().ok().as_deref());
        Ok(report)
    })
    .await
}

/// Что окно просит у ядра: пакет по выбранному изданию Zenodo, с PDF каждого
/// документа.
///
/// Ядро умеет читать архив с диска, окно этой возможностью не пользуется:
/// `None` поручает ядру выбрать издание TLHdig.
///
/// Шрифты – каталог `resources/FONT_RESOURCES`. `resources` – каталог
/// ресурсов приложения, который команда берет у Tauri в момент сборки. Нет его
/// – `fonts: None`, и ядро откажет `font_missing` до начала работы: искать
/// шрифты где-то еще окно не станет. Проверка шрифтов одна, в
/// `app::load_fonts` ядра (решение владельца 18.10.2026, 4.3): итог проверки
/// при запуске (`FontResources`) в путь сборки не входит.
pub(super) fn window_request(resources: Option<std::path::PathBuf>) -> aruna::app::CorpusRequest {
    aruna::app::CorpusRequest {
        local_archive: None,
        fonts: resources.map(|dir| dir.join(FONT_RESOURCES)),
    }
}

/// Сборка как работа: тот же путь, которым идет команда, но без Tauri вокруг.
///
/// Выделено 17.09.2026 ради шва, которого не было. Отмена идущей сборки через
/// окно до сих пор не была доказана ничем: `cancel_build` проверялся на флаге,
/// которому тест сам же его и вручил, а сборка при этом не шла. Здесь сборка
/// идет настоящая, флаг приходит из того же `Building`, что у команды, и
/// проверить можно и исход, и то, что под окончательным именем ничего не
/// осталось.
///
/// Контракт провода не затронут: `build_corpus` сохраняет имя, аргументы и
/// форму ответа, а `bindings.ts` порождается из них.
pub(super) fn build_once(
    id: aruna::job::JobId,
    request: &aruna::app::CorpusRequest,
    chosen: Option<&std::path::Path>,
    cancel: &aruna::job::Cancel,
    progress: &dyn aruna::progress::Progress,
) -> Result<BuildReport, BuildFailure> {
    let job = aruna::job::Job::with_id(id, progress, cancel);
    // Две ветки, а не одна с подстановкой умолчания: место, где спрашивают
    // у платформы про папку загрузок, обязано остаться единственным, и оно
    // внутри `app::build_corpus`.
    build_report(match chosen {
        Some(folder) => aruna::app::build_corpus_into(request, folder, &job),
        None => aruna::app::build_corpus(request, &job),
    })
}

fn build_report(
    result: aruna::error::Result<aruna::app::CorpusReport>,
) -> Result<BuildReport, BuildFailure> {
    result
        .map(|report| BuildReport {
            warnings: report
                .receipt_warning
                .into_iter()
                .map(String::from)
                .collect(),
            job: counted(report.job.get()),
            package: report.package.root.display().to_string(),
            inventory: report.inventory.display().to_string(),
            documents: counted(report.package.documents),
            groups: counted(report.package.groups),
            disambiguated: counted(report.package.disambiguated),
            stylesheet_dropped: counted(report.package.stylesheet_dropped),
            pdfs: PdfReport {
                built: counted(report.package.pdfs.built),
                refused: counted(report.package.pdfs.refused),
            },
        })
        .map_err(|error| BuildFailure::of(&aruna::app::Failure::of(&error)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_checks_and_claims_are_scoped_to_the_package() {
        let pending = PendingUpdates::default();
        let first = Path::new("/library-a/TLHdig_Beta_0.3");
        let second = Path::new("/library-b/TLHdig_Beta_0.3");
        let unchecked = Path::new("/library-c/TLHdig_Beta_0.3");
        pending.remember(first.to_owned(), Some("first"));
        pending.remember(second.to_owned(), Some("second"));
        assert_eq!(pending.take(unchecked).unwrap_err().code, "edition");
        assert_eq!(pending.take(first).unwrap(), "first");
        assert_eq!(pending.take(second).unwrap(), "second");
        assert_eq!(pending.take(first).unwrap_err().code, "edition");

        pending.remember(first.to_owned(), Some("first"));
        pending.remember(second.to_owned(), Some("second"));
        pending.remember(second.to_owned(), None);
        assert_eq!(pending.take(second).unwrap_err().code, "edition");
        assert_eq!(pending.take(first).unwrap(), "first");
    }

    #[test]
    fn a_busy_build_does_not_consume_the_confirmed_update() {
        let building = Building::default();
        let held = building.claim(aruna::job::Cancel::new()).unwrap();
        let pending = std::sync::Arc::new(PendingUpdates::default());
        let path = Path::new("/library/TLHdig_Beta_0.3");
        pending.remember(path.to_owned(), Some("verified"));

        let request = pending.clone();
        let failure = tauri::async_runtime::block_on(in_slot(
            &building,
            aruna::job::Cancel::new(),
            move || {
                let _ = request.take(path)?;
                panic!("a busy build must not run its worker");
            },
        ))
        .unwrap_err();
        assert_eq!(failure.code, "busy");
        drop(held);
        assert_eq!(pending.take(path).unwrap(), "verified");
    }
}
