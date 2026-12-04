use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

const EVENT_MODE: &str = "yinjian://mode-changed";
const EVENT_CLEAR: &str = "yinjian://clear-requested";
const EVENT_NEW: &str = "yinjian://new-note-requested";
const EVENT_FOCUS: &str = "yinjian://focus-requested";
const EVENT_SAFE: &str = "yinjian://safe-mode";
const EVENT_REVEAL: &str = "yinjian://reveal-start";
const EVENT_REVEAL_END: &str = "yinjian://reveal-end";
const EVENT_CLIP_CLEARED: &str = "yinjian://clipboard-cleared";
const EVENT_CHECK_UPDATE: &str = "yinjian://check-update";

/// 按住查看的安全上限：松开事件万一丢失（切窗口/被别的钩子吞掉），最多亮这么久
const MAX_HOLD_SECONDS: u64 = 30;
/// 托盘菜单没有“按住”语义，固定展示这么久后自动隐藏
const TIMED_REVEAL_SECONDS: u64 = 5;

/// 多笔记快照文件名（配置目录下）；备份文件保存上一版，主文件损坏时兜底
const NOTES_FILE: &str = "notes.json";
const NOTES_BACKUP: &str = "notes.bak.json";
/// v1 的单笔记文件，仅在 notes.json 不存在时读取一次做迁移
const LEGACY_NOTE_FILE: &str = "note.json";
const LEGACY_NOTE_BACKUP: &str = "note.bak.json";
/// 改名前的 identifier，由近到远；新目录为空时依次回退读旧目录，避免升级丢数据
const LEGACY_IDENTIFIERS: [&str; 2] = ["com.vhxubo.veilnote", "com.blanknote.app"];
const NOTES_VERSION: u32 = 2;
/// 后台落盘间隔：崩溃时最多丢失这个时间窗内的输入
const NOTE_FLUSH_INTERVAL: Duration = Duration::from_millis(400);
/// 退出流程开始后，后台落盘线程不再访问 AppState
static SHUTDOWN: AtomicBool = AtomicBool::new(false);

/// 输入模式：普通（文字可见）/ 盲打（全透明）/ 伪装（显示等长替代文案）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum NoteMode {
    #[default]
    Plain,
    Blind,
    Mimic,
}

impl NoteMode {
    fn from_str(raw: &str) -> Self {
        match raw {
            "blind" => Self::Blind,
            "mimic" => Self::Mimic,
            _ => Self::Plain,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Blind => "blind",
            Self::Mimic => "mimic",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Plain => Self::Blind,
            Self::Blind => Self::Mimic,
            Self::Mimic => Self::Plain,
        }
    }
}

/// 单个笔记；`default` 让缺字段的旧文件仍可读
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct NoteEntry {
    id: String,
    /// 用户命名；空表示前端用「笔记 N」占位（不从正文推断，避免泄露内容）
    title: String,
    text: String,
    /// 这条笔记自己的展示模式（plain / blind / mimic），后端原样保存
    mode: String,
    created_at: u64,
    updated_at: u64,
}

/// 磁盘上的多笔记快照（v2）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct NotesSnapshot {
    version: u32,
    notes: Vec<NoteEntry>,
    active_id: String,
}

impl Default for NotesSnapshot {
    fn default() -> Self {
        Self {
            version: NOTES_VERSION,
            notes: Vec::new(),
            active_id: String::new(),
        }
    }
}

