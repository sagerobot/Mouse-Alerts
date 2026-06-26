use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, PhysicalPosition};

fn show_box_at_cursor(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("box") {
        if let Ok(pos) = app.cursor_position() {
            // Offset so the Approve button isn't directly under the pointer.
            let _ = win.set_position(PhysicalPosition::new(
                (pos.x + 12.0) as i32,
                (pos.y + 12.0) as i32,
            ));
        }
        let _ = win.show();
        let _ = win.set_always_on_top(true);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let test_item = MenuItem::with_id(app, "test", "Test box", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&test_item, &quit_item])?;

            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "test" => show_box_at_cursor(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            // Hide the box on launch (config starts it hidden, but ensure it).
            if let Some(win) = app.get_webview_window("box") {
                let _ = win.hide();
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
