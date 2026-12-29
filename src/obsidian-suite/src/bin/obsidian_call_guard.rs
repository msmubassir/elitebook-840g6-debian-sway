use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::zvariant::OwnedValue;

#[derive(Serialize, Deserialize)]
struct CallInfo {
    id: u32,
    app_name: String,
    desktop_entry: String,
    app_icon: String,
    image_path: String,
    summary: String,
    body: String,
    actions: Vec<String>,
}

fn runtime_dir() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn looks_like_call(cat: &str, summary: &str, body: &str) -> bool {
    let cl = cat.to_lowercase();
    if cl.contains("call") || cl.contains("ringing") {
        return true;
    }
    let text = format!("{summary} {body}").to_lowercase();
    if text.contains("missed call") || text.contains("call ended") || text.contains("declined") {
        return false;
    }
    [
        "incoming voice call",
        "incoming video call",
        "incoming group voice call",
        "incoming group video call",
        "incoming call",
        "voice call",
        "video call",
        "audio call",
        "group call",
        "calling you",
        "is calling",
        "call from",
        "started a call",
        "ringing",
    ]
    .iter()
    .any(|kw| text.contains(kw))
}

fn looks_like_call_end(summary: &str, body: &str) -> bool {
    let text = format!("{summary} {body}").to_lowercase();
    ["missed call", "call ended", "declined", "cancelled", "canceled"]
        .iter()
        .any(|kw| text.contains(kw))
}

fn has_native_call_actions(actions: &[String]) -> bool {
    // D-Bus actions come in [key, label, key, label, ...] pairs
    let mut non_default_buttons = 0;
    for pair in actions.chunks(2) {
        let key = pair[0].to_lowercase();
        let label = pair.get(1).map(|s| s.to_lowercase()).unwrap_or_default();
        if key != "default" && !label.is_empty() {
            non_default_buttons += 1;
        }
    }
    non_default_buttons >= 2
}

fn hint_str(hints: &HashMap<String, OwnedValue>, key: &str) -> String {
    hints
        .get(key)
        .and_then(|v| String::try_from(v.clone()).ok())
        .unwrap_or_default()
}

fn is_dnd_active(conn: &Connection) -> bool {
    let Ok(proxy) = zbus::blocking::Proxy::new(
        conn,
        "org.erikreider.swaync.cc",
        "/org/erikreider/swaync/cc",
        "org.erikreider.swaync.cc",
    ) else {
        return false;
    };
    proxy
        .call::<_, _, (bool, bool, u32, bool)>("GetSubscribeData", &())
        .map(|(dnd, _, _, _)| dnd)
        .unwrap_or(false)
}

fn spawn_ctl(cmd: &str) {
    let ctl = env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".local/bin/obsidian-ui-ctl"))
        .unwrap_or_else(|| PathBuf::from("obsidian-ui-ctl"));
    let cmd_s = cmd.to_string();
    thread::spawn(move || {
        let _ = Command::new(ctl)
            .arg(&cmd_s)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

fn main() {
    let lock_path = runtime_dir().join("obsidian-call-guard.lock");
    let Ok(lock_file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&lock_path)
    else {
        return;
    };
    {
        use std::os::unix::io::AsRawFd;
        if unsafe { libc::flock(lock_file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return;
        }
    }

    let query_conn = Connection::session().ok();
    let Ok(mon_conn) = Connection::session() else {
        return;
    };

    let rules = [
        "type='method_call',interface='org.freedesktop.Notifications',member='Notify'",
        "type='method_return',sender='org.freedesktop.Notifications'",
        "type='signal',interface='org.freedesktop.Notifications',member='NotificationClosed'",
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

    if mon_res.is_err() {
        return;
    }

    let mut pending_call_serials: HashMap<u32, CallInfo> = HashMap::new();
    let mut active_call_id: Option<u32> = None;
    let mut active_call_sender: Option<String> = None;

    let iter = zbus::blocking::MessageIterator::from(&mon_conn);
    for msg_res in iter {
        let Ok(msg) = msg_res else {
            break;
        };
        let hdr = msg.header();
        let mtype = msg.message_type();

        if mtype == zbus::message::Type::MethodCall
            && hdr.member().map(|m| m.as_str()) == Some("Notify")
        {
            let Ok((app_name, _replaces_id, app_icon, summary, body, actions, hints, _timeout)) =
                msg.body().deserialize::<(
                    String,
                    u32,
                    String,
                    String,
                    String,
                    Vec<String>,
                    HashMap<String, OwnedValue>,
                    i32,
                )>()
            else {
                continue;
            };

            let cat = hint_str(&hints, "category");
            let desktop_entry = hint_str(&hints, "desktop-entry");
            let image_path = hint_str(&hints, "image-path");

            if looks_like_call(&cat, &summary, &body) {
                if has_native_call_actions(&actions) {
                    // SwayNC natively renders interactive Accept/Decline buttons for this app
                    continue;
                }
                if query_conn.as_ref().map(is_dnd_active).unwrap_or(false) {
                    continue;
                }
                let serial = hdr.primary().serial_num().get();
                let info = CallInfo {
                    id: 0,
                    app_name,
                    desktop_entry,
                    app_icon,
                    image_path,
                    summary,
                    body,
                    actions,
                };
                pending_call_serials.insert(serial, info);
            } else if looks_like_call_end(&summary, &body)
                && active_call_sender.as_deref() == Some(app_name.as_str())
            {
                active_call_sender = None;
                active_call_id = None;
                spawn_ctl("call-hide");
            }
        } else if mtype == zbus::message::Type::MethodReturn {
            if let Some(reply_serial) = hdr.reply_serial() {
                if let Some(mut info) = pending_call_serials.remove(&reply_serial.get()) {
                    if let Ok(nid) = msg.body().deserialize::<u32>() {
                        info.id = nid;
                        if let Ok(json) = serde_json::to_string(&info) {
                            let p = runtime_dir().join("obsidian-call.json");
                            let _ = fs::write(p, json);
                            active_call_id = Some(nid);
                            active_call_sender = Some(info.app_name.clone());
                            // Hide SwayNC's buttonless popup while keeping it in drawer, then show Call Banner
                            thread::sleep(Duration::from_millis(80));
                            let _ = Command::new("swaync-client")
                                .args(["--hide-latest", "-sw"])
                                .stdin(Stdio::null())
                                .stdout(Stdio::null())
                                .stderr(Stdio::null())
                                .status();
                            spawn_ctl("call");
                        }
                    }
                }
            }
        } else if mtype == zbus::message::Type::Signal
            && hdr.member().map(|m| m.as_str()) == Some("NotificationClosed")
        {
            if let Ok((nid, _reason)) = msg.body().deserialize::<(u32, u32)>() {
                if active_call_id == Some(nid) {
                    active_call_id = None;
                    active_call_sender = None;
                    spawn_ctl("call-hide");
                }
            }
        }
    }
}
