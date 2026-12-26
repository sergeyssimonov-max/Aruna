//! Команды окна и единая регистрация для IPC и генерации bindings.

mod build;
pub(super) mod inventory;
mod read;
mod reader;
mod startup;

use crate::dto::BuildProgress;

/// Ошибка команды – предложение, а не структура.
///
/// Разбирать в окне нечего у читающих команд: отказ
/// показывается целиком, как он написан, и ветвиться по нему окну незачем.
/// Тегированная структура появляется там, где ветвление есть: у сборки, где
/// кодов двадцать девять (двадцать шесть у ядра, три у оболочки) и от них
/// зависит, предлагать ли повтор (`BuildFailure`).
/// Проводной вид при этом тот же, что был до specta: голая строка.
pub(super) fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Команды и события, объявленные один раз.
///
/// Отсюда и рантайм (`invoke_handler`, `mount_events`), и типы для окна: то же
/// объявление порождает `frontend/src/bindings.ts`, поэтому имя команды,
/// написание ее аргумента и форма ответа не могут разойтись между Rust и
/// TypeScript – раньше их держала внимательность и один файл образцов.
pub(super) fn contract() -> tauri_specta::Builder<tauri::Wry> {
    // Только драйвер E2E вызывает обработчик меню без эмуляции нажатий в macOS.
    // Тесты контракта и генератор bindings всегда проверяют обычный набор команд.
    macro_rules! window_commands {
        ($($extra:ident),*) => {
            tauri_specta::collect_commands![
                startup::startup_font_check_failed,
                startup::reader_window,
                startup::launch_reader,
                inventory::corpus_location,
                reader::corpus_tree,
                reader::corpus_fragment,
                reader::save_pdf,
                read::corpus_stats,
                read::corpus_overview,
                read::corpus_edition,
                build::corpus_update,
                build::build_update,
                read::corpus_xml,
                build::build_corpus,
                build::cancel_build,
                $(startup::$extra),*
            ]
        };
    }
    #[cfg(all(feature = "e2e", not(test)))]
    let commands = window_commands!(e2e_open_builder, e2e_window_size);
    #[cfg(any(not(feature = "e2e"), test))]
    let commands = window_commands!();

    tauri_specta::Builder::<tauri::Wry>::new()
        // Keep the status-tagged errors and shared DTOs used by the window.
        .error_handling(tauri_specta::ErrorHandlingMode::Result)
        .disable_serde_phases()
        .commands(commands)
        .events(tauri_specta::collect_events![
            BuildProgress,
            crate::menu::ReaderAction
        ])
}

#[cfg(test)]
#[path = "tests/package_commands.rs"]
mod tests;