/// v1 单笔记文件结构，只用于迁移
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LegacyNoteSnapshot {
    text: String,
    updated_at: u64,
}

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
    /// 当前输入模式，托盘「切换模式」据此轮转
    mode: Mutex<NoteMode>,
    has_text: Mutex<bool>,
    shortcuts: Mutex<ShortcutSettings>,
    /// 前端推来的最新快照（内存），由后台线程原子写入磁盘
    notes: Mutex<NotesSnapshot>,
    /// 快照与磁盘不一致时置位，落盘成功后清除
    notes_dirty: AtomicBool,
    /// 是否正处在“查看原文”状态（按住期间 / 托盘定时查看期间）
    reveal_active: AtomicBool,
    /// 每次开始/结束查看都自增，过期的兜底线程不会再动窗口
    reveal_seq: AtomicU64,
    /// 开始查看前窗口本来就是隐藏的 → 松开后要重新隐藏
    reveal_restore_hidden: AtomicBool,
    /// 每次复制原文自增；旧的自动清除线程发现令牌变了就不再动手
    clipboard_seq: AtomicU64,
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
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str(&raw).map_err(|error| error.to_string()),
        Err(_) => {
            // 改名后首次启动：按由近到远回退读旧 identifier 的配置目录
            if let Some(parent) = path.parent() {
                for ident in LEGACY_IDENTIFIERS {
                    let legacy = parent.join(ident).join("shortcuts.json");
                    if let Ok(raw) = fs::read_to_string(legacy) {
                        if let Ok(settings) = serde_json::from_str::<ShortcutSettings>(&raw) {
                            return Ok(settings);
                        }
                    }
                }
            }
            Ok(ShortcutSettings::default())
        }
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

fn notes_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join(NOTES_FILE))
        .map_err(|error| error.to_string())
}

/// 原子落盘：先写临时文件并刷到磁盘，再替换正式文件。
/// 进程被强杀时磁盘上只会是「旧版」或「新版」完整文件，不会出现半截 JSON。
fn write_notes_at(dir: &Path, snapshot: &NotesSnapshot) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| error.to_string())?;

    let mut snapshot = snapshot.clone();
    snapshot.version = NOTES_VERSION;
    let raw = serde_json::to_vec(&snapshot).map_err(|error| error.to_string())?;
    let tmp = dir.join(format!("{NOTES_FILE}.tmp"));
    {
        let mut file = fs::File::create(&tmp).map_err(|error| error.to_string())?;
        file.write_all(&raw).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
    }

    // 覆盖前留一份上一版：主文件万一解析失败还能兜底恢复
    let path = dir.join(NOTES_FILE);
    if path.exists() {
        let _ = fs::copy(&path, dir.join(NOTES_BACKUP));
    }

    fs::rename(&tmp, &path).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        error.to_string()
    })
}

/// 修正外部手改留下的坏数据：重复/空 id 重新生成，activeId 指向不存在的笔记时回落到第一条
fn normalize_snapshot(mut snapshot: NotesSnapshot) -> NotesSnapshot {
    snapshot.version = NOTES_VERSION;
    let mut seen = std::collections::HashSet::new();
    for (index, note) in snapshot.notes.iter_mut().enumerate() {
        let id = note.id.trim().to_string();
        if id.is_empty() || !seen.insert(id.clone()) {
            note.id = format!("note-{}-{index}", note.updated_at);
            seen.insert(note.id.clone());
        } else {
            note.id = id;
        }
    }
    if !snapshot.notes.iter().any(|note| note.id == snapshot.active_id) {
        snapshot.active_id = snapshot
            .notes
            .first()
            .map(|note| note.id.clone())
            .unwrap_or_default();
    }
    snapshot
}

/// 读取顺序：notes.json → notes.bak.json → 旧版 note.json → 空快照
fn read_notes_at(dir: &Path) -> NotesSnapshot {
    for name in [NOTES_FILE, NOTES_BACKUP] {
        let Ok(raw) = fs::read_to_string(dir.join(name)) else {
            continue;
        };
        if let Ok(snapshot) = serde_json::from_str::<NotesSnapshot>(&raw) {
            return normalize_snapshot(snapshot);
        }
    }

    // 首次升级：把 v1 单笔记正文装成一条笔记，前端会拿到并写回 notes.json
    for name in [LEGACY_NOTE_FILE, LEGACY_NOTE_BACKUP] {
        let Ok(raw) = fs::read_to_string(dir.join(name)) else {
            continue;
        };
        if let Ok(legacy) = serde_json::from_str::<LegacyNoteSnapshot>(&raw) {
            let id = "legacy".to_string();
            return NotesSnapshot {
                version: NOTES_VERSION,
                notes: vec![NoteEntry {
                    id: id.clone(),
                    title: String::new(),
                    text: legacy.text,
                    // 旧版模式存在前端 localStorage，迁移过来时留空由前端补齐
                    mode: String::new(),
                    created_at: legacy.updated_at,
                    updated_at: legacy.updated_at,
                }],
                active_id: id,
            };
        }
    }

    NotesSnapshot::default()
}

