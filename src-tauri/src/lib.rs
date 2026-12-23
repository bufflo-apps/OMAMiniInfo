use omaminiinfo_core::*;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;
use tauri::{Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow};

struct Inner {
    settings: Settings,
    prev_cpu: Option<(u64, u64)>,
    prev_net: Option<(u64, u64, Instant)>,
    gpu_cache: Option<(Option<f64>, Option<f64>, Instant)>,
    last_pos_save: Option<Instant>,
    pos_save_pending: bool,
    expanded: bool,
    ignore_applied: bool,
}

struct AppState(Mutex<Inner>);

fn data_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".local/share/omaminiinfo")
}

fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

fn load_settings() -> Settings {
    let mut s: Settings = std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    s.clamp();
    // Autostart truth is the .desktop file, not the saved flag.
    s.autostart = autostart_path()
        .map(|p| {
            std::fs::read_to_string(p)
                .map(|c| autostart_is_enabled(&c))
                .unwrap_or(false)
        })
        .unwrap_or(false);
    s
}

fn save_settings_file(s: &Settings) {
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(t) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(settings_path(), t);
    }
}

fn autostart_path() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    Some(PathBuf::from(home).join(".config/autostart/omaminiinfo.desktop"))
}

fn exec_path() -> String {
    if let Ok(appimage) = std::env::var("APPIMAGE") {
        if !appimage.is_empty() {
            return appimage;
        }
    }
    std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "omaminiinfo".into())
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn hwmon_temps() -> Vec<(String, i64)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/hwmon") else {
        return out;
    };
    for e in entries.flatten() {
        let dir = e.path();
        let name = read(&dir.join("name").to_string_lossy()).trim().to_string();
        let Ok(files) = std::fs::read_dir(&dir) else {
            continue;
        };
        for f in files.flatten() {
            let fname = f.file_name().to_string_lossy().into_owned();
            if fname.starts_with("temp") && fname.ends_with("_input") {
                let label = read(
                    &dir.join(fname.replace("_input", "_label"))
                        .to_string_lossy(),
                )
                .trim()
                .to_string();
                if let Ok(milli) = read(&f.path().to_string_lossy()).trim().parse::<i64>() {
                    out.push((format!("{name} {label}"), milli));
                }
            }
        }
    }
    // Thermal zones as a fallback.
    if out.is_empty() {
        if let Ok(zones) = std::fs::read_dir("/sys/class/thermal") {
            for z in zones.flatten() {
                let t = read(&z.path().join("temp").to_string_lossy());
                if let Ok(milli) = t.trim().parse::<i64>() {
                    out.push(("cpu thermal".into(), milli));
                }
            }
        }
    }
    out
}

