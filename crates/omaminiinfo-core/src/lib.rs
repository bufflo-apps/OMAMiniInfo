//! OMA Mini Info core: parsing + formatting only, no OS calls.
//! The Tauri backend reads /proc, /sys, `df` and `nvidia-smi` and feeds
//! the raw text in here, so every number shown can be unit-tested.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    pub theme: String,
    pub lang: String, // "en" | "ko"
    pub always_on_top: bool,
    pub click_through: bool,
    pub opacity: f64,      // 0.3 ..= 1.0
    pub interval_ms: u64,  // 250 ..= 5000
    pub lines: u32,        // 1 or 2
    pub font_px: u32,      // 9 ..= 20
    pub disk_path: String, // mount to watch, default "/"
    pub pos_x: Option<i32>,
    pub pos_y: Option<i32>,
    pub width: u32,
    pub autostart: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "black".into(),
            lang: "en".into(),
            always_on_top: true,
            click_through: false,
            opacity: 0.88,
            interval_ms: 1000,
            lines: 1,
            font_px: 11,
            disk_path: "/".into(),
            pos_x: None,
            pos_y: None,
            width: 430,
            autostart: false,
        }
    }
}

impl Settings {
    pub fn clamp(&mut self) {
        if !(0.3..=1.0).contains(&self.opacity) {
            self.opacity = self.opacity.clamp(0.3, 1.0);
        }
        self.interval_ms = self.interval_ms.clamp(250, 5000);
        self.lines = if self.lines >= 2 { 2 } else { 1 };
        self.font_px = self.font_px.clamp(9, 20);
        self.width = self.width.clamp(220, 1200);
        if self.lang != "ko" {
            self.lang = "en".into();
        }
        if self.disk_path.trim().is_empty() {
            self.disk_path = "/".into();
        }
    }
}

/// One reading, already computed. `None` renders as "-".
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Reading {
    pub cpu_pct: Option<f64>,
    pub mem_pct: Option<f64>,
    pub disk_pct: Option<f64>,
    pub gpu_pct: Option<f64>,
    pub gpu_temp_c: Option<f64>,
    pub cpu_temp_c: Option<f64>,
    pub lan_down_bps: Option<f64>,
    pub lan_up_bps: Option<f64>,
}

// ---------- /proc/stat ----------
/// (busy, total) jiffies from the aggregate "cpu" line.
pub fn parse_cpu_times(stat: &str) -> Option<(u64, u64)> {
    for line in stat.lines() {
        if let Some(rest) = line.strip_prefix("cpu ") {
            let v: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if v.len() < 5 {
                return None;
            }
            let idle = v[3] + v[4]; // idle + iowait
            let total: u64 = v.iter().sum();
            return Some((total.saturating_sub(idle), total));
        }
    }
    None
}

pub fn cpu_pct(prev: (u64, u64), cur: (u64, u64)) -> Option<f64> {
    let dt = cur.1.checked_sub(prev.1)?;
    if dt == 0 {
        return None;
    }
    let db = cur.0.saturating_sub(prev.0);
    Some((db as f64 / dt as f64 * 100.0).clamp(0.0, 100.0))
}

// ---------- /proc/meminfo ----------
pub fn parse_mem_pct(meminfo: &str) -> Option<f64> {
    let mut total = None;
    let mut avail = None;
    for line in meminfo.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("MemTotal:") => total = it.next().and_then(|x| x.parse::<f64>().ok()),
            Some("MemAvailable:") => avail = it.next().and_then(|x| x.parse::<f64>().ok()),
            _ => {}
        }
    }
    let (t, a) = (total?, avail?);
    if t <= 0.0 {
        return None;
    }
    Some(((t - a) / t * 100.0).clamp(0.0, 100.0))
}

// ---------- df -P output ----------
/// Used % for the row whose mount point (last column) equals `mount`.
pub fn parse_df_pct(df: &str, mount: &str) -> Option<f64> {
    for line in df.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 6 {
            continue;
        }
        if cols[cols.len() - 1] == mount {
            return cols[4].trim_end_matches('%').parse::<f64>().ok();
        }
    }
    None
}