fn write_notes_file(app: &AppHandle, snapshot: &NotesSnapshot) -> Result<(), String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|error| error.to_string())?;
    write_notes_at(&dir, snapshot)
}

fn read_notes_file(app: &AppHandle) -> NotesSnapshot {
    match app.path().app_data_dir() {
        Ok(dir) => {
            let snapshot = read_notes_at(&dir);
            if snapshot.notes.is_empty() {
                // 改名后首次启动：新目录还没笔记，按由近到远回退读旧 identifier 的目录
                if let Some(parent) = dir.parent() {
                    for ident in LEGACY_IDENTIFIERS {
                        let old = read_notes_at(&parent.join(ident));
                        if !old.notes.is_empty() {
                            log_debug(app, &format!("notes: 从旧标识目录 {ident} 迁移笔记"));
                            return old;
                        }
                    }
                }
            }
            snapshot
        }
        Err(error) => {
            log_debug(app, &format!("notes: 无法定位数据目录 {error}"));
            NotesSnapshot::default()
        }
    }
}

/// 把内存里的快照写入磁盘；没有改动时直接跳过
fn flush_notes(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    if !state.notes_dirty.swap(false, Ordering::SeqCst) {
        return Ok(());
    }
    let snapshot = state
        .notes
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    match write_notes_file(app, &snapshot) {
        Ok(()) => {
            log_debug(
                app,
                &format!(
                    "notes: saved {} notes / {} chars",
                    snapshot.notes.len(),
                    snapshot
                        .notes
                        .iter()
                        .map(|note| note.text.chars().count())
                        .sum::<usize>()
                ),
            );
            Ok(())
        }
        Err(error) => {
            // 写失败保留脏标记，下个周期重试
            state.notes_dirty.store(true, Ordering::SeqCst);
            log_debug(app, &format!("notes: save failed {error}"));
            Err(error)
        }
    }
}