fn gpu_reading(inner: &mut Inner) -> (Option<f64>, Option<f64>) {
    if let Some((p, t, at)) = inner.gpu_cache {
        if at.elapsed().as_secs() < 2 {
            return (p, t);
        }
    }
    let out = std::process::Command::new("nvidia-smi")
        .args([
            "--query-gpu=utilization.gpu,temperature.gpu",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let (p, t) = parse_nvidia_smi(&out);
    inner.gpu_cache = Some((p, t, Instant::now()));
    (p, t)
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.0.lock().unwrap().settings.clone()
}

#[tauri::command]
fn get_reading(state: State<AppState>) -> Reading {
    let mut inner = state.0.lock().unwrap();
    let cur_cpu = parse_cpu_times(&read("/proc/stat"));
    let cpu_pct = match (inner.prev_cpu, cur_cpu) {
        (Some(p), Some(c)) => cpu_pct(p, c),
        _ => None,
    };
    if cur_cpu.is_some() {
        inner.prev_cpu = cur_cpu;
    }

    let cur_net = parse_net_bytes(&read("/proc/net/dev"));
    let now = Instant::now();
    let (down, up) = match inner.prev_net {
        Some((prx, ptx, at)) => {
            let secs = now.duration_since(at).as_secs_f64();
            (
                rate_bps(prx, cur_net.0, secs),
                rate_bps(ptx, cur_net.1, secs),
            )
        }
        None => (None, None),
    };
    inner.prev_net = Some((cur_net.0, cur_net.1, now));

    let disk_path = inner.settings.disk_path.clone();
    let df = std::process::Command::new("df")
        .args(["-P", &disk_path])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    // df with a path prints that filesystem; its mount may differ from the
    // path, so fall back to the single data row.
    let disk_pct = parse_df_pct(&df, &disk_path).or_else(|| {
        df.lines()
            .nth(1)
            .and_then(|l| l.split_whitespace().nth(4))
            .and_then(|c| c.trim_end_matches('%').parse::<f64>().ok())
    });

    let (gpu_pct, gpu_temp_c) = gpu_reading(&mut inner);

    Reading {
        cpu_pct,
        mem_pct: parse_mem_pct(&read("/proc/meminfo")),
        disk_pct,
        gpu_pct,
        gpu_temp_c,
        cpu_temp_c: pick_cpu_temp(&hwmon_temps()),
        lan_down_bps: down,
        lan_up_bps: up,
    }
}

fn strip_height(s: &Settings) -> f64 {
    // One tiny line by default (430x36 at the default 11px font); two
    // lines only if the user picked it.
    let line = (s.font_px as f64) + 12.0;
    if s.lines >= 2 {
        line * 2.0 + 4.0
    } else {
        (line + 13.0).max(36.0)
    }
}

/// Applies always-on-top / size / click-through. Returns the
/// ignore-cursor state that was applied. Click-through only in the tiny
/// strip, never while settings are open (otherwise the user could not
/// turn it back off); the gear-corner hover and tray icon are the other
/// escape hatches.
fn apply_window(win: &WebviewWindow, s: &Settings, expanded: bool) -> bool {
    let _ = win.set_always_on_top(s.always_on_top);
    let ignore = desired_ignore_cursor(s.click_through, expanded, false);
    let _ = win.set_ignore_cursor_events(ignore);
    let height = if expanded { 430.0 } else { strip_height(s) };
    let _ = win.set_size(LogicalSize::new(s.width as f64, height));
    ignore
}

fn monitor_rects(win: &WebviewWindow) -> Vec<(i32, i32, i32, i32)> {
    win.available_monitors()
        .map(|mons| {
            mons.iter()
                .map(|m| {
                    let p = m.position();
                    let sz = m.size();
                    (p.x, p.y, sz.width as i32, sz.height as i32)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Move the window to the saved position, corrected if it would land
/// (mostly) off-screen. Returns the corrected position if it changed.
fn restore_position(win: &WebviewWindow, s: &Settings) -> Option<(i32, i32)> {
    let (x, y) = (s.pos_x?, s.pos_y?);
    let size = win
        .outer_size()
        .map(|sz| (sz.width as i32, sz.height as i32))
        .unwrap_or((s.width as i32, strip_height(s) as i32));
    let fixed = clamp_position((x, y), size, &monitor_rects(win));
    let _ = win.set_position(PhysicalPosition::new(fixed.0, fixed.1));
    if fixed != (x, y) {
        Some(fixed)
    } else {
        None
    }
}

fn reset_position_inner(app: &tauri::AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let origin = win
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| {
            let p = m.position();
            (p.x + 16, p.y + 16)
        })
        .unwrap_or((16, 16));
    let _ = win.set_position(PhysicalPosition::new(origin.0, origin.1));
    let state = app.state::<AppState>();
    let mut inner = state.0.lock().unwrap();
    inner.settings.pos_x = Some(origin.0);
    inner.settings.pos_y = Some(origin.1);
    let s = inner.settings.clone();
    drop(inner);
    save_settings_file(&s);
}

fn open_settings_inner(app: &tauri::AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let state = app.state::<AppState>();
    let s = {
        let mut inner = state.0.lock().unwrap();
        inner.expanded = true;
        inner.settings.clone()
    };
    // Apply outside the lock: resizing can synchronously fire Moved,
    // whose handler also takes the lock.
    let ignore = apply_window(&win, &s, true);
    state.0.lock().unwrap().ignore_applied = ignore;
    let _ = win.show();
    let _ = win.set_focus();
    let _ = win.emit("settings-changed", s);
    let _ = win.emit("open-settings", ());
}

fn toggle_click_through_inner(app: &tauri::AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let state = app.state::<AppState>();
    let (s, expanded) = {
        let mut inner = state.0.lock().unwrap();
        inner.settings.click_through = !inner.settings.click_through;
        (inner.settings.clone(), inner.expanded)
    };
    let ignore = apply_window(&win, &s, expanded);
    state.0.lock().unwrap().ignore_applied = ignore;
    save_settings_file(&s);
    let _ = win.emit("settings-changed", s);
}

fn save_now(app: &tauri::AppHandle) {
    let state = app.state::<AppState>();
    let s = state.0.lock().unwrap().settings.clone();
    save_settings_file(&s);
}

#[tauri::command]
fn save_settings(
    state: State<AppState>,
    window: WebviewWindow,
    mut settings: Settings,
    expanded: bool,
) -> Settings {
    settings.clamp();
    // The position in the incoming settings is whatever the page loaded
    // with; the live position (from Moved events) wins, otherwise saving
    // settings after a drag would resurrect the old spot on next start.
    {
        let inner = state.0.lock().unwrap();
        settings.pos_x = inner.settings.pos_x;
        settings.pos_y = inner.settings.pos_y;
    }
    // Autostart registration happens only here, when the user toggled it
    // in Settings and saved. Never auto-registered.
    if let Some(path) = autostart_path() {
        if settings.autostart {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(&path, autostart_desktop(&exec_path()));
        } else if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
    }
    save_settings_file(&settings);
    let ignore = apply_window(&window, &settings, expanded);
    let mut inner = state.0.lock().unwrap();
    inner.settings = settings.clone();
    inner.expanded = expanded;
    inner.ignore_applied = ignore;
    settings
}

#[tauri::command]
fn set_expanded(state: State<AppState>, window: WebviewWindow, expanded: bool) {
    let s = {
        let mut inner = state.0.lock().unwrap();
        inner.expanded = expanded;
        inner.settings.clone()
    };
    let ignore = apply_window(&window, &s, expanded);
    state.0.lock().unwrap().ignore_applied = ignore;
}

/// Drag fallback if the JS window API is unavailable. The primary path is
/// getCurrentWindow().startDragging() in app.js (needs the
/// core:window:allow-start-dragging capability added in v2).
#[tauri::command]
fn start_drag(window: WebviewWindow) {
    let _ = window.start_dragging();
}

/// Persist the current window position (called on mouseup after a drag).
#[tauri::command]
fn save_position(state: State<AppState>, window: WebviewWindow) {
    if let Ok(pos) = window.outer_position() {
        let mut inner = state.0.lock().unwrap();
        inner.settings.pos_x = Some(pos.x);
        inner.settings.pos_y = Some(pos.y);
        inner.last_pos_save = Some(Instant::now());
        let s = inner.settings.clone();
        drop(inner);
        save_settings_file(&s);
    }
}

#[tauri::command]
fn reset_position(app: tauri::AppHandle) {
    reset_position_inner(&app);
}

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    save_now(&app);
    app.exit(0);
}

pub fn run() {
    let settings = load_settings();
    tauri::Builder::default()
        .manage(AppState(Mutex::new(Inner {
            settings: settings.clone(),
            prev_cpu: None,
            prev_net: None,
            gpu_cache: None,
            last_pos_save: None,
            pos_save_pending: false,
            expanded: false,
            ignore_applied: false,
        })))
        .invoke_handler(tauri::generate_handler![
            get_settings,
            get_reading,
            save_settings,
            set_expanded,
            start_drag,
            save_position,
            reset_position,
            quit_app
        ])
        .setup(move |app| {
            if let Some(win) = app.get_webview_window("main") {
                let ignore = apply_window(&win, &settings, false);
                {
                    let state = app.state::<AppState>();
                    state.0.lock().unwrap().ignore_applied = ignore;
                }
                // Restore position, corrected if it is (mostly) off-screen
                // (monitor unplugged / resolution changed since last run).
                if let Some((fx, fy)) = restore_position(&win, &settings) {
                    let state = app.state::<AppState>();
                    let mut inner = state.0.lock().unwrap();
                    inner.settings.pos_x = Some(fx);
                    inner.settings.pos_y = Some(fy);
                    let s = inner.settings.clone();
                    drop(inner);
                    save_settings_file(&s);
                }
                let handle = app.handle().clone();
                win.on_window_event(move |event| match event {
                    tauri::WindowEvent::Moved(pos) => {
                        let state = handle.state::<AppState>();
                        let mut inner = state.0.lock().unwrap();
                        inner.settings.pos_x = Some(pos.x);
                        inner.settings.pos_y = Some(pos.y);
                        let due = inner
                            .last_pos_save
                            .map(|t| t.elapsed().as_millis() > 500)
                            .unwrap_or(true);
                        if due {
                            inner.last_pos_save = Some(Instant::now());
                            let s = inner.settings.clone();
                            drop(inner);
                            save_settings_file(&s);
                        } else if !inner.pos_save_pending {
                            // Trailing save: the final resting position
                            // must reach disk even if the drag ends inside
                            // the throttle window (v1 could lose it).
                            inner.pos_save_pending = true;
                            drop(inner);
                            let h = handle.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(900));
                                let state = h.state::<AppState>();
                                let s = {
                                    let mut inner = state.0.lock().unwrap();
                                    inner.pos_save_pending = false;
                                    inner.last_pos_save = Some(Instant::now());
                                    inner.settings.clone()
                                };
                                save_settings_file(&s);
                            });
                        }
                    }
                    tauri::WindowEvent::CloseRequested { .. } => {
                        save_now(&handle);
                    }
                    _ => {}
                });

                // Click-through escape #1: hovering the gear corner
                // temporarily re-enables clicks so the gear can be
                // pressed. Polls the cursor only while click-through is
                // actually on; on Wayland cursor_position may fail, in
                // which case the tray icon below is the escape.
                {
                    let handle = app.handle().clone();
                    std::thread::spawn(move || loop {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        let Some(win) = handle.get_webview_window("main") else {
                            break;
                        };
                        let state = handle.state::<AppState>();
                        let (click_through, expanded, applied) = {
                            let inner = state.0.lock().unwrap();
                            (
                                inner.settings.click_through,
                                inner.expanded,
                                inner.ignore_applied,
                            )
                        };
                        if !click_through || expanded {
                            continue;
                        }
                        let Ok(cursor) = win.cursor_position() else {
                            continue;
                        };
                        let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else {
                            continue;
                        };
                        let scale = win.scale_factor().unwrap_or(1.0);
                        let zone = (30.0 * scale).round() as i32;
                        let in_corner = in_escape_corner(
                            (cursor.x as i32, cursor.y as i32),
                            (pos.x, pos.y),
                            (size.width as i32, size.height as i32),
                            zone,
                        );
                        let desired = desired_ignore_cursor(click_through, expanded, in_corner);
                        if desired != applied {
                            let _ = win.set_ignore_cursor_events(desired);
                            state.0.lock().unwrap().ignore_applied = desired;
                        }
                    });
                }

                // Click-through escape #2: tray icon. Left-click opens
                // settings (which drops click-through); the menu can also
                // toggle click-through, reset the position, or quit.
                // Best-effort: if no tray is available the app still runs.
                {
                    use tauri::menu::{Menu, MenuItem};
                    use tauri::tray::{
                        MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
                    };
                    let menu = (|| -> tauri::Result<Menu<tauri::Wry>> {
                        let settings_item = MenuItem::with_id(
                            app,
                            "settings",
                            "Settings / 설정 열기",
                            true,
                            None::<&str>,
                        )?;
                        let toggle_item = MenuItem::with_id(
                            app,
                            "toggle_click",
                            "Toggle click-through / 클릭 통과 전환",
                            true,
                            None::<&str>,
                        )?;
                        let reset_item = MenuItem::with_id(
                            app,
                            "reset_pos",
                            "Reset position / 위치 초기화",
                            true,
                            None::<&str>,
                        )?;
                        let quit_item =
                            MenuItem::with_id(app, "quit", "Quit / 종료", true, None::<&str>)?;
                        Menu::with_items(
                            app,
                            &[&settings_item, &toggle_item, &reset_item, &quit_item],
                        )
                    })();
                    if let Ok(menu) = menu {
                        let mut builder = TrayIconBuilder::new()
                            .tooltip("OMA Mini Info — click: settings")
                            .menu(&menu)
                            .show_menu_on_left_click(false)
                            .on_menu_event(|app, event| match event.id.as_ref() {
                                "settings" => open_settings_inner(app),
                                "toggle_click" => toggle_click_through_inner(app),
                                "reset_pos" => reset_position_inner(app),
                                "quit" => {
                                    save_now(app);
                                    app.exit(0);
                                }
                                _ => {}
                            })
                            .on_tray_icon_event(|tray, event| {
                                if let TrayIconEvent::Click {
                                    button: MouseButton::Left,
                                    button_state: MouseButtonState::Up,
                                    ..
                                } = event
                                {
                                    open_settings_inner(tray.app_handle());
                                }
                            });
                        if let Some(icon) = app.default_window_icon() {
                            builder = builder.icon(icon.clone());
                        }
                        if let Err(e) = builder.build(app) {
                            eprintln!("omaminiinfo: tray icon unavailable: {e}");
                        }
                    }
                }
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running OMA Mini Info");
}
