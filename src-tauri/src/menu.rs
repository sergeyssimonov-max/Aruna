use tauri::{
    menu::{Menu, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu},
    AppHandle, Manager, WebviewWindowBuilder,
};

use tauri_specta::Event;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize, specta::Type, tauri_specta::Event)]
pub(crate) enum ReaderAction {
    Both,
    Text,
    Signs,
    Numbers,
    System,
    Light,
    Dark,
    SearchTree,
    Collapse,
    Reveal,
    Back,
    Forward,
    Bookmark,
    Bookmarks,
    Compare,
}

fn reader_menu(app: &AppHandle, menu: &Menu<tauri::Wry>) -> tauri::Result<()> {
    use ReaderAction::*;
    // В стандартном меню macOS сохраняем системную команду полноэкранного режима.
    let mut view = None;
    for item in menu.items()? {
        if let MenuItemKind::Submenu(sub) = item {
            if sub.text()? == "View" {
                sub.set_text("Вид")?;
                view = Some(sub);
                break;
            }
        }
    }
    let view = match view {
        Some(sub) => sub,
        None => {
            let sub = Submenu::new(app, "Вид", true)?;
            menu.append(&sub)?;
            sub
        }
    };
    let groups = [
        vec![
            (Both, "Клинопись и транслитерация", Some("CmdOrCtrl+1")),
            (Text, "Только транслитерация", Some("CmdOrCtrl+2")),
            (Signs, "Только клинопись", Some("CmdOrCtrl+3")),
            (Numbers, "Переключить нумерацию всех строк", None),
        ],
        vec![
            (SearchTree, "Найти в дереве…", Some("CmdOrCtrl+Shift+F")),
            (Collapse, "Свернуть все группы", None),
            (Reveal, "Показать рукопись в дереве", None),
        ],
        vec![
            (Back, "Назад", Some("CmdOrCtrl+[")),
            (Forward, "Вперед", Some("CmdOrCtrl+]")),
            (Bookmark, "Добавить закладку", Some("CmdOrCtrl+D")),
            (Bookmarks, "Закладки…", Some("CmdOrCtrl+Shift+D")),
            (
                Compare,
                "Открыть или закрыть вторую панель",
                Some("CmdOrCtrl+Shift+P"),
            ),
        ],
        vec![
            (System, "Тема как в системе", None),
            (Light, "Светлая тема", None),
            (Dark, "Темная тема", None),
        ],
    ];
    let mut at = 0;
    let mut actions = Vec::new();
    for group in groups {
        for (action, title, shortcut) in group {
            let item = MenuItem::new(app, title, true, shortcut)?;
            view.insert(&item, at)?;
            actions.push((item.id().clone(), action));
            at += 1;
        }
        view.insert(&PredefinedMenuItem::separator(app)?, at)?;
        at += 1;
    }
    app.on_menu_event(move |app, event| {
        if let Some((_, action)) = actions.iter().find(|(id, _)| id == event.id()) {
            if let Err(error) = action.emit(app) {
                log::error!("Меню читалки: {error}");
            }
        }
    });
    Ok(())
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(application)) = menu.items()?.first() {
        application.insert(
            &MenuItem::with_id(app, "rebuild", "Собрать...", true, None::<&str>)?,
            1,
        )?;
    }
    reader_menu(app, &menu)?;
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

pub(crate) fn open_builder(app: &AppHandle) -> tauri::Result<()> {
    for label in ["builder", "main"] {
        if let Some(window) = app.get_webview_window(label) {
            if !window.is_resizable()? {
                window.unminimize()?;
                return window.set_focus();
            }
        }
    }
    let label = if app.get_webview_window("builder").is_none() {
        "builder"
    } else {
        "main"
    };
    WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::default())
        .initialization_script("window.__ARUNA_BUILDER__ = true;")
        .title("Aruna")
        .inner_size(800., 600.)
        .resizable(false)
        .center()
        .build()?;
    Ok(())
}
