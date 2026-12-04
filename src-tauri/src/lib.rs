use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

const EVENT_MODE: &str = "blanknote://mode-changed";
const EVENT_CLEAR: &str = "blanknote://clear-requested";
const EVENT_FOCUS: &str = "blanknote://focus-requested";
const EVENT_SAFE: &str = "blanknote://safe-mode";
const EVENT_REVEAL: &str = "blanknote://reveal-start";
const EVENT_REVEAL_END: &str = "blanknote://reveal-end";

/// 按住查看的安全上限：松开事件万一丢失（切窗口/被别的钩子吞掉），最多亮这么久
const MAX_HOLD_SECONDS: u64 = 30;
/// 托盘菜单没有“按住”语义，固定展示这么久后自动隐藏
const TIMED_REVEAL_SECONDS: u64 = 5;

/// `default` 让旧版 shortcuts.json 缺少字段时仍能加载
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortcutSettings {
    pub toggle: String,
    pub safe: String,
    /// 按住查看原文：按下显示全部原文，松开立即隐藏
    pub peek: String,
}

impl Default for ShortcutSettings {
    fn default() -> Self {
        Self {
            toggle: "Alt+Shift+B".to_string(),
            safe: "Ctrl+Shift+H".to_string(),
            peek: "Alt+Shift+P".to_string(),
        }
    }
}

#[derive(Default)]
struct AppState {
    mimic: Mutex<bool>,
    has_text: Mutex<bool>,
    shortcuts: Mutex<ShortcutSettings>,
    /// 是否正处在“查看原文”状态（按住期间 / 托盘定时查看期间）
    reveal_active: AtomicBool,
    /// 每次开始/结束查看都自增，过期的兜底线程不会再动窗口
    reveal_seq: AtomicU64,
    /// 开始查看前窗口本来就是隐藏的 → 松开后要重新隐藏
    reveal_restore_hidden: AtomicBool,
}

#[derive(Clone, Copy)]
enum ShortcutAction {
    Toggle,
    Safe,
    Reveal,
}

#[derive(Clone, Serialize)]
struct RevealPayload {
    /// true = 按住查看（松开即隐藏）；false = 定时查看（托盘菜单）
    hold: bool,
}

fn shortcut_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("shortcuts.json"))
        .map_err(|error| error.to_string())
}

fn load_shortcuts(app: &AppHandle) -> Result<ShortcutSettings, String> {
    let path = shortcut_file(app)?;
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw).map_err(|error| error.to_string()),
        Err(_) => Ok(ShortcutSettings::default()),
    }
}

fn save_shortcuts(app: &AppHandle, settings: &ShortcutSettings) -> Result<(), String> {
    let path = shortcut_file(app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let raw = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    fs::write(path, raw).map_err(|error| error.to_string())
}

/// 仅调试构建：把快捷键注册/触发结果追加到配置目录的 debug.log，方便定位“按了没反应”
fn log_debug(app: &AppHandle, message: &str) {
    #[cfg(debug_assertions)]
    {
        use std::io::Write;
        if let Ok(dir) = app.path().app_config_dir() {
            let _ = fs::create_dir_all(&dir);
            if let Ok(mut file) = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("debug.log"))
            {
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_millis())
                    .unwrap_or(0);
                let _ = writeln!(file, "[{stamp}] {message}");
            }
        }
    }
    #[cfg(not(debug_assertions))]
    let _ = (app, message);
}

fn set_top(app: &AppHandle, on: bool) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_always_on_top(on);
    }
}

/// 结束查看：收起覆盖层、取消置顶，返回“原本是否需要重新隐藏窗口”
fn take_reveal(app: &AppHandle) -> Option<bool> {
    let state = app.state::<AppState>();
    if !state.reveal_active.swap(false, Ordering::SeqCst) {
        return None;
    }
    state.reveal_seq.fetch_add(1, Ordering::SeqCst);
    set_top(app, false);
    let _ = app.emit(EVENT_REVEAL_END, ());
    Some(state.reveal_restore_hidden.swap(false, Ordering::SeqCst))
}

