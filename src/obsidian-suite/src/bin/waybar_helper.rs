use serde::Serialize;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

#[derive(Serialize)]
struct WaybarPayload {
    text: String,
    class: String,
    tooltip: String,
}

fn emit_if_changed(payload: &WaybarPayload, last: &mut String) {
    if let Ok(json) = serde_json::to_string(payload) {
        if json != *last {
            *last = json.clone();
            let mut out = io_stdout_lock();
            if writeln!(out, "{json}").is_err() || out.flush().is_err() {
                std::process::exit(0);
            }
        }
    }
}

fn io_stdout_lock() -> std::io::StdoutLock<'static> {
    std::io::stdout().lock()
}

fn setup_pdeathsig() {
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
    }
}

fn read_trimmed(path: &str) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn read_i64(path: &str, default: i64) -> i64 {
    read_trimmed(path)
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(default)
}

/* ==================== BATTERY (Zero-Subprocess sysfs + UPower D-Bus) ==================== */

fn build_battery(sys_conn: Option<&Connection>) -> WaybarPayload {
    const ICONS: [&str; 6] = ["󰂎", "󰁺", "󰁼", "󰁾", "󰂀", "󰁹"];
    let status = read_trimmed("/sys/class/power_supply/BAT0/status").unwrap_or_else(|| "Unknown".into());
    let cap = read_i64("/sys/class/power_supply/BAT0/capacity", 0).clamp(0, 100);
    let ac = read_i64("/sys/class/power_supply/AC/online", 0) == 1;

    let mut power_uw = read_i64("/sys/class/power_supply/BAT0/power_now", 0);
    if power_uw <= 0 {
        let u_v = read_i64("/sys/class/power_supply/BAT0/voltage_now", 0);
        let i_u = read_i64("/sys/class/power_supply/BAT0/current_now", 0);
        if u_v > 0 && i_u > 0 {
            power_uw = (u_v / 1000) * (i_u / 1000);
        }
    }
    let mut power_w = (power_uw as f64) / 1_000_000.0;
    let mut time_info = String::new();

    if let Some(conn) = sys_conn {
        if let Ok(proxy) = zbus::blocking::Proxy::new(
            conn,
            "org.freedesktop.UPower",
            "/org/freedesktop/UPower/devices/battery_BAT0",
            "org.freedesktop.UPower.Device",
        ) {
            if power_w <= 0.1 {
                if let Ok(rate) = proxy.get_property::<f64>("EnergyRate") {
                    power_w = rate;
                }
            }
            if status == "Charging" {
                if let Ok(secs) = proxy.get_property::<i64>("TimeToFull") {
                    if secs > 0 {
                        let mins = secs / 60;
                        time_info = if mins >= 60 {
                            format!("Time to full: {:.1} hours", secs as f64 / 3600.0)
                        } else {
                            format!("Time to full: {} minutes", mins)
                        };
                    }
                }
            } else if status == "Discharging" {
                if let Ok(secs) = proxy.get_property::<i64>("TimeToEmpty") {
                    if secs > 0 {
                        let mins = secs / 60;
                        time_info = if mins >= 60 {
                            format!("Time to empty: {:.1} hours", secs as f64 / 3600.0)
                        } else {
                            format!("Time to empty: {} minutes", mins)
                        };
                    }
                }
            }
        }
    }

    let idx = ((cap * 5) / 100).clamp(0, 5) as usize;
    let (text, cls) = if status == "Charging" {
        (format!("󰂄  {cap}%"), "charging")
    } else if status == "Full" {
        (format!("󰁹  {cap}%"), "full")
    } else if status == "Not charging" || (ac && status != "Discharging") {
        (format!("󰚥  {cap}%"), "plugged")
    } else {
        let c = if cap <= 12 {
            "critical"
        } else if cap <= 25 {
            "warning"
        } else {
            "discharging"
        };
        (format!("{}  {cap}%", ICONS[idx]), c)
    };

    let mut tt = format!("Battery: {cap}% ({status})");
    if ac && status != "Charging" {
        tt.push_str(" • AC Connected");
    }
    if power_w > 0.1 {
        tt.push_str(&format!("\nPower: {power_w:.1} W"));
    }
    if !time_info.is_empty() {
        tt.push('\n');
        tt.push_str(&time_info);
    }

    WaybarPayload {
        text,
        class: cls.to_string(),
        tooltip: tt,
    }
}