/// 仅调试构建：把快捷键注册/触发结果追加到配置目录的 debug.log，方便定位“按了没反应”
fn log_debug(app: &AppHandle, message: &str) {
    #[cfg(debug_assertions)]
    {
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
    if let Ok(mut mode) = app.state::<AppState>().mode.lock() {
        *mode = NoteMode::Blind;
    }
    // 一键安全也要把当前文本落盘，避免隐藏窗口后进程被强杀丢内容
    let _ = flush_notes(app);
    // 已经整体清空了，作废还在排队的自动清除任务
    app.state::<AppState>()
        .clipboard_seq
        .fetch_add(1, Ordering::SeqCst);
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
    let mut mode = state.mode.lock().map_err(|error| error.to_string())?;
    *mode = NoteMode::from_str(&note_mode);
    let mut text_flag = state.has_text.lock().map_err(|error| error.to_string())?;
    *text_flag = has_text;
    Ok(())
}

#[tauri::command]
fn set_mode(state: State<'_, AppState>, note_mode: String) -> Result<(), String> {
    let mut mode = state.mode.lock().map_err(|error| error.to_string())?;
    *mode = NoteMode::from_str(&note_mode);
    Ok(())
}

/// 启动时读回全部笔记（含备份兜底与 v1 迁移）
#[tauri::command]
fn load_notes(app: AppHandle) -> Result<NotesSnapshot, String> {
    let snapshot = read_notes_file(&app);
    log_debug(
        &app,
        &format!(
            "notes: load {} notes, active={}",
            snapshot.notes.len(),
            snapshot.active_id
        ),
    );
    Ok(snapshot)
}

/// 笔记文件路径，设置面板里展示，方便用户手动备份/找回
#[tauri::command]
fn notes_path(app: AppHandle) -> Result<String, String> {
    Ok(notes_file(&app)?.display().to_string())
}

/// 每次改动只把整份快照推给内存（很轻），真正落盘交给后台线程
#[tauri::command]
fn notes_draft(
    state: State<'_, AppState>,
    notes: Vec<NoteEntry>,
    active_id: String,
) -> Result<(), String> {
    let mut current = state.notes.lock().map_err(|error| error.to_string())?;
    if current.notes != notes || current.active_id != active_id {
        *current = NotesSnapshot {
            version: NOTES_VERSION,
            notes,
            active_id,
        };
        state.notes_dirty.store(true, Ordering::SeqCst);
    }
    Ok(())
}

/// 立即保存：窗口失焦、页面隐藏、切换 tab 等关键时刻调用
#[tauri::command]
fn save_notes(
    app: AppHandle,
    state: State<'_, AppState>,
    notes: Vec<NoteEntry>,
    active_id: String,
) -> Result<(), String> {
    {
        let mut current = state.notes.lock().map_err(|error| error.to_string())?;
        *current = NotesSnapshot {
            version: NOTES_VERSION,
            notes,
            active_id,
        };
    }
    state.notes_dirty.store(true, Ordering::SeqCst);
    flush_notes(&app)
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

/// 用 write_secret 写入，尽量避免原文进入剪贴板历史。
///
/// `clear_after_seconds > 0` 时再挂一个定时清除：到点后先读回剪贴板，
/// 只有内容仍然是这次写进去的原文才清空 —— 用户中途复制了别的文本、
/// 图片或文件，都不会被误删。
#[tauri::command]
fn copy_to_clipboard(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    clear_after_seconds: u64,
) -> Result<(), String> {
    app.clipboard()
        .write_secret(text.clone())
        .map_err(|error| error.to_string())?;

    // 每次复制都换一个令牌：连续复制时只有最后一次的清除任务有效
    let seq = state.clipboard_seq.fetch_add(1, Ordering::SeqCst) + 1;
    if clear_after_seconds == 0 {
        log_debug(&app, "clipboard: 已写入，未开启自动清除");
        return Ok(());
    }

    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(clear_after_seconds));
        clear_clipboard_if_unchanged(&handle, seq, &text);
    });
    log_debug(
        &app,
        &format!("clipboard: 已写入，{clear_after_seconds}s 后自动清除 seq={seq}"),
    );
    Ok(())
}

/// Windows 剪贴板会把 `\n` 存成 `\r\n`，比较前统一去掉 `\r` 再比
fn same_clipboard_text(current: &str, written: &str) -> bool {
    fn normalize(value: &str) -> String {
        value.replace('\r', "")
    }
    normalize(current) == normalize(written)
}

/// 到点收尾：令牌过期、读不到内容、内容已被替换时都放弃清除，宁可不清也不误删
fn clear_clipboard_if_unchanged(app: &AppHandle, seq: u64, written: &str) {
    if app.state::<AppState>().clipboard_seq.load(Ordering::SeqCst) != seq {
        log_debug(app, &format!("clipboard: seq={seq} 已过期，跳过清除"));
        return;
    }

    let current = match app.clipboard().read_text() {
        Ok(value) => value,
        // 剪贴板里是图片/文件，或系统拒绝读取：无法确认是我们写的，直接放过
        Err(error) => {
            log_debug(app, &format!("clipboard: 读取失败，跳过清除 {error}"));
            return;
        }
    };

    if !same_clipboard_text(&current, written) {
        log_debug(app, "clipboard: 内容已变化，跳过清除");
        return;
    }

    match app.clipboard().clear() {
        Ok(()) => {
            log_debug(app, "clipboard: 已自动清除");
            let _ = app.emit(EVENT_CLIP_CLEARED, ());
        }
        Err(error) => log_debug(app, &format!("clipboard: 清除失败 {error}")),
    }
}