/// 松开快捷键 / 超时：立即隐藏覆盖层；窗口原本是隐藏的，就重新隐藏
fn end_reveal(app: &AppHandle, reason: &str) {
    if let Some(restore_hidden) = take_reveal(app) {
        if restore_hidden {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
        }
        log_debug(
            app,
            &format!("reveal: end by {reason} restore_hidden={restore_hidden}"),
        );
    }
}

/// 开始查看：窗口没显示就先亮出来，再通知前端绘制原文覆盖层
fn start_reveal(app: &AppHandle, hold: bool) {
    let state = app.state::<AppState>();
    // 连续按下（例如连击）不重置状态，避免把“原本隐藏”记成“原本可见”
    if state.reveal_active.swap(true, Ordering::SeqCst) {
        log_debug(app, "reveal: already active, ignore");
        return;
    }

    let window_visible = app
        .get_webview_window("main")
        .map(|window| {
            window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false)
        })
        .unwrap_or(false);
    state
        .reveal_restore_hidden
        .store(!window_visible, Ordering::SeqCst);
    let seq = state.reveal_seq.fetch_add(1, Ordering::SeqCst) + 1;

    if !reveal_window(app) {
        state.reveal_active.store(false, Ordering::SeqCst);
        return;
    }
    // 置顶保证“偷看”时不被前台窗口压住
    set_top(app, true);
    let _ = app.emit(EVENT_REVEAL, RevealPayload { hold });
    log_debug(
        app,
        &format!(
            "reveal: start hold={hold} seq={seq} restore_hidden={}",
            !window_visible
        ),
    );

    // 兜底：松开事件丢失时也能自动收起
    let limit = if hold {
        MAX_HOLD_SECONDS
    } else {
        TIMED_REVEAL_SECONDS
    };
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(limit));
        if handle.state::<AppState>().reveal_seq.load(Ordering::SeqCst) != seq {
            log_debug(&handle, &format!("reveal: expired seq={seq}"));
            return;
        }
        end_reveal(&handle, "timeout");
    });
}

/// 窗口被挪到屏幕外时（换显示器/分辨率变化）拉回主屏中心
fn ensure_on_screen(window: &tauri::WebviewWindow) -> bool {
    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return false;
    };
    let monitors = window.available_monitors().unwrap_or_default();
    let (left, top) = (position.x, position.y);
    let (right, bottom) = (left + size.width as i32, top + size.height as i32);
    let on_screen = monitors.iter().any(|monitor| {
        let origin = monitor.position();
        let area = monitor.size();
        let (mx, my) = (origin.x + area.width as i32, origin.y + area.height as i32);
        left < mx - 80 && right > origin.x + 80 && top < my - 80 && bottom > origin.y + 80
    });
    if !on_screen {
        let _ = window.center();
    }
    !on_screen
}

/// 统一的“把窗口亮出来”：最小化/隐藏两种状态都要能恢复并置前
fn reveal_window(app: &AppHandle) -> bool {
    let Some(window) = app.get_webview_window("main") else {
        return false;
    };
    let _ = window.unminimize();
    let shown = window.show();
    let recentered = ensure_on_screen(&window);
    let _ = window.set_focus();
    let _ = app.emit(EVENT_FOCUS, ());
    log_debug(
        app,
        &format!(
            "reveal: show_ok={} visible={:?} minimized={:?} focused={:?} recentered={} pos={:?} size={:?}",
            shown.is_ok(),
            window.is_visible(),
            window.is_minimized(),
            window.is_focused(),
            recentered,
            window.outer_position(),
            window.outer_size()
        ),
    );
    true
}

fn toggle_window(app: &AppHandle) {
    // 正在查看原文时先收起覆盖层，窗口显示/隐藏交给下面的切换逻辑
    let _ = take_reveal(app);
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false) {
            let _ = window.hide();
        } else {
            reveal_window(app);
        }
    }
}