fn run_battery() {
    let conn = Connection::system().ok();
    let mut last = String::new();
    emit_if_changed(&build_battery(conn.as_ref()), &mut last);

    if let Some(ref c) = conn {
        if let Ok(b) = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.UPower")
        {
            let rule = b.build();
            if let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, c, None) {
                let mut last_emit = Instant::now() - Duration::from_secs(1);
                for msg in iter {
                    if msg.is_err() {
                        break;
                    }
                    if last_emit.elapsed() < Duration::from_millis(80) {
                        continue;
                    }
                    thread::sleep(Duration::from_millis(60));
                    last_emit = Instant::now();
                    emit_if_changed(&build_battery(conn.as_ref()), &mut last);
                }
                return;
            }
        }
    }

    loop {
        thread::sleep(Duration::from_secs(10));
        emit_if_changed(&build_battery(conn.as_ref()), &mut last);
    }
}

/* ==================== BLUETOOTH (Zero-Subprocess BlueZ D-Bus) ==================== */

type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

fn val_bool(v: &OwnedValue) -> bool {
    bool::try_from(v.clone()).unwrap_or(false)
}

fn val_str(v: &OwnedValue) -> Option<String> {
    String::try_from(v.clone()).ok()
}

fn build_bluetooth(conn: Option<&Connection>) -> WaybarPayload {
    let Some(conn) = conn else {
        return WaybarPayload {
            text: "󰂲".into(),
            class: "off".into(),
            tooltip: "Bluetooth unavailable".into(),
        };
    };

    let proxy = match zbus::blocking::Proxy::new(
        conn,
        "org.bluez",
        "/",
        "org.freedesktop.DBus.ObjectManager",
    ) {
        Ok(p) => p,
        Err(_) => {
            return WaybarPayload {
                text: "󰂲".into(),
                class: "off".into(),
                tooltip: "Bluetooth unavailable".into(),
            };
        }
    };

    let objs: ManagedObjects = match proxy.call("GetManagedObjects", &()) {
        Ok(o) => o,
        Err(_) => {
            return WaybarPayload {
                text: "󰂲".into(),
                class: "off".into(),
                tooltip: "Bluetooth off\nLeft-click: BT panel\nRight-click: Turn on".into(),
            };
        }
    };

    let mut powered = false;
    let mut connected_names: Vec<String> = Vec::new();

    for ifaces in objs.values() {
        if let Some(adapter) = ifaces.get("org.bluez.Adapter1") {
            if adapter.get("Powered").map(val_bool).unwrap_or(false) {
                powered = true;
            }
        }
        if let Some(dev) = ifaces.get("org.bluez.Device1") {
            if dev.get("Connected").map(val_bool).unwrap_or(false) {
                let name = dev
                    .get("Alias")
                    .and_then(val_str)
                    .or_else(|| dev.get("Name").and_then(val_str))
                    .unwrap_or_else(|| "Device".into());
                connected_names.push(name);
            }
        }
    }

    if !powered {
        return WaybarPayload {
            text: "󰂲".into(),
            class: "off".into(),
            tooltip: "Bluetooth off\nLeft-click: BT panel\nRight-click: Turn on".into(),
        };
    }

    if !connected_names.is_empty() {
        let text = if connected_names.len() == 1 {
            let short: String = connected_names[0].chars().take(10).collect();
            format!("󰂱  {short}")
        } else {
            format!("󰂱  {}", connected_names.len())
        };
        let mut tt = String::from("Connected:");
        for n in &connected_names {
            tt.push_str("\n• ");
            tt.push_str(n);
        }
        tt.push_str("\nLeft-click: BT panel\nRight-click: Turn off");
        WaybarPayload {
            text,
            class: "connected".into(),
            tooltip: tt,
        }
    } else {
        WaybarPayload {
            text: "󰂯".into(),
            class: "on".into(),
            tooltip: "Bluetooth on (no devices)\nLeft-click: BT panel\nRight-click: Turn off".into(),
        }
    }
}

