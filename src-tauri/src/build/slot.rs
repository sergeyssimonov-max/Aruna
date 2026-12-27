use crate::dto::{BuildFailure, BuildReport};
/// Идет ли сборка, и чем ее остановить.
///
/// Флаг живет здесь, а не в команде: `cancel_build` приходит вторым вызовом,
/// когда кадр первого еще не вернулся – и `Job::with_id` написан ровно для
/// этого случая. `Cancel` клонируется поверх `Arc`, поэтому останавливает не тот
/// поток, который работает.
#[derive(Debug, Default, Clone)]
pub(crate) struct Building(std::sync::Arc<std::sync::Mutex<Option<aruna::job::Cancel>>>);

impl Building {
    /// Место под замком, и после чужой паники тоже.
    ///
    /// Под замком лежит `Option<Cancel>`, а секции, которые его трогают –
    /// присваивание, проверка и `Cancel::cancel` (запись в `AtomicBool`) – по
    /// одному шагу: паника не оставит значение наполовину измененным, и
    /// отравление ничего о нем не говорит. До 02.10.2026 отравленный замок
    /// означал «предыдущая сборка оборвалась» на каждую следующую сборку, а
    /// `release` и `stop` его молча пропускали – окно оставалось занятым до
    /// перезапуска (находка № 6 refactor-1).
    fn slot(&self) -> std::sync::MutexGuard<'_, Option<aruna::job::Cancel>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Занять место под сборку, если оно свободно.
    ///
    /// Отдельной функцией, а не строками внутри команды, по одной причине: это
    /// и есть правило «одна сборка за раз», и проверить его должно быть можно
    /// без Tauri вокруг. Место держит возвращенный страж и освобождает, когда
    /// его отпускают – в том числе раскруткой паники.
    pub(crate) fn claim(&self, cancel: aruna::job::Cancel) -> Result<Claimed, BuildFailure> {
        let mut slot = self.slot();
        if slot.is_some() {
            return Err(BuildFailure::shell(
                "busy",
                "сборка уже идет",
                // Повторить имеет смысл – но после того, как закончится та.
                true,
            ));
        }
        *slot = Some(cancel);
        Ok(Claimed(self.clone()))
    }

    /// Освободить место, чем бы прогон ни кончился. Зовет его страж.
    fn release(&self) {
        *self.slot() = None;
    }

    /// Попросить текущую сборку остановиться. Молча, если ее нет.
    pub(crate) fn stop(&self) {
        if let Some(cancel) = self.slot().as_ref() {
            cancel.cancel();
        }
    }
}

/// Занятое место под сборку: пока страж жив, вторая сборка получает `busy`.
///
/// Освобождение держит `Drop`, а не строка после прогона: строка не
/// исполняется, если до нее долетела паника, а `Drop` исполняется и при
/// раскрутке.
#[must_use = "место освобождается, как только страж отпущен"]
#[derive(Debug)]
pub(crate) struct Claimed(Building);

impl Drop for Claimed {
    fn drop(&mut self) {
        self.0.release();
    }
}

/// Прогон сборки в занятом месте, без окна вокруг.
///
/// Место занимается здесь и освобождается стражем, чем бы `work` ни
/// кончилась. Работа идет в потоке блокирующих задач; паника в ней
/// возвращается ошибкой `JoinHandle` (tokio ловит ее сам) и доходит до окна
/// существующим отказом `interrupted`.
pub(crate) async fn in_slot<F>(
    building: &Building,
    cancel: aruna::job::Cancel,
    work: F,
) -> Result<BuildReport, BuildFailure>
where
    F: FnOnce() -> Result<BuildReport, BuildFailure> + Send + 'static,
{
    let claimed = building.claim(cancel.clone())?;
    match tauri::async_runtime::spawn_blocking(move || {
        // Отмена ожидания не останавливает уже запущенную блокирующую задачу.
        let _claimed = claimed;
        // Пока задача ждала потока, окно уже могло запросить остановку.
        // В этом случае не начинаем работу и не расходуем подтверждение обновления.
        if cancel.is_cancelled() {
            let error = aruna::error::ArunaError::Cancelled {
                phase: aruna::job::Phase::Obtaining,
            };
            return Err(BuildFailure::of(&aruna::app::Failure::of(&error)));
        }
        #[cfg(target_os = "macos")]
        {
            user_activity(work)
        }
        #[cfg(not(target_os = "macos"))]
        work()
    })
    .await
    {
        Ok(result) => result,
        // Задание не вернулось: рабочий поток снят или сорван паникой изнутри
        // зависимости – в собственном коде паник нет, это правило проекта.
        Err(_) => Err(interrupted()),
    }
}

