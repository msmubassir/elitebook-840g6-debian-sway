use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_ITEMS: usize = 50;
const MAX_TEXT_BYTES: usize = 100_000;
const MAX_IMG_BYTES: usize = 10_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClipEntry {
    #[serde(rename = "type", default = "default_type")]
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<usize>,
    #[serde(default)]
    ts: u64,
    #[serde(default)]
    pinned: bool,
}

fn default_type() -> String {
    "text".to_string()
}

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_items(clip_file: &PathBuf) -> Vec<ClipEntry> {
    if let Ok(data) = fs::read_to_string(clip_file) {
        if let Ok(v) = serde_json::from_str::<Vec<ClipEntry>>(&data) {
            return v;
        }
    }
    Vec::new()
}

fn save_items(clip_file: &PathBuf, img_dir: &PathBuf, items: Vec<ClipEntry>) {
    if let Some(p) = clip_file.parent() {
        let _ = fs::create_dir_all(p);
    }
    let mut pinned = Vec::new();
    let mut unpinned = Vec::new();
    for it in items {
        if it.pinned {
            pinned.push(it);
        } else if unpinned.len() < MAX_ITEMS {
            unpinned.push(it);
        }
    }
    let mut final_list = pinned;
    final_list.extend(unpinned);

    let keep_paths: HashSet<String> = final_list
        .iter()
        .filter(|it| it.kind == "image")
        .filter_map(|it| it.path.clone())
        .collect();

    if let Ok(entries) = fs::read_dir(img_dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_file() {
                let ps = p.to_string_lossy().to_string();
                if !keep_paths.contains(&ps) {
                    let _ = fs::remove_file(&p);
                }
            }
        }
    }

    let tmp = clip_file.with_extension("tmp");
    if let Ok(json) = serde_json::to_string(&final_list) {
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, clip_file);
        }
    }
}

fn get_mime_types() -> Vec<String> {
    let out = Command::new("wl-paste")
        .arg("--list-types")
        .stderr(Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn main() {
    // Drain stdin passed by wl-paste --watch so it doesn't SIGPIPE
    let mut stdin_buf = vec![0u8; MAX_TEXT_BYTES];
    let _ = io::stdin().read(&mut stdin_buf);

    let types = get_mime_types();
    if types.is_empty() {
        return;
    }

    let home = home_dir();
    let clip_file = home.join(".local/share/obsidian-clipboard.json");
    let img_dir = home.join(".local/share/obsidian-clipboard-images");

    let img_mime = ["image/png", "image/jpeg", "image/webp"]
        .into_iter()
        .find(|cand| types.iter().any(|t| t == cand));

    let mut items = load_items(&clip_file);

    if let Some(mime) = img_mime {
        let out = Command::new("wl-paste")
            .args(["--type", mime])
            .stderr(Stdio::null())
            .output();
        let data = match out {
            Ok(o) if !o.stdout.is_empty() && o.stdout.len() <= MAX_IMG_BYTES => o.stdout,
            _ => return,
        };
        let mut hasher = Sha256::new();
        hasher.update(&data);
        let hex: String = hasher
            .finalize()
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect();
        let ext = mime.split('/').last().unwrap_or("png");
        let _ = fs::create_dir_all(&img_dir);
        let img_path = img_dir.join(format!("{hex}.{ext}"));
        if !img_path.exists() {
            let _ = fs::write(&img_path, &data);
        }
        let img_path_str = img_path.to_string_lossy().to_string();

        let was_pinned = items
            .iter()
            .any(|it| it.kind == "image" && it.hash.as_deref() == Some(&hex) && it.pinned);
        items.retain(|it| !(it.kind == "image" && it.hash.as_deref() == Some(&hex)));

        items.insert(
            0,
            ClipEntry {
                kind: "image".to_string(),
                text: None,
                mime: Some(mime.to_string()),
                path: Some(img_path_str),
                hash: Some(hex),
                size: Some(data.len()),
                ts: now_secs(),
                pinned: was_pinned,
            },
        );
        save_items(&clip_file, &img_dir, items);
        return;
    }

    if types.iter().any(|t| t.starts_with("text/plain")) {
        let mut raw = Command::new("wl-paste")
            .args(["--no-newline", "--type", "text/plain;charset=utf-8"])
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success() && !o.stdout.is_empty())
            .map(|o| o.stdout);

        if raw.is_none() {
            raw = Command::new("wl-paste")
                .arg("--no-newline")
                .stderr(Stdio::null())
                .output()
                .ok()
                .filter(|o| o.status.success() && !o.stdout.is_empty())
                .map(|o| o.stdout);
        }

        let Some(bytes) = raw else { return };
        if bytes.len() > MAX_TEXT_BYTES {
            return;
        }
        let text = String::from_utf8_lossy(&bytes).to_string();
        if text.trim().is_empty() {
            return;
        }

        let was_pinned = items
            .iter()
            .any(|it| it.kind == "text" && it.text.as_deref() == Some(&text) && it.pinned);
        items.retain(|it| !(it.kind == "text" && it.text.as_deref() == Some(&text)));

        items.insert(
            0,
            ClipEntry {
                kind: "text".to_string(),
                text: Some(text),
                mime: None,
                path: None,
                hash: None,
                size: None,
                ts: now_secs(),
                pinned: was_pinned,
            },
        );
        save_items(&clip_file, &img_dir, items);
    }
}
