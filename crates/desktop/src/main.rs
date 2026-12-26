//! pure-note 桌面外壳：进程内启动同一个 HTTP 服务，用 Tauri 窗口加载它。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pure_note_core::{DataDirLock, Settings, Store};
use pure_note_desktop::policy::Nav;
use pure_note_desktop::{close, menu, policy, window_state};
use pure_note_server::access::{bind_loopback, serve_many, BrowserAccess};
use pure_note_server::scheduler;
use pure_note_server::{spawn_trash_cleanup, AppState, DEFAULT_MAX_UPLOAD_BYTES};
use tauri::webview::{DownloadEvent, NewWindowResponse};
use tauri::{
    AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

#[derive(Default)]
struct Closing(AtomicBool);

struct Backend {
    _lock: DataDirLock,
    runtime: tokio::runtime::Runtime,
    dir: PathBuf,
    store: Arc<Store>,
    access: Arc<BrowserAccess>,
    stop: tokio::sync::watch::Sender<bool>,
    port: u16,
}

fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("PURE_NOTE_DATA") {
        return PathBuf::from(dir);
    }
    match std::env::var_os("HOME") {
        Some(home) => PathBuf::from(home).join("PureNote"),
        None => PathBuf::from("PureNote"),
    }
}

fn start_backend() -> Result<Backend, String> {
    let dir = data_dir();
    Settings::load(&dir).map_err(|e| e.to_string())?;
    let lock = DataDirLock::acquire(&dir).map_err(|e| e.to_string())?;
    let store = Arc::new(Store::open(&dir.join("pure-note.db")).map_err(|e| e.to_string())?);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("pure-note-server")
        .build()
        .map_err(|e| e.to_string())?;
    let access = Arc::new(BrowserAccess::new(
        dir.clone(),
        store.clone(),
        DEFAULT_MAX_UPLOAD_BYTES,
    ));
    let (stop, stop_rx) = tokio::sync::watch::channel(false);
    let listeners = runtime
        .block_on(bind_loopback(0))
        .map_err(|e| e.to_string())?;
    let port = listeners
        .first()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
        .ok_or_else(|| "无法取得窗口端口".to_string())?;
    let state = AppState::new(store.clone(), port).with_access(access.clone());
    let dir_for_server = dir.clone();
    let store_for_server = store.clone();
    runtime.spawn(async move {
        spawn_trash_cleanup(store_for_server.clone());
        scheduler::spawn_auto_backup(store_for_server, dir_for_server);
        let mut rx = stop_rx;
        serve_many(listeners, state, async move {
            let _ = rx.wait_for(|v| *v).await;
        })
        .await;
    });
    runtime.block_on(access.start_from_settings());
    Ok(Backend {
        _lock: lock,
        runtime,
        dir,
        store,
        access,
        stop,
        port,
    })
}

fn open_external(url: &str) {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(target_os = "macos"))]
    let program = "xdg-open";
    if let Err(e) = std::process::Command::new(program).arg(url).spawn() {
        eprintln!("打开外部链接失败：{e}");
    }
}

fn monitor_areas(app: &tauri::App) -> Vec<window_state::Area> {
    let Ok(monitors) = app.available_monitors() else {
        return Vec::new();
    };
    monitors
        .iter()
        .map(|m| {
            let area = m.work_area();
            let scale = m.scale_factor();
            window_state::Area {
                x: area.position.x as f64 / scale,
                y: area.position.y as f64 / scale,
                width: area.size.width as f64 / scale,
                height: area.size.height as f64 / scale,
            }
        })
        .collect()
}

fn current_state(window: &WebviewWindow) -> Option<window_state::WindowState> {
    if window.is_minimized().unwrap_or(false) {
        return None;
    }
    let scale = window.scale_factor().unwrap_or(1.0);
    let size = window.inner_size().ok()?;
    let position = window.outer_position().ok();
    Some(window_state::WindowState {
        width: size.width as f64 / scale,
        height: size.height as f64 / scale,
        x: position.map(|p| p.x as f64 / scale),
        y: position.map(|p| p.y as f64 / scale),
        maximized: window.is_maximized().unwrap_or(false),
    })
}

fn save_window_state(window: &WebviewWindow) {
    let app = window.app_handle();
    let Some(backend) = app.try_state::<Backend>() else {
        return;
    };
    let dir = backend.dir.clone();
    let Some(current) = current_state(window) else {
        return;
    };
    let merged = window_state::merge(window_state::load(&dir), current);
    if let Err(e) = window_state::save(&dir, &merged) {
        eprintln!("保存窗口状态失败：{e}");
    }
}

fn focus_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn fail_startup(app: &AppHandle, error: &str) {
    let message = policy::friendly_error(error);
    app.dialog()
        .message(message)
        .title("pure-note 无法启动")
        .kind(MessageDialogKind::Error)
        .blocking_show();
    std::process::exit(1);
}