fn safe_mode(app: &AppHandle) {
    let _ = take_reveal(app);
    if let Ok(mut mimic) = app.state::<AppState>().mimic.lock() {
        *mimic = false;
    }
    let _ = app.clipboard().clear();
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    let _ = app.emit(EVENT_SAFE, ());
}

fn bind_shortcuts(app: &AppHandle, settings: &ShortcutSettings) -> Result<(), String> {
    let shortcuts = app.global_shortcut();
    // 逐条注册：某条被占用时其余仍然生效，最后把第一条错误返回给调用方
    let bindings: [(String, ShortcutAction); 3] = [
        (settings.toggle.clone(), ShortcutAction::Toggle),
        (settings.safe.clone(), ShortcutAction::Safe),
        (settings.peek.clone(), ShortcutAction::Reveal),
    ];

    let mut first_error: Option<String> = None;
    for (accelerator, action) in bindings {
        let label = accelerator.clone();
        let result = shortcuts.on_shortcut(accelerator.as_str(), move |handle, _shortcut, event| {
            let pressed = event.state == ShortcutState::Pressed;
            match action {
                ShortcutAction::Reveal => {
                    if pressed {
                        log_debug(handle, &format!("shortcut pressed: {label}"));
                        start_reveal(handle, true);
                    } else {
                        log_debug(handle, &format!("shortcut released: {label}"));
                        end_reveal(handle, "release");
                    }
                }
                ShortcutAction::Toggle => {
                    if pressed {
                        log_debug(handle, &format!("shortcut pressed: {label}"));
                        toggle_window(handle);
                    }
                }
                ShortcutAction::Safe => {
                    if pressed {
                        log_debug(handle, &format!("shortcut pressed: {label}"));
                        safe_mode(handle);
                    }
                }
            }
        });
        if let Err(error) = result {
            log_debug(app, &format!("shortcut 注册失败 {accelerator}: {error}"));
            first_error.get_or_insert_with(|| format!("{accelerator}: {error}"));
        } else {
            log_debug(app, &format!("shortcut 注册成功 {accelerator}"));
        }
    }

    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[tauri::command]
fn sync_state(state: State<'_, AppState>, note_mode: String, has_text: bool) -> Result<(), String> {
    let mut mimic = state.mimic.lock().map_err(|error| error.to_string())?;
    *mimic = note_mode == "mimic";
    let mut text_flag = state.has_text.lock().map_err(|error| error.to_string())?;
    *text_flag = has_text;
    Ok(())
}

#[tauri::command]
fn set_mode(state: State<'_, AppState>, note_mode: String) -> Result<(), String> {
    let mut mimic = state.mimic.lock().map_err(|error| error.to_string())?;
    *mimic = note_mode == "mimic";
    Ok(())
}

#[tauri::command]
fn get_shortcuts(state: State<'_, AppState>) -> Result<ShortcutSettings, String> {
    Ok(state
        .shortcuts
        .lock()
        .map_err(|error| error.to_string())?
        .clone())
}

#[tauri::command]
fn update_shortcuts(
    app: AppHandle,
    state: State<'_, AppState>,
    toggle: String,
    safe: String,
    peek: String,
) -> Result<(), String> {
    let next = ShortcutSettings {
        toggle: toggle.trim().to_string(),
        safe: safe.trim().to_string(),
        peek: peek.trim().to_string(),
    };
    if next.toggle.is_empty() || next.safe.is_empty() || next.peek.is_empty() {
        return Err("快捷键不能为空".to_string());
    }

    let previous = state
        .shortcuts
        .lock()
        .map_err(|error| error.to_string())?
        .clone();

    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();

    if let Err(error) = bind_shortcuts(&app, &next) {
        let _ = bind_shortcuts(&app, &previous);
        let mut current = state.shortcuts.lock().map_err(|error| error.to_string())?;
        *current = previous;
        return Err(error);
    }

    let mut current = state.shortcuts.lock().map_err(|error| error.to_string())?;
    *current = next.clone();
    drop(current);
    save_shortcuts(&app, &next)
}

#[tauri::command]
fn show_window(app: AppHandle) {
    let _ = take_reveal(&app);
    reveal_window(&app);
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    let _ = take_reveal(&app);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}

#[tauri::command]
fn toggle_window_command(app: AppHandle) {
    toggle_window(&app);
}

/// 设置面板「试用」/ 托盘菜单入口：定时查看，几秒后自动收起
#[tauri::command]
fn reveal_now(app: AppHandle) {
    start_reveal(&app, false);
}

/// 前端主动收起覆盖层（例如窗口失焦）
#[tauri::command]
fn end_reveal_command(app: AppHandle) {
    end_reveal(&app, "frontend");
}

/// 用 write_secret 写入，尽量避免原文进入剪贴板历史
#[tauri::command]
fn copy_to_clipboard(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard()
        .write_secret(text)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn clear_clipboard(app: AppHandle) -> Result<(), String> {
    app.clipboard().clear().map_err(|error| error.to_string())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            sync_state,
            set_mode,
            get_shortcuts,
            update_shortcuts,
            show_window,
            hide_window,
            toggle_window_command,
            reveal_now,
            end_reveal_command,
            copy_to_clipboard,
            clear_clipboard,
        ])
        .setup(|app| {
            let settings = load_shortcuts(app.handle())?;
            {
                let app_state = app.state::<AppState>();
                let mut current = app_state
                    .shortcuts
                    .lock()
                    .map_err(|error| error.to_string())?;
                *current = settings.clone();
            }
            // 快捷键被其他程序占用时不阻塞启动，托盘菜单仍可用
            if let Err(error) = bind_shortcuts(app.handle(), &settings) {
                eprintln!("[blanknote] 全局快捷键注册失败: {error}");
            }
            log_debug(
                app.handle(),
                &format!(
                    "startup shortcuts toggle={} safe={} peek={}",
                    settings.toggle, settings.safe, settings.peek
                ),
            );

            // 关闭按钮：隐藏到托盘，真正退出走托盘菜单
            if let Some(window) = app.get_webview_window("main") {
                let window = window.clone();
                window.clone().on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = take_reveal(window.app_handle());
                        let _ = window.hide();
                    }
                });
            }

            let show_hide_item =
                MenuItem::with_id(app, "show_hide", "显示 / 隐藏窗口", true, None::<&str>)?;
            let peek_item = MenuItem::with_id(
                app,
                "peek",
                format!("查看原文（{TIMED_REVEAL_SECONDS} 秒后自动隐藏）"),
                true,
                None::<&str>,
            )?;
            let toggle_mode_item =
                MenuItem::with_id(app, "toggle_mode", "切换盲打 / 伪装模式", true, None::<&str>)?;
            let clear_item = MenuItem::with_id(app, "clear", "清空内容", true, None::<&str>)?;
            let safe_item = MenuItem::with_id(app, "safe", "一键安全", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出应用", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[
                    &show_hide_item,
                    &peek_item,
                    &toggle_mode_item,
                    &clear_item,
                    &safe_item,
                    &quit_item,
                ],
            )?;

            let icon = app
                .default_window_icon()
                .ok_or("missing default window icon")?
                .clone();

            let _tray = TrayIconBuilder::new()
                .icon(icon)
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show_hide" => toggle_window(app),
                    "peek" => start_reveal(app, false),
                    "toggle_mode" => {
                        let state = app.state::<AppState>();
                        let next = {
                            let mut mimic = match state.mimic.lock() {
                                Ok(guard) => guard,
                                Err(_) => return,
                            };
                            *mimic = !*mimic;
                            if *mimic { "mimic" } else { "blind" }
                        };
                        let _ = app.emit(EVENT_MODE, next);
                    }
                    "clear" => {
                        let state = app.state::<AppState>();
                        if let Ok(has_text) = state.has_text.lock() {
                            if *has_text {
                                let _ = app.emit(EVENT_CLEAR, ());
                            }
                        };
                    }
                    "safe" => safe_mode(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running BlankNote");
}