#[tauri::command]
fn clear_clipboard(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.clipboard_seq.fetch_add(1, Ordering::SeqCst);
    app.clipboard().clear().map_err(|error| error.to_string())
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            sync_state,
            set_mode,
            get_shortcuts,
            update_shortcuts,
            load_notes,
            notes_path,
            notes_draft,
            save_notes,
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
                eprintln!("[yinjian] 全局快捷键注册失败: {error}");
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
                        // 关窗前先落盘，隐藏窗口后 WebView 仍存活但别留悬念
                        let _ = flush_notes(window.app_handle());
                        let _ = window.hide();
                    }
                });
            }

            // 后台落盘：前端只把快照推内存，这里定时原子写文件。
            // 进程被强杀时最多丢一个间隔内的输入；正常退出由 RunEvent::Exit 补一次。
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(NOTE_FLUSH_INTERVAL);
                    if SHUTDOWN.load(Ordering::SeqCst) {
                        break;
                    }
                    let _ = flush_notes(&handle);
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
            let toggle_mode_item = MenuItem::with_id(
                app,
                "toggle_mode",
                "切换模式（普通 / 盲打 / 伪装）",
                true,
                None::<&str>,
            )?;
            let new_note_item = MenuItem::with_id(app, "new_note", "新建笔记", true, None::<&str>)?;
            let clear_item =
                MenuItem::with_id(app, "clear", "清空当前笔记", true, None::<&str>)?;
            let safe_item = MenuItem::with_id(app, "safe", "一键安全", true, None::<&str>)?;
            let check_update_item =
                MenuItem::with_id(app, "check_update", "检查更新", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出应用", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[
                    &show_hide_item,
                    &peek_item,
                    &toggle_mode_item,
                    &new_note_item,
                    &clear_item,
                    &safe_item,
                    &check_update_item,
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
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_window(tray.app_handle().clone());
                    }
                })
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show_hide" => toggle_window(app),
                    "peek" => start_reveal(app, false),
                    "toggle_mode" => {
                        let state = app.state::<AppState>();
                        let next = {
                            let mut mode = match state.mode.lock() {
                                Ok(guard) => guard,
                                Err(_) => return,
                            };
                            let next = mode.next();
                            *mode = next;
                            next
                        };
                        let _ = app.emit(EVENT_MODE, next.as_str());
                    }
                    "new_note" => {
                        let _ = app.emit(EVENT_NEW, ());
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
                    "check_update" => {
                        // 托盘里点检查更新时先把窗口亮出来，否则结果看不见
                        reveal_window(app);
                        let _ = app.emit(EVENT_CHECK_UPDATE, ());
                    }
                    "quit" => {
                        // 退出前把最后一份草稿写下去，正常关闭不丢字
                        let _ = flush_notes(app);
                        app.exit(0);
                    }
                    _ => {}
                })
                .build(app)?;

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building YinJian");

    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            // 正常退出：先停后台线程，再补一次全量保存
            SHUTDOWN.store(true, Ordering::SeqCst);
            let _ = flush_notes(handle);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("yinjian-{name}-{stamp}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn note(id: &str, text: &str) -> NoteEntry {
        NoteEntry {
            id: id.to_string(),
            title: String::new(),
            text: text.to_string(),
            mode: "plain".to_string(),
            created_at: 1,
            updated_at: 1,
        }
    }

    fn snapshot(notes: Vec<NoteEntry>, active: &str) -> NotesSnapshot {
        NotesSnapshot {
            version: NOTES_VERSION,
            notes,
            active_id: active.to_string(),
        }
    }

    #[test]
    fn notes_roundtrip_keeps_unicode_and_newlines() {
        let dir = temp_dir("roundtrip");
        let text = "第一行\n第二行\n\ttab 和 emoji 🚀";
        let mut mimic = note("b", "第二条");
        mimic.mode = "mimic".to_string();
        let written = snapshot(vec![note("a", text), mimic], "b");
        write_notes_at(&dir, &written).expect("write");

        let loaded = read_notes_at(&dir);
        assert_eq!(loaded.version, NOTES_VERSION);
        assert_eq!(loaded.notes.len(), 2);
        assert_eq!(loaded.notes[0].text, text);
        assert_eq!(loaded.notes[1].text, "第二条");
        assert_eq!(loaded.notes[1].mode, "mimic", "每条笔记的模式要原样保存");
        assert_eq!(loaded.active_id, "b");
        assert!(
            !dir.join(format!("{NOTES_FILE}.tmp")).exists(),
            "临时文件应已替换"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn note_without_mode_field_still_loads() {
        let dir = temp_dir("no-mode");
        // v2 早期文件没有 mode 字段：serde default 兜成空串，由前端补默认模式
        fs::write(
            dir.join(NOTES_FILE),
            r#"{"version":2,"activeId":"a","notes":[{"id":"a","text":"正文"}]}"#,
        )
        .expect("write");
        let loaded = read_notes_at(&dir);
        assert_eq!(loaded.notes.len(), 1);
        assert_eq!(loaded.notes[0].text, "正文");
        assert_eq!(loaded.notes[0].mode, "");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn notes_backup_restores_previous_version() {
        let dir = temp_dir("backup");
        write_notes_at(&dir, &snapshot(vec![note("a", "第一版")], "a")).expect("write v1");
        write_notes_at(&dir, &snapshot(vec![note("a", "第二版")], "a")).expect("write v2");

        // 备份文件里保留上一版
        let backup: NotesSnapshot =
            serde_json::from_str(&fs::read_to_string(dir.join(NOTES_BACKUP)).expect("read bak"))
                .expect("parse bak");
        assert_eq!(backup.notes[0].text, "第一版");

        // 主文件损坏（例如被外部程序写坏）时回退到备份
        fs::write(dir.join(NOTES_FILE), "not json at all").expect("corrupt main");
        assert_eq!(read_notes_at(&dir).notes[0].text, "第一版");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn notes_missing_file_is_empty() {
        let dir = temp_dir("missing");
        let loaded = read_notes_at(&dir);
        assert!(loaded.notes.is_empty());
        assert_eq!(loaded.version, NOTES_VERSION);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_single_note_is_migrated() {
        let dir = temp_dir("legacy");
        fs::write(
            dir.join(LEGACY_NOTE_FILE),
            r#"{"version":1,"text":"旧版正文","updatedAt":12345}"#,
        )
        .expect("write legacy");

        let loaded = read_notes_at(&dir);
        assert_eq!(loaded.notes.len(), 1);
        assert_eq!(loaded.notes[0].text, "旧版正文");
        assert_eq!(loaded.notes[0].updated_at, 12345);
        assert_eq!(loaded.active_id, loaded.notes[0].id);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn snapshot_repairs_duplicate_ids_and_bad_active() {
        let raw = NotesSnapshot {
            version: 1,
            notes: vec![note("相同", "一"), note("相同", "二"), note("", "三")],
            active_id: "不存在".to_string(),
        };
        let fixed = normalize_snapshot(raw);
        assert_eq!(fixed.version, NOTES_VERSION);
        assert_eq!(fixed.active_id, fixed.notes[0].id);

        let mut ids: Vec<&str> = fixed.notes.iter().map(|item| item.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), fixed.notes.len(), "id 必须唯一");
        assert!(fixed.notes.iter().all(|item| !item.id.is_empty()));
        assert_eq!(fixed.notes[1].text, "二", "修正 id 不应改正文顺序");
    }

    #[test]
    fn clipboard_text_compare_ignores_crlf() {
        // Windows 读回来的换行是 \r\n，写入时是 \n，不能因此判定“内容变了”
        assert!(same_clipboard_text("第一行\r\n第二行", "第一行\n第二行"));
        assert!(same_clipboard_text("abc", "abc"));
        // 用户后来复制了别的内容 → 不清除
        assert!(!same_clipboard_text("别的文本", "第一行\n第二行"));
        assert!(!same_clipboard_text("abc", "abcd"));
    }

    #[test]
    fn note_mode_cycles_and_parses() {
        assert_eq!(NoteMode::from_str("plain"), NoteMode::Plain);
        assert_eq!(NoteMode::from_str("blind"), NoteMode::Blind);
        assert_eq!(NoteMode::from_str("mimic"), NoteMode::Mimic);
        assert_eq!(NoteMode::from_str("unknown"), NoteMode::Plain);
        assert_eq!(NoteMode::Plain.next(), NoteMode::Blind);
        assert_eq!(NoteMode::Blind.next(), NoteMode::Mimic);
        assert_eq!(NoteMode::Mimic.next(), NoteMode::Plain);
    }
}
