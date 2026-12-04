use tauri::{
    menu::{Menu, MenuItem, MenuItemKind},
    AppHandle, Manager, WebviewWindowBuilder,
};

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(application)) = menu.items()?.first() {
        application.insert(
            &MenuItem::with_id(app, "rebuild", "Собрать...", true, None::<&str>)?,
            1,
        )?;
    }
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        if event.id() == "rebuild" {
            if let Err(error) = open_builder(app) {
                log::error!("Не удалось открыть окно сборки. {error}");
            }
        }
    });
    Ok(())
}

fn open_builder(app: &AppHandle) -> tauri::Result<()> {
    for label in ["builder", "main"] {
        if let Some(window) = app.get_webview_window(label) {
            if label == "builder" || !window.is_resizable()? {
                window.unminimize()?;
                return window.set_focus();
            }
        }
    }
    WebviewWindowBuilder::new(app, "builder", tauri::WebviewUrl::default())
        .title("Aruna")
        .inner_size(800., 600.)
        .resizable(false)
        .center()
        .build()?;
    Ok(())
}
