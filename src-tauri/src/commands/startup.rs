//! Команды начальной проверки приложения.

#[tauri::command]
#[specta::specta]
pub(super) fn startup_font_check_failed(fonts: tauri::State<crate::FontResources>) -> bool {
    fonts.failed()
}

// Меняем только вызывающее окно. WebView не нужны общие разрешения управления окнами.
#[tauri::command]
#[specta::specta]
pub(super) fn reader_window(window: tauri::Window) -> Result<(), String> {
    prepare_reader(&window).map_err(|error| {
        log::error!("Окно чтения: {error}");
        "Не удалось настроить окно чтения.".into()
    })
}

fn prepare_reader(window: &tauri::Window) -> tauri::Result<()> {
    window.set_resizable(true)?;
    window.set_maximizable(true)?;

    let outer = window.outer_size()?;
    let inner = window.inner_size()?;
    let scale = window.scale_factor()?;
    let work_area = window.current_monitor()?.map(|m| m.work_area().size);
    let size = reader_size(scale, work_area, outer, inner);
    window.set_size(size)?;
    window.center()
}

// Задаем размер рамки в точках macOS. В set_size передается размер содержимого,
// поэтому вычитаем системный заголовок уже после ограничения рабочей областью.
fn reader_size(
    scale: f64,
    work_area: Option<tauri::PhysicalSize<u32>>,
    outer: tauri::PhysicalSize<u32>,
    inner: tauri::PhysicalSize<u32>,
) -> tauri::PhysicalSize<u32> {
    let target = tauri::LogicalSize::new(1280, 1024).to_physical::<u32>(scale);
    let area = work_area.unwrap_or(target);
    let fit = |wanted: u32, available: u32, frame: u32, content: u32| {
        wanted
            .min(available)
            .saturating_sub(frame.saturating_sub(content))
            .max(1)
    };
    tauri::PhysicalSize::new(
        fit(target.width, area.width, outer.width, inner.width),
        fit(target.height, area.height, outer.height, inner.height),
    )
}

#[cfg(test)]
mod tests {
    use super::reader_size;
    use tauri::PhysicalSize as Size;

    #[test]
    fn reader_frame_is_1280_by_1024_points_including_the_title_bar() {
        assert_eq!(
            reader_size(
                2.0,
                Some(Size::new(3024, 2200)),
                Size::new(1600, 1200),
                Size::new(1600, 1144)
            ),
            Size::new(2560, 1992)
        );
    }

    #[test]
    fn reader_fits_the_available_desktop_on_smaller_displays() {
        assert_eq!(
            reader_size(
                1.0,
                Some(Size::new(1190, 720)),
                Size::new(800, 600),
                Size::new(800, 572)
            ),
            Size::new(1190, 692)
        );
    }
}
