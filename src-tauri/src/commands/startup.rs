//! Команды начальной проверки приложения.

#[tauri::command]
#[specta::specta]
pub(super) fn startup_font_check_failed(fonts: tauri::State<crate::FontResources>) -> bool {
    fonts.failed()
}

#[cfg(all(feature = "e2e", not(test)))]
#[tauri::command]
#[specta::specta]
pub(super) async fn e2e_open_builder(app: tauri::AppHandle) -> Result<(), String> {
    crate::menu::open_builder(&app).map_err(|error| error.to_string())
}

#[cfg(all(feature = "e2e", not(test)))]
#[tauri::command]
#[specta::specta]
pub(super) async fn e2e_window_size(window: tauri::Window) -> Result<(u32, u32), String> {
    let scale = window.scale_factor().map_err(|error| error.to_string())?;
    let size = window
        .outer_size()
        .map_err(|error| error.to_string())?
        .to_logical(scale);
    Ok((size.width, size.height))
}

// При обычном запуске восстанавливаем читалку в основном окне.
#[tauri::command]
#[specta::specta]
pub(super) fn reader_window(window: tauri::Window) -> Result<(), String> {
    prepare_reader(&window).map_err(|error| {
        log::error!("Окно чтения: {error}");
        "Не удалось настроить окно чтения.".into()
    })
}

#[tauri::command]
#[specta::specta]
pub(super) fn launch_reader(window: tauri::Window, path: String) -> Result<(), String> {
    use tauri::{Manager as _, WebviewUrl, WebviewWindowBuilder};

    crate::read::named_package(std::path::Path::new(&path)).map_err(super::said)?;
    let app = window.app_handle();
    let label = if app.get_webview_window("reader").is_none() {
        "reader"
    } else {
        "reader-next"
    };
    let init =
        serde_json::to_string(&path).map_err(|_| "Не удалось передать путь к библиотеке.")?;
    let launch = || -> tauri::Result<()> {
        let reader = WebviewWindowBuilder::new(app, label, WebviewUrl::default())
            .title("Aruna")
            .visible(false)
            .initialization_script(format!("window.__ARUNA_READER_PACKAGE__ = {init};"))
            .build()?;
        if let Err(error) = prepare_reader(&reader.as_ref().window())
            .and_then(|()| reader.show())
            .and_then(|()| reader.set_focus())
        {
            let _ = reader.destroy();
            return Err(error);
        }
        // Закрываем прежние окна только после появления новой читалки.
        for old in ["main", "reader", "reader-next"] {
            if old != label && old != window.label() {
                if let Some(previous) = app.get_webview_window(old) {
                    if previous.is_resizable()? {
                        previous.destroy()?;
                    }
                }
            }
        }
        window.destroy()
    };
    launch().map_err(|error| {
        log::error!("Запуск читалки: {error}");
        "Не удалось открыть читалку.".into()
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