fn run_bluetooth() {
    let conn = Connection::system().ok();
    let mut last = String::new();
    emit_if_changed(&build_bluetooth(conn.as_ref()), &mut last);

    if let Some(ref c) = conn {
        if let Ok(b) = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.bluez")
        {
            let rule = b.build();
            if let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, c, None) {
                let mut last_emit = Instant::now() - Duration::from_secs(1);
                for msg in iter {
                    if msg.is_err() {
                        break;
                    }
                    if last_emit.elapsed() < Duration::from_millis(120) {
                        continue;
                    }
                    last_emit = Instant::now();
                    emit_if_changed(&build_bluetooth(conn.as_ref()), &mut last);
                }
                return;
            }
        }
    }

    loop {
        thread::sleep(Duration::from_secs(15));
    }
}

/* ==================== NOTIFICATIONS (Zero-Subprocess Mako D-Bus) ==================== */

fn mako_call_list_len(conn: &Connection, method: &str) -> Vec<HashMap<String, OwnedValue>> {
    let proxy = match zbus::blocking::Proxy::new(
        conn,
        "org.freedesktop.Notifications",
        "/fr/emersion/Mako",
        "fr.emersion.Mako",
    ) {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    proxy
        .call::<_, _, Vec<HashMap<String, OwnedValue>>>(method, &())
        .unwrap_or_default()
}

fn mako_modes(conn: &Connection) -> Vec<String> {
    let proxy = match zbus::blocking::Proxy::new(
        conn,
        "org.freedesktop.Notifications",
        "/fr/emersion/Mako",
        "fr.emersion.Mako",
    ) {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    proxy.call::<_, _, Vec<String>>("ListModes", &()).unwrap_or_default()
}

fn build_notifications(conn: Option<&Connection>) -> WaybarPayload {
    let Some(conn) = conn else {
        return WaybarPayload {
            text: "󰂚".into(),
            class: "empty".into(),
            tooltip: "No notifications\nLeft-click: Notification Center\nRight-click: Enable DND".into(),
        };
    };

    let modes = mako_modes(conn);
    let dnd = modes.iter().any(|m| m == "do-not-disturb");
    let active = mako_call_list_len(conn, "ListNotifications").len();
    let history = mako_call_list_len(conn, "ListHistory").len();
    let total = active + history;

    if dnd {
        let text = if active > 0 {
            format!("󰂛  {active}")
        } else {
            "󰂛".into()
        };
        WaybarPayload {
            text,
            class: "dnd".into(),
            tooltip: format!(
                "Do Not Disturb ON\nActive: {active} | History: {history}\nLeft-click: Notification Center\nRight-click: Turn off DND"
            ),
        }
    } else if active > 0 {
        WaybarPayload {
            text: format!("󰂞  {active}"),
            class: "active".into(),
            tooltip: format!(
                "{active} active notification(s)\nHistory: {history}\nLeft-click: Notification Center\nRight-click: Enable DND"
            ),
        }
    } else if total > 0 {
        WaybarPayload {
            text: "󰂚".into(),
            class: "has-history".into(),
            tooltip: format!(
                "Notifications ({history} in history)\nLeft-click: Notification Center\nRight-click: Enable DND"
            ),
        }
    } else {
        WaybarPayload {
            text: "󰂚".into(),
            class: "empty".into(),
            tooltip: "No notifications\nLeft-click: Notification Center\nRight-click: Enable DND".into(),
        }
    }
}

fn run_notifications() {
    let conn = Connection::session().ok();
    let mut last = String::new();
    emit_if_changed(&build_notifications(conn.as_ref()), &mut last);

    if let Ok(mon_conn) = Connection::session() {
        let rules = [
            "type='method_call',interface='org.freedesktop.Notifications',member='Notify'",
            "type='signal',interface='org.freedesktop.Notifications'",
            "type='signal',path='/fr/emersion/Mako'",
            "type='method_call',path='/fr/emersion/Mako',member='DismissNotifications'",
            "type='method_call',path='/fr/emersion/Mako',member='SetModes'",
        ];
        let mon_res: zbus::Result<()> = mon_conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus.Monitoring"),
                "BecomeMonitor",
                &(&rules[..], 0u32),
            )
            .map(|_| ());

        if mon_res.is_ok() {
            let iter = zbus::blocking::MessageIterator::from(&mon_conn);
            let mut last_emit = Instant::now() - Duration::from_secs(1);
            for msg in iter {
                if msg.is_err() {
                    break;
                }
                if last_emit.elapsed() < Duration::from_millis(80) {
                    continue;
                }
                thread::sleep(Duration::from_millis(50));
                last_emit = Instant::now();
                emit_if_changed(&build_notifications(conn.as_ref()), &mut last);
            }
            return;
        }
    }

    loop {
        thread::sleep(Duration::from_secs(5));
        emit_if_changed(&build_notifications(conn.as_ref()), &mut last);
    }
}

/* ==================== MIC (Event-driven via pw-mon) ==================== */

fn build_mic() -> WaybarPayload {
    let out = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
        .stderr(Stdio::null())
        .output();
    let Ok(o) = out else {
        return WaybarPayload {
            text: "󰍭".into(),
            class: "muted".into(),
            tooltip: "Microphone: Unavailable".into(),
        };
    };
    let s = String::from_utf8_lossy(&o.stdout);
    let s = s.trim();
    if s.is_empty() {
        return WaybarPayload {
            text: "󰍭".into(),
            class: "muted".into(),
            tooltip: "Microphone: Unavailable".into(),
        };
    }

    let pct = s
        .split("Volume:")
        .nth(1)
        .and_then(|r| r.split_whitespace().next())
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| (v * 100.0).round() as i32)
        .unwrap_or(0);
    let muted = s.contains("[MUTED]");

    if muted {
        WaybarPayload {
            text: "󰍭".into(),
            class: "muted".into(),
            tooltip: format!(
                "Microphone: Muted ({pct}%)\nLeft-click: Audio panel\nRight-click: Unmute mic\nScroll: Adjust level"
            ),
        }
    } else {
        WaybarPayload {
            text: format!("󰍬  {pct}%"),
            class: "active".into(),
            tooltip: format!(
                "Microphone: {pct}%\nLeft-click: Audio panel\nRight-click: Mute mic\nScroll: Adjust level"
            ),
        }
    }
}

fn run_mic() {
    let mut last = String::new();
    emit_if_changed(&build_mic(), &mut last);

    let alive = Arc::new(AtomicBool::new(true));
    let mut child = match Command::new("stdbuf")
        .args(["-oL", "pw-mon"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return,
    };

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        for line in reader.lines().flatten() {
            if !alive.load(Ordering::Relaxed) {
                break;
            }
            if line.contains("Props:mute")
                || line.contains("Props:channelVolumes")
                || line.contains("default.audio.source")
            {
                if last_emit.elapsed() < Duration::from_millis(50) {
                    continue;
                }
                last_emit = Instant::now();
                emit_if_changed(&build_mic(), &mut last);
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn main() {
    setup_pdeathsig();
    let arg0 = env::args().next().unwrap_or_default();
    let bin_name = Path::new(&arg0)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let mode = env::args()
        .nth(1)
        .unwrap_or_else(|| bin_name.to_string());

    // Touch Value import cleanly
    let _ = Value::from(0u8);

    if mode.contains("battery") {
        run_battery();
    } else if mode.contains("bluetooth") {
        run_bluetooth();
    } else if mode.contains("notifications") {
        run_notifications();
    } else if mode.contains("mic") {
        run_mic();
    }
}
