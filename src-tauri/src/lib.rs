mod desktop;
mod storage_paths;
mod tray_position;
mod workspace;

use tauri::{
    image::Image,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, Position, Size,
};

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[tauri::command]
fn open_devtools(app: tauri::AppHandle) -> Result<(), String> {
    app.get_webview_window("main")
        .ok_or_else(|| "Main window not found".to_string())?
        .open_devtools();
    Ok(())
}

/// 左键点击托盘图标：显隐主窗口。
///
/// 注意：最小化的窗口 `is_visible()` 仍返回 true，只看可见性会导致
/// 「最小化 → 点托盘 → 仍然最小化」的死循环。必须同时判断最小化状态：
/// - 可见且未最小化 → 隐藏（相当于收起到托盘）
/// - 不可见 或 已最小化 → 取消最小化 + 显示 + 聚焦
fn toggle_main_window(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };

    let is_visible = window.is_visible().unwrap_or(false);
    let is_minimized = window.is_minimized().unwrap_or(false);

    if is_visible && !is_minimized {
        let _ = window.hide();
    } else {
        // 先恢复再显示，否则窗口会停留在任务栏最小化态
        if is_minimized {
            let _ = window.unminimize();
        }
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if desktop::service_mode() {
        return;
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(desktop::DesktopState::default())
        .manage(tray_position::TrayLayout::default())
        .manage(workspace::WorkspaceState::default())
        .on_page_load(|webview, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Started {
                if let Err(error) = webview
                    .state::<workspace::WorkspaceState>()
                    .reset_page_sessions(webview.label())
                {
                    eprintln!("project session cleanup failed: {}", error.message);
                }
            }
        })
        .setup(|app| {
            let root =
                storage_paths::prepare_data_root(&std::env::current_exe()?).map_err(|error| {
                    std::io::Error::other(format!(
                        "无法写入程序目录下的 data 文件夹，请将软件移到可写目录后重试：{error}"
                    ))
                })?;
            desktop::setup(app)?;
            let window_icon = Image::from_bytes(include_bytes!("../icons/128x128.png"))?;
            for config in &app.config().app.windows {
                tauri::WebviewWindowBuilder::from_config(app, config)?
                    .icon(window_icon.clone())?
                    .data_directory(root.join("webview"))
                    .build()?;
            }
            let icon = Image::from_bytes(include_bytes!("../icons/32x32.png"))
                .expect("Failed to load tray icon");

            TrayIconBuilder::new()
                .icon(icon)
                .tooltip("Workspace · 项目知识库")
                .on_tray_icon_event(|tray, event| {
                    let scale = tray
                        .app_handle()
                        .get_webview_window("tray")
                        .and_then(|window| window.scale_factor().ok())
                        .unwrap_or(1.0);
                    let (rx, ry, rw, is_right) = match event {
                        TrayIconEvent::Click {
                            button,
                            button_state: MouseButtonState::Up,
                            rect,
                            ..
                        } => {
                            let (rx, ry) = match &rect.position {
                                Position::Physical(p) => (p.x as f64, p.y as f64),
                                Position::Logical(p) => (p.x * scale, p.y * scale),
                            };
                            let rw = match &rect.size {
                                Size::Physical(s) => s.width as f64,
                                Size::Logical(s) => s.width * scale,
                            };
                            (rx, ry, rw, matches!(button, MouseButton::Right))
                        }
                        _ => return,
                    };

                    if is_right {
                        if let Some(window) = tray.app_handle().get_webview_window("tray") {
                            let scale = window.scale_factor().unwrap_or(1.0);
                            // Never feed live window geometry back into the next popup size.
                            let height = window.state::<tray_position::TrayLayout>().height();
                            let mut size = tray_position::menu_size(scale, height);
                            let mut x = (rx + rw / 2.0) as i32 - size.width as i32 / 2;
                            let mut y = ry as i32 - size.height as i32;
                            if let Ok(monitors) = window.available_monitors() {
                                if let Some(monitor) = monitors.iter().find(|m| {
                                    let p = m.position();
                                    let s = m.size();
                                    rx >= p.x as f64
                                        && rx < p.x as f64 + s.width as f64
                                        && ry >= p.y as f64
                                        && ry < p.y as f64 + s.height as f64
                                }) {
                                    let (position, target_size) = tray_position::menu_placement(
                                        tauri::PhysicalPosition::new(rx, ry),
                                        rw,
                                        monitor.scale_factor(),
                                        height,
                                        *monitor.position(),
                                        *monitor.size(),
                                    );
                                    x = position.x;
                                    y = position.y;
                                    size = target_size;
                                }
                            }
                            let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
                            let _ = window.set_size(size);
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    } else {
                        toggle_main_window(tray.app_handle());
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "tray" {
                    api.prevent_close();
                    let _ = window.hide();
                } else if window.label() == "main" {
                    let state = window.state::<desktop::DesktopState>();
                    if state.close_guard_ready() {
                        api.prevent_close();
                        let _ = window.emit("desktop-close-requested", "close");
                    } else if state
                        .controller()
                        .and_then(|c| c.preferences())
                        .is_ok_and(|p| p.keep_tray)
                    {
                        api.prevent_close();
                        let _ = window.hide();
                    } else {
                        api.prevent_close();
                        window.app_handle().exit(0);
                    }
                }
            }
        })
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            greet,
            open_devtools,
            workspace::workspace_default_vault,
            workspace::workspace_request,
            desktop::desktop_request
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested {
                code: Some(0), api, ..
            } = event
            {
                let windows = app.webview_windows();
                if !windows.is_empty() {
                    // Let WebView2 release native windows before the last window ends the loop.
                    api.prevent_exit();
                    for window in windows.into_values() {
                        if let Err(error) = window.destroy() {
                            eprintln!("desktop window cleanup failed: {error}");
                        }
                    }
                }
            }
        });
}
