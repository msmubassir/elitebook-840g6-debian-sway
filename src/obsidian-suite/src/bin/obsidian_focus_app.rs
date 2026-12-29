use std::env;
use std::process::Command;

fn run(bin: &str, args: &[&str]) -> (i32, String) {
    match Command::new(bin).args(args).output() {
        Ok(o) => (
            o.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        ),
        Err(_) => (-1, String::new()),
    }
}

fn find_sway_window(needle: &str) -> Option<i64> {
    let (rc, out) = run("swaymsg", &["-t", "get_tree"]);
    if rc != 0 {
        return None;
    }
    let tree: serde_json::Value = serde_json::from_str(&out).ok()?;
    let nlow = needle.to_lowercase();

    fn walk(node: &serde_json::Value, needle: &str) -> Option<i64> {
        let app_id = node
            .get("app_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let cls = node
            .pointer("/window_properties/class")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let title = node
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();

        if (!app_id.is_empty() || !cls.is_empty())
            && (app_id.contains(needle) || cls.contains(needle) || title.contains(needle))
        {
            return node.get("id").and_then(|v| v.as_i64());
        }
        for key in ["nodes", "floating_nodes"] {
            if let Some(arr) = node.get(key).and_then(|v| v.as_array()) {
                for ch in arr {
                    if let Some(id) = walk(ch, needle) {
                        return Some(id);
                    }
                }
            }
        }
        None
    }

    walk(&tree, &nlow)
}

fn activate_tray_item_for(needle: &str) -> bool {
    let (_, out) = run("busctl", &["--user", "--list"]);
    let nlow = needle.to_lowercase();

    let (_, ps_out) = run("ps", &["-eo", "pid,comm"]);
    let mut matching_pids: Vec<String> = Vec::new();
    for line in ps_out.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 && parts[1].to_lowercase().contains(&nlow) {
            matching_pids.push(parts[0].to_string());
        }
    }

    for line in out.lines() {
        let name = line.split_whitespace().next().unwrap_or("");
        if !name.starts_with("org.kde.StatusNotifierItem-") {
            continue;
        }
        let pid_match = matching_pids
            .iter()
            .any(|pid| name.contains(&format!("-{pid}-")));
        let title_match = if !pid_match {
            let (_, prop_out) = run(
                "busctl",
                &[
                    "--user",
                    "get-property",
                    name,
                    "/StatusNotifierItem",
                    "org.kde.StatusNotifierItem",
                    "Title",
                ],
            );
            prop_out.to_lowercase().contains(&nlow)
        } else {
            true
        };

        if title_match {
            let (rc, _) = run(
                "gdbus",
                &[
                    "call",
                    "--session",
                    "--dest",
                    name,
                    "--object-path",
                    "/StatusNotifierItem",
                    "--method",
                    "org.kde.StatusNotifierItem.Activate",
                    "0",
                    "0",
                ],
            );
            if rc == 0 {
                return true;
            }
        }
    }
    false
}

fn normalize_key(s: &str) -> Option<&'static str> {
    let l = s.trim().to_lowercase();
    if l.is_empty() {
        return None;
    }
    if l.contains("zapfast") {
        Some("zapfast")
    } else if l.contains("telegram") {
        Some("telegram")
    } else if l.contains("discord") {
        Some("discord")
    } else if l.contains("vesktop") {
        Some("vesktop")
    } else if l.contains("chrome") || l.contains("chromium") {
        Some("google-chrome")
    } else if l.contains("firefox") {
        Some("firefox")
    } else if l.contains("signal") {
        Some("signal")
    } else if l.contains("slack") {
        Some("slack")
    } else {
        None
    }
}

fn main() {
    let desktop_entry = env::var("SWAYNC_DESKTOP_ENTRY").unwrap_or_default();
    let app_name = env::var("SWAYNC_APP_NAME").unwrap_or_default();

    let mut keys: Vec<String> = Vec::new();
    for raw in [&desktop_entry, &app_name] {
        if let Some(norm) = normalize_key(raw) {
            if !keys.iter().any(|k| k == norm) {
                keys.push(norm.to_string());
            }
        }
        let trimmed = raw.trim().to_lowercase();
        if !trimmed.is_empty() && !keys.iter().any(|k| k == &trimmed) {
            keys.push(trimmed);
        }
    }

    // Give the app's own D-Bus ActionInvoked("default") handler time to map/unhide
    // its window before falling back to tray StatusNotifierItem.Activate (which toggles).
    std::thread::sleep(std::time::Duration::from_millis(240));

    for key in &keys {
        if let Some(con_id) = find_sway_window(key) {
            let _ = run("swaymsg", &[&format!("[con_id={con_id}] focus")]);
            return;
        }
    }

    for key in &keys {
        if activate_tray_item_for(key) {
            std::thread::sleep(std::time::Duration::from_millis(220));
            if let Some(con_id) = find_sway_window(key) {
                let _ = run("swaymsg", &[&format!("[con_id={con_id}] focus")]);
            }
            return;
        }
    }
}
