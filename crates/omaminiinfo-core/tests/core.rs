use omaminiinfo_core::*;

#[test]
fn cpu_parse_and_pct() {
    let a = "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0\n";
    let b = "cpu  200 0 200 1600 0 0 0 0 0 0\n";
    let pa = parse_cpu_times(a).unwrap();
    let pb = parse_cpu_times(b).unwrap();
    assert_eq!(pa, (200, 1000));
    assert_eq!(cpu_pct(pa, pb), Some(20.0));
    assert_eq!(cpu_pct(pa, pa), None);
    assert_eq!(parse_cpu_times("nothing"), None);
}

#[test]
fn mem_pct() {
    let s =
        "MemTotal:       16000000 kB\nMemFree:         1000000 kB\nMemAvailable:    8000000 kB\n";
    assert_eq!(parse_mem_pct(s), Some(50.0));
    assert_eq!(parse_mem_pct(""), None);
}

#[test]
fn df_pct_by_mount() {
    let s = "Filesystem     1024-blocks    Used Available Capacity Mounted on\n/dev/sda1        100000000 61000000  39000000      61% /\n/dev/sdb1        200000000 20000000 180000000      10% /mnt/data\n";
    assert_eq!(parse_df_pct(s, "/"), Some(61.0));
    assert_eq!(parse_df_pct(s, "/mnt/data"), Some(10.0));
    assert_eq!(parse_df_pct(s, "/nope"), None);
}

#[test]
fn net_bytes_skip_loopback_and_rate() {
    let s = "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo: 999999 1 0 0 0 0 0 0 999999 1 0 0 0 0 0 0\n  eth0: 1000000 1 0 0 0 0 0 0  500000 1 0 0 0 0 0 0\n wlan0:  200000 1 0 0 0 0 0 0  100000 1 0 0 0 0 0 0\n";
    assert_eq!(parse_net_bytes(s), (1_200_000, 600_000));
    assert_eq!(rate_bps(1000, 3000, 2.0), Some(1000.0));
    assert_eq!(rate_bps(3000, 1000, 1.0), Some(0.0)); // counter reset
    assert_eq!(rate_bps(0, 1, 0.0), None);
}

#[test]
fn temp_pick_prefers_cpu_sensor() {
    let s = vec![
        ("acpitz".into(), 45_000),
        ("Core 0".into(), 57_000),
        ("Package id 0".into(), 61_000),
        ("nvme".into(), 38_000),
        ("bogus".into(), 999_000),
    ];
    assert_eq!(pick_cpu_temp(&s), Some(61.0));
    assert_eq!(pick_cpu_temp(&[("acpitz".into(), 45_000)]), Some(45.0));
    assert_eq!(pick_cpu_temp(&[]), None);
}

#[test]
fn nvidia_parse() {
    assert_eq!(parse_nvidia_smi("30, 65\n"), (Some(30.0), Some(65.0)));
    assert_eq!(parse_nvidia_smi(""), (None, None));
    assert_eq!(parse_nvidia_smi("[N/A], [N/A]"), (None, None));
}

#[test]
fn formatting_numbers_only() {
    assert_eq!(fmt_pct(Some(12.4)), " 12%");
    assert_eq!(fmt_pct(None), "  -%");
    assert_eq!(fmt_temp(Some(57.0)), " 57°");
    assert_eq!(fmt_rate(Some(0.0)), "0B");
    assert_eq!(fmt_rate(Some(122_880.0)), "120K");
    assert_eq!(fmt_rate(Some(3.4 * 1024.0 * 1024.0)), "3.4M");
    assert_eq!(fmt_rate(None), "-");
    let r = Reading {
        cpu_pct: Some(12.0),
        mem_pct: Some(43.0),
        disk_pct: Some(61.0),
        gpu_pct: None,
        gpu_temp_c: None,
        cpu_temp_c: Some(57.0),
        lan_down_bps: Some(3.4 * 1024.0 * 1024.0),
        lan_up_bps: Some(122_880.0),
    };
    assert_eq!(
        format_line(&r),
        "CPU  12%  57°  MEM  43%  DISK  61%  GPU   -%   -°  ↓3.4M ↑120K"
    );
}