// ---------- /proc/net/dev ----------
/// (rx_bytes, tx_bytes) summed over real interfaces (loopback skipped).
pub fn parse_net_bytes(dev: &str) -> (u64, u64) {
    let (mut rx, mut tx) = (0u64, 0u64);
    for line in dev.lines().skip(2) {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        if name.trim() == "lo" {
            continue;
        }
        let v: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect();
        if v.len() >= 9 {
            rx += v[0];
            tx += v[8];
        }
    }
    (rx, tx)
}

pub fn rate_bps(prev: u64, cur: u64, secs: f64) -> Option<f64> {
    if secs <= 0.0 {
        return None;
    }
    Some(cur.saturating_sub(prev) as f64 / secs)
}

// ---------- temperatures ----------
/// hwmon temp*_input is millidegrees. Pick the hottest plausible CPU-ish
/// sensor value from (label, millidegrees) pairs; labels mentioning
/// core/package/cpu/tctl/tdie win, otherwise hottest in 10..110C.
pub fn pick_cpu_temp(sensors: &[(String, i64)]) -> Option<f64> {
    let plausible: Vec<(String, f64)> = sensors
        .iter()
        .map(|(l, m)| (l.to_lowercase(), *m as f64 / 1000.0))
        .filter(|(_, c)| (10.0..=110.0).contains(c))
        .collect();
    let cpuish: Vec<f64> = plausible
        .iter()
        .filter(|(l, _)| {
            [
                "core", "package", "cpu", "tctl", "tdie", "k10temp", "coretemp",
            ]
            .iter()
            .any(|k| l.contains(k))
        })
        .map(|(_, c)| *c)
        .collect();
    let pool = if cpuish.is_empty() {
        plausible.iter().map(|(_, c)| *c).collect::<Vec<_>>()
    } else {
        cpuish
    };
    pool.into_iter().reduce(f64::max)
}

// ---------- nvidia-smi ----------
// `nvidia-smi --query-gpu=utilization.gpu,temperature.gpu --format=csv,noheader,nounits`
pub fn parse_nvidia_smi(out: &str) -> (Option<f64>, Option<f64>) {
    let Some(line) = out.lines().find(|l| !l.trim().is_empty()) else {
        return (None, None);
    };
    let mut it = line.split(',');
    let pct = it.next().and_then(|x| x.trim().parse::<f64>().ok());
    let temp = it.next().and_then(|x| x.trim().parse::<f64>().ok());
    (pct, temp)
}

// ---------- formatting (numbers only, tiny) ----------
pub fn fmt_pct(v: Option<f64>) -> String {
    match v {
        Some(x) => format!("{:>3.0}%", x.clamp(0.0, 100.0)),
        None => "  -%".into(),
    }
}

pub fn fmt_temp(v: Option<f64>) -> String {
    match v {
        Some(x) => format!("{:>3.0}°", x),
        None => "  -°".into(),
    }
}

/// bytes/sec -> short like "12K", "3.4M", "0"
pub fn fmt_rate(bps: Option<f64>) -> String {
    let Some(b) = bps else { return "-".into() };
    if b < 1024.0 {
        format!("{:.0}B", b)
    } else if b < 1024.0 * 1024.0 {
        format!("{:.0}K", b / 1024.0)
    } else if b < 1024.0 * 1024.0 * 1024.0 {
        let m = b / (1024.0 * 1024.0);
        if m < 10.0 {
            format!("{m:.1}M")
        } else {
            format!("{m:.0}M")
        }
    } else {
        format!("{:.1}G", b / (1024.0 * 1024.0 * 1024.0))
    }
}

