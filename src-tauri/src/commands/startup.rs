//! Команды начальной проверки приложения.

#[tauri::command]
#[specta::specta]
pub(super) fn startup_font_check_failed(fonts: tauri::State<crate::FontResources>) -> bool {
    fonts.failed()
}