fn interrupted() -> BuildFailure {
    BuildFailure::shell("interrupted", "сборка оборвалась, не сказав почему", true)
}

// Когда окно долго скрыто, macOS может замедлить конвертацию. Foundation
// завершает активность при возврате из синхронного блока, в том числе при
// ошибке и отмене. Сон системы разрешен. Время жизни совпадает с работой
// в слоте, даже если окно уже не ждет результата.
#[cfg(target_os = "macos")]
fn user_activity(
    work: impl FnOnce() -> Result<BuildReport, BuildFailure> + 'static,
) -> Result<BuildReport, BuildFailure> {
    use block2::RcBlock;
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    use std::cell::Cell;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::rc::Rc;

    // У Foundation блок имеет тип Fn() и не возвращает значения. Забираем
    // задание однократно, а панику зависимости не выпускаем за границу Rust.
    let pending = Cell::new(Some(work));
    let result = Rc::new(Cell::new(None));
    let output = Rc::clone(&result);
    let block = RcBlock::new(move || {
        if let Some(task) = pending.take() {
            output.set(Some(catch_unwind(AssertUnwindSafe(task))));
        }
    });
    NSProcessInfo::processInfo().performActivityWithOptions_reason_usingBlock(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Сборка библиотеки Aruna"),
        &block,
    );
    match result.take() {
        Some(Ok(report)) => report,
        Some(Err(panic)) => std::panic::resume_unwind(panic),
        None => Err(interrupted()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// **Отравленный мьютекс места не держит.**
    ///
    /// Под блокировкой лежит `Option<Cancel>`, и ни одна секция не оставляет
    /// его наполовину измененным: присваивание, проверка и `Cancel::cancel` –
    /// по одному шагу. Читать его после чужой паники безопасно, а отвечать
    /// «оборвалась» на каждую следующую сборку – значит держать окно мертвым
    /// до перезапуска.
    #[test]
    fn a_poisoned_slot_is_released_and_claimed_again() {
        let building = Building::default();
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _locked = building.0.lock();
            panic!("паника под блокировкой");
        }));
        assert!(unwound.is_err());
        assert!(
            building.0.is_poisoned(),
            "мьютекс не отравлен – тест ни о чем"
        );

        building.release();
        building.stop();
        let _next = building
            .claim(aruna::job::Cancel::new())
            .expect("после отравления место свободно");
    }

    #[test]
    fn a_stop_during_activity_preserves_the_failure_and_releases_the_slot() {
        use aruna::job::{Cancel, Job, Phase};

        let building = Building::default();
        let window = building.clone();
        let flag = Cancel::new();
        let failure = tauri::async_runtime::block_on(in_slot(&building, flag.clone(), move || {
            let job = Job::new(&aruna::progress::Silent, &flag);
            window.stop();
            // Даже после запроса остановки слот удерживается до выхода из работы.
            assert_eq!(window.claim(Cancel::new()).unwrap_err().code, "busy");
            let error = job.check(Phase::Exporting).unwrap_err();
            Err(BuildFailure::of(&aruna::app::Failure::of(&error)))
        }))
        .unwrap_err();
        assert_eq!(failure.code, "cancelled");
        assert!(failure.cancelled);
        assert_eq!(failure.phase.as_deref(), Some("exporting"));
        assert!(building.claim(Cancel::new()).is_ok());
    }

    #[test]
    fn a_stop_before_the_worker_starts_skips_the_work_and_releases_the_slot() {
        let building = Building::default();
        let cancel = aruna::job::Cancel::new();
        cancel.cancel();
        let failure = tauri::async_runtime::block_on(in_slot(&building, cancel, || {
            panic!("отмененная работа не должна запускаться")
        }))
        .unwrap_err();
        assert!(failure.cancelled);
        assert_eq!(failure.phase.as_deref(), Some("obtaining"));
        assert!(building.claim(aruna::job::Cancel::new()).is_ok());
    }

    #[test]
    fn detached_worker_holds_slot_until_exit() {
        let building = Building::default();
        let (ready, started) = std::sync::mpsc::channel();
        let (finish, release) = std::sync::mpsc::channel();
        let mut future = Box::pin(in_slot(&building, aruna::job::Cancel::new(), move || {
            ready.send(()).unwrap();
            release.recv().unwrap();
            Err(BuildFailure::shell("test", "тест", false))
        }));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(std::future::Future::poll(future.as_mut(), &mut cx).is_pending());
        started
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        drop(future);
        assert!(building.claim(aruna::job::Cancel::new()).is_err());
        finish.send(()).unwrap();
    }
}