#[test]
fn settings_clamp_and_defaults_tiny() {
    let d = Settings::default();
    assert!(d.always_on_top);
    assert_eq!(d.lines, 1);
    assert_eq!(d.interval_ms, 1000);
    assert!(!d.autostart);
    let mut s = Settings {
        opacity: 5.0,
        interval_ms: 10,
        lines: 9,
        font_px: 99,
        width: 10,
        lang: "fr".into(),
        disk_path: " ".into(),
        ..Default::default()
    };
    s.clamp();
    assert_eq!(s.opacity, 1.0);
    assert_eq!(s.interval_ms, 250);
    assert_eq!(s.lines, 2);
    assert_eq!(s.font_px, 20);
    assert_eq!(s.width, 220);
    assert_eq!(s.lang, "en");
    assert_eq!(s.disk_path, "/");
}

#[test]
fn autostart_desktop_roundtrip() {
    let c = autostart_desktop("/home/z/.local/opt/omaminiinfo/OMAMiniInfo.AppImage");
    assert!(c.contains("Name=OMA Mini Info"));
    assert!(autostart_is_enabled(&c));
    assert!(!autostart_is_enabled("[Desktop Entry]\nHidden=true\n"));
    let spaced = autostart_desktop("/home/z/my apps/info");
    assert!(spaced.contains("Exec=\"/home/z/my apps/info\""));
}

#[test]
fn clamp_position_keeps_visible_and_rescues_offscreen() {
    let mons = [(0, 0, 1920, 1080), (1920, 0, 1920, 1080)];
    let size = (430, 36);
    // Fully visible: unchanged.
    assert_eq!(clamp_position((100, 50), size, &mons), (100, 50));
    // Parked half off the left edge but >=80px visible: unchanged.
    assert_eq!(clamp_position((-300, 50), size, &mons), (-300, 50));
    // On the second monitor: unchanged.
    assert_eq!(clamp_position((2000, 50), size, &mons), (2000, 50));
    // Almost fully off the right edge: clamped fully inside that monitor.
    assert_eq!(clamp_position((3800, 50), size, &mons), (3840 - 430, 50));
    // Below the screen with no overlap: first monitor top-left +16.
    assert_eq!(clamp_position((100, 2000), size, &mons), (16, 16));
    // Mostly below the bottom edge but overlapping: clamped up inside.
    assert_eq!(clamp_position((100, 1070), size, &mons), (100, 1080 - 36));
    // No overlap at all (monitor unplugged): first monitor top-left +16.
    assert_eq!(clamp_position((9000, 9000), size, &mons), (16, 16));
    assert_eq!(clamp_position((-9000, -9000), size, &mons), (16, 16));
    // No monitor info: keep saved position.
    assert_eq!(clamp_position((5, 6), size, &[]), (5, 6));
}

#[test]
fn escape_corner_and_click_through_rules() {
    // Window at (100,50), 430x36: gear corner is rightmost 30px.
    assert!(in_escape_corner((510, 60), (100, 50), (430, 36), 30));
    assert!(in_escape_corner((529, 85), (100, 50), (430, 36), 30));
    assert!(!in_escape_corner((499, 60), (100, 50), (430, 36), 30));
    assert!(!in_escape_corner((510, 90), (100, 50), (430, 36), 30));
    assert!(!in_escape_corner((530, 60), (100, 50), (430, 36), 30));
    // Click-through: on only for collapsed strip away from the gear.
    assert!(desired_ignore_cursor(true, false, false));
    assert!(!desired_ignore_cursor(true, true, false)); // settings open
    assert!(!desired_ignore_cursor(true, false, true)); // hovering gear
    assert!(!desired_ignore_cursor(false, false, false));
}