fn eval_script(window: &WebviewWindow, script: &str) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    if window
        .eval_with_callback(script.to_string(), move |raw| {
            let _ = tx.send(raw);
        })
        .is_err()
    {
        return None;
    }
    rx.recv_timeout(Duration::from_secs(3)).ok()
}

fn ask_user(window: &WebviewWindow, reason: &str) -> bool {
    let text = format!("{reason}。\n\n现在关闭会丢失没保存的修改。");
    window
        .app_handle()
        .dialog()
        .message(text)
        .title("修改还没有保存")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "仍然关闭".to_string(),
            "返回继续编辑".to_string(),
        ))
        .blocking_show()
}

/// 返回 true 表示可以继续退出；false 表示用户选择返回继续编辑。
fn save_before_close(window: &WebviewWindow) -> bool {
    let Some(begun) = eval_script(window, close::BEGIN_SCRIPT) else {
        // 网页还在加载或已崩溃：没有可保存的内容。
        return true;
    };
    if !close::parse_begin(&begun) {
        return true;
    }
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        match eval_script(window, close::RESULT_SCRIPT) {
            Some(raw) => match close::parse_result(&raw) {
                close::CloseState::Done => return true,
                close::CloseState::Failed(message) => return ask_user(window, &message),
                close::CloseState::Pending => {}
            },
            None => return ask_user(window, "窗口没有响应"),
        }
        if Instant::now() >= deadline {
            return ask_user(window, "保存超时");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn finish_exit(window: &WebviewWindow) {
    let app = window.app_handle().clone();
    save_window_state(window);
    if let Some(backend) = app.try_state::<Backend>() {
        let _ = backend.stop.send(true);
        backend.runtime.block_on(backend.access.shutdown());
        std::thread::sleep(Duration::from_millis(200));
        let _ = backend.store.checkpoint();
    }
    app.exit(0);
}

fn request_close(window: &WebviewWindow) {
    let state = window.app_handle().state::<Closing>();
    if state.0.swap(true, Ordering::SeqCst) {
        return;
    }
    let window = window.clone();
    std::thread::spawn(move || {
        if save_before_close(&window) {
            finish_exit(&window);
        } else {
            window
                .app_handle()
                .state::<Closing>()
                .0
                .store(false, Ordering::SeqCst);
        }
    });
}

fn on_menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    let id = event.id().as_ref().to_string();
    if id == menu::QUIT {
        match app.get_webview_window("main") {
            Some(window) => request_close(&window),
            None => app.exit(0),
        }
    } else if let Some(cmd) = menu::command_for(&id) {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.eval(menu::command_script(cmd));
        }
    }
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    let backend = match start_backend() {
        Ok(backend) => backend,
        Err(e) => {
            fail_startup(&handle, &e);
            return Ok(());
        }
    };
    let port = backend.port;
    let dir = backend.dir.clone();
    app.manage(backend);

    let areas = monitor_areas(app);
    let saved = window_state::sanitize(window_state::load(&dir), &areas);
    let url = tauri::Url::parse(&format!("http://127.0.0.1:{port}"))?;
    let navigation_port = port;
    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
        .title("pure-note")
        .initialization_script("window.__PURE_NOTE_DESKTOP__ = true;")
        .inner_size(saved.width, saved.height)
        .min_inner_size(window_state::MIN_WIDTH, window_state::MIN_HEIGHT)
        .on_navigation(
            move |url| match policy::classify(url.as_str(), navigation_port) {
                Nav::Internal => true,
                Nav::External => {
                    open_external(url.as_str());
                    false
                }
                Nav::Block => false,
            },
        )
        .on_new_window(move |url, _features| {
            if policy::classify(url.as_str(), navigation_port) == Nav::External {
                open_external(url.as_str());
            }
            NewWindowResponse::Deny
        })
        .on_download(move |_webview, event| match event {
            DownloadEvent::Requested { url, .. } => {
                policy::allow_download(url.as_str(), navigation_port)
            }
            _ => true,
        });
    if let (Some(x), Some(y)) = (saved.x, saved.y) {
        builder = builder.position(x, y);
    }
    let window = builder.build()?;
    if saved.maximized {
        let _ = window.maximize();
    }
    let close_window = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            request_close(&close_window);
        }
    });
    app.set_menu(menu::build(app.handle())?)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            focus_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(Closing::default())
        .setup(|app| {
            if let Err(e) = setup(app) {
                eprintln!("桌面外壳启动失败：{e}");
            }
            Ok(())
        })
        .on_menu_event(on_menu_event)
        .build(tauri::generate_context!())
        .expect("构建 Tauri 应用失败")
        .run(|app, event| {
            if let RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    if let Some(window) = app.get_webview_window("main") {
                        api.prevent_exit();
                        request_close(&window);
                    }
                }
            }
        });
}