/// The whole one-line strip, e.g.
/// `CPU  12% 57°  MEM  43%  DISK  61%  GPU  30% 65°  ↓3.4M ↑120K`
pub fn format_line(r: &Reading) -> String {
    format!(
        "CPU {} {}  MEM {}  DISK {}  GPU {} {}  ↓{} ↑{}",
        fmt_pct(r.cpu_pct),
        fmt_temp(r.cpu_temp_c),
        fmt_pct(r.mem_pct),
        fmt_pct(r.disk_pct),
        fmt_pct(r.gpu_pct),
        fmt_temp(r.gpu_temp_c),
        fmt_rate(r.lan_down_bps),
        fmt_rate(r.lan_up_bps),
    )
}

// ---------- autostart ----------
pub fn autostart_desktop(exec: &str) -> String {
    let quoted = if exec.contains(' ') {
        format!("\"{exec}\"")
    } else {
        exec.to_string()
    };
    format!(
        "[Desktop Entry]\nType=Application\nName=OMA Mini Info\nComment=Tiny always-on-top CPU/MEM/DISK/GPU/temp/LAN numbers\nExec={quoted}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

pub fn autostart_is_enabled(content: &str) -> bool {
    !content.lines().any(|l| {
        let l = l.trim().to_lowercase();
        l == "hidden=true" || l == "x-gnome-autostart-enabled=false"
    })
}

// ---------- window position / click-through escape (v2) ----------
/// Keep a restored window position usable. `monitors` are physical
/// (x, y, width, height) rects; `size` is the physical window size.
///
/// If enough of the strip is visible on some monitor (>= 80px wide, or the
/// whole width when narrower, and at least half its height) the saved
/// position is kept as-is, so intentionally parking it half off an edge
/// still works. Otherwise (monitor unplugged, resolution changed, saved
/// position fully off-screen) it is clamped fully inside the monitor it
/// overlaps most, or placed near the top-left of the first monitor when it
/// overlaps none.
pub fn clamp_position(
    pos: (i32, i32),
    size: (i32, i32),
    monitors: &[(i32, i32, i32, i32)],
) -> (i32, i32) {
    if monitors.is_empty() {
        return pos;
    }
    let (x, y) = pos;
    let (w, h) = (size.0.max(1), size.1.max(1));
    let need_w = w.min(80);
    let need_h = (h / 2).max(1);
    let mut best: Option<((i32, i32, i32, i32), i64)> = None;
    for &m in monitors {
        let vis_w = (x + w).min(m.0 + m.2) - x.max(m.0);
        let vis_h = (y + h).min(m.1 + m.3) - y.max(m.1);
        if vis_w >= need_w && vis_h >= need_h {
            return pos; // visible enough: respect the saved spot
        }
        let area = (vis_w.max(0) as i64) * (vis_h.max(0) as i64);
        if area > 0 && best.map(|(_, a)| area > a).unwrap_or(true) {
            best = Some((m, area));
        }
    }
    match best {
        Some((m, _)) => {
            let cx = if w >= m.2 {
                m.0
            } else {
                x.clamp(m.0, m.0 + m.2 - w)
            };
            let cy = if h >= m.3 {
                m.1
            } else {
                y.clamp(m.1, m.1 + m.3 - h)
            };
            (cx, cy)
        }
        None => (monitors[0].0 + 16, monitors[0].1 + 16),
    }
}

/// True when the physical cursor point is over the gear-button corner
/// (rightmost `zone` physical px of the window). While click-through is on
/// the backend polls this so hovering the gear temporarily re-enables
/// clicks: an escape hatch even if the tray icon is unavailable.
pub fn in_escape_corner(
    cursor: (i32, i32),
    win_pos: (i32, i32),
    win_size: (i32, i32),
    zone: i32,
) -> bool {
    let (cx, cy) = cursor;
    let right = win_pos.0 + win_size.0;
    cx >= right - zone.max(1) && cx < right && cy >= win_pos.1 && cy < win_pos.1 + win_size.1
}

/// Whether cursor events should be ignored right now. Click-through only
/// applies to the collapsed strip: never while settings are open, and not
/// while the cursor hovers the gear corner (so it can be clicked).
pub fn desired_ignore_cursor(click_through: bool, expanded: bool, in_corner: bool) -> bool {
    click_through && !expanded && !in_corner
}
