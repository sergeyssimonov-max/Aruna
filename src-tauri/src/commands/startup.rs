//! Команды начальной проверки приложения.

#[tauri::command]
#[specta::specta]
pub(super) fn startup_font_check_failed(fonts: tauri::State<crate::FontResources>) -> bool {
    fonts.failed()
}

// Окно сборки становится читалкой. Прежняя читалка закрывается после настройки нового окна.
#[tauri::command]
#[specta::specta]
pub(super) fn reader_window(window: tauri::Window) -> Result<(), String> {
    use tauri::Manager as _;
    let apply = || -> tauri::Result<()> {
        prepare_reader(&window)?;
        for label in ["main", "builder"] {
            if label != window.label() {
                if let Some(previous) = window.get_webview_window(label) {
                    if previous.is_resizable()? {
                        previous.destroy()?;
                    }
                }
            }
        }
        Ok(())
    };
    apply().map_err(|error| {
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
    let Some(size) = reader_size(scale, work_area, outer, inner) else {
        return window.maximize();
    };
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
) -> Option<tauri::PhysicalSize<u32>> {
    let target = tauri::LogicalSize::new(1600, 1200).to_physical::<u32>(scale);
    if work_area.is_some_and(|area| area.width < target.width || area.height < target.height) {
        return None;
    }
    Some(tauri::PhysicalSize::new(
        target
            .width
            .saturating_sub(outer.width.saturating_sub(inner.width))
            .max(1),
        target
            .height
            .saturating_sub(outer.height.saturating_sub(inner.height))
            .max(1),
    ))
}

#[cfg(test)]
mod tests {
    use super::reader_size;
    use tauri::PhysicalSize as Size;

    #[test]
    fn reader_frame_is_1600_by_1200_points_including_the_title_bar() {
        assert_eq!(
            reader_size(
                2.0,
                Some(Size::new(3456, 2500)),
                Size::new(1600, 1200),
                Size::new(1600, 1144)
            ),
            Some(Size::new(3200, 2344))
        );
    }

    #[test]
    fn maximize_if_either_dimension_is_too_small() {
        let size = |w, h| {
            reader_size(
                1.0,
                Some(Size::new(w, h)),
                Size::new(800, 600),
                Size::new(800, 572),
            )
        };
        assert_eq!(size(1920, 1199), None);
        assert_eq!(size(1599, 1440), None);
        assert_eq!(size(1190, 720), None);
        assert_eq!(size(1600, 1200), Some(Size::new(1600, 1172)));
    }
}
