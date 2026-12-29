use serde::Deserialize;
use std::collections::HashMap;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const IPC_MAGIC: &[u8; 6] = b"i3-ipc";
const IPC_RUN_COMMAND: u32 = 0;
const IPC_SUBSCRIBE: u32 = 2;
const IPC_GET_TREE: u32 = 4;
const IPC_EVENT_WINDOW: u32 = 0x8000_0003;
const IPC_EVENT_WORKSPACE: u32 = 0x8000_0000;

const DEBOUNCE_MS: u64 = 65;
const PULSE_GAP_MS: u64 = 38;
const COOLDOWN_MS: u64 = 220;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_sig(_sig: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

fn setup_signals() {
    unsafe {
        libc::signal(libc::SIGTERM, on_sig as usize);
        libc::signal(libc::SIGINT, on_sig as usize);
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
}

fn try_flock_nonblocking(file: &fs::File) -> bool {
    unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
}

fn runtime_dir() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn ipc_send(stream: &mut UnixStream, msg_type: u32, payload: &str) -> std::io::Result<()> {
    let bytes = payload.as_bytes();
    let len = bytes.len() as u32;
    let mut hdr = [0u8; 14];
    hdr[0..6].copy_from_slice(IPC_MAGIC);
    hdr[6..10].copy_from_slice(&len.to_ne_bytes());
    hdr[10..14].copy_from_slice(&msg_type.to_ne_bytes());
    stream.write_all(&hdr)?;
    if !bytes.is_empty() {
        stream.write_all(bytes)?;
    }
    Ok(())
}

fn ipc_recv(stream: &mut UnixStream) -> std::io::Result<(u32, Vec<u8>)> {
    let mut hdr = [0u8; 14];
    stream.read_exact(&mut hdr)?;
    if &hdr[0..6] != IPC_MAGIC {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "bad i3-ipc magic",
        ));
    }
    let len = u32::from_ne_bytes(hdr[6..10].try_into().unwrap()) as usize;
    let mtype = u32::from_ne_bytes(hdr[10..14].try_into().unwrap());
    if len > 16 * 1024 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "ipc payload too large",
        ));
    }
    let mut buf = vec![0u8; len];
    if len > 0 {
        stream.read_exact(&mut buf)?;
    }
    Ok((mtype, buf))
}

#[derive(Deserialize)]
struct Rect {
    width: i32,
    height: i32,
}

#[derive(Deserialize)]
struct Node {
    id: i64,
    #[serde(rename = "type")]
    node_type: String,
    #[serde(default)]
    layout: String,
    #[serde(default)]
    focus: Vec<i64>,
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    visible: Option<bool>,
    #[serde(default)]
    fullscreen_mode: i32,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    window: Option<i64>,
    #[serde(default)]
    rect: Option<Rect>,
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    floating_nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct WindowEvent {
    #[serde(default)]
    change: String,
    #[serde(default)]
    container: Option<EventContainer>,
}

#[derive(Deserialize)]
struct EventContainer {
    #[serde(default)]
    floating: Option<String>,
}

#[derive(Deserialize)]
struct WorkspaceEvent {
    #[serde(default)]
    change: String,
}

#[derive(Clone, Copy)]
struct Leaf {
    id: i64,
    w: i32,
    h: i32,
    visible: bool,
}

#[derive(Default)]
struct WsScan {
    leaves: Vec<Leaf>,
    focused_id: i64,
    focused_is_floating: bool,
    has_fullscreen: bool,
}

fn walk_tree(
    node: &Node,
    in_ws: bool,
    is_floating_branch: bool,
    parent_visible: bool,
    ws_scan: &mut WsScan,
    all_sizes: &mut HashMap<i64, (i32, i32)>,
) {
    if node.node_type == "workspace" {
        let mut local = WsScan::default();
        let is_tab_or_stack = node.layout == "tabbed" || node.layout == "stacked";
        let active_tab_id = node.focus.first().copied().unwrap_or(-1);

        for ch in &node.nodes {
            let child_vis = if is_tab_or_stack && active_tab_id > 0 && ch.id != active_tab_id {
                false
            } else {
                true
            };
            walk_tree(ch, true, false, child_vis, &mut local, all_sizes);
        }
        for ch in &node.floating_nodes {
            walk_tree(ch, true, true, true, &mut local, all_sizes);
        }

        if local.focused_id != 0 {
            *ws_scan = local;
        }
        return;
    }

    let is_floating_con = node.node_type == "floating_con";
    let is_leaf =
        (node.node_type == "con" || is_floating_con) && (node.app_id.is_some() || node.window.is_some());

    if in_ws && is_leaf {
        let (w, h) = node.rect.as_ref().map(|r| (r.width, r.height)).unwrap_or((0, 0));
        if node.id > 0 {
            all_sizes.insert(node.id, (w, h));
        }
        if node.focused {
            ws_scan.focused_id = node.id;
            ws_scan.focused_is_floating = is_floating_branch || is_floating_con;
        }
        if !is_floating_branch && !is_floating_con && node.fullscreen_mode > 0 {
            ws_scan.has_fullscreen = true;
        }
        let eff_vis = parent_visible && node.visible.unwrap_or(false);
        if !is_floating_branch && !is_floating_con && eff_vis {
            ws_scan.leaves.push(Leaf {
                id: node.id,
                w,
                h,
                visible: eff_vis,
            });
        }
        return;
    }

    let is_tab_or_stack = node.layout == "tabbed" || node.layout == "stacked";
    let active_tab_id = node.focus.first().copied().unwrap_or(-1);

    for ch in &node.nodes {
        let child_vis = if is_tab_or_stack && active_tab_id > 0 && ch.id != active_tab_id {
            false
        } else {
            parent_visible
        };
        walk_tree(ch, in_ws, is_floating_branch, child_vis, ws_scan, all_sizes);
    }
    for ch in &node.floating_nodes {
        walk_tree(ch, in_ws, true, parent_visible, ws_scan, all_sizes);
    }
}

fn run_sway_cmd(cmd_fd: &mut UnixStream, cmd: &str) -> std::io::Result<()> {
    ipc_send(cmd_fd, IPC_RUN_COMMAND, cmd)?;
    let _ = ipc_recv(cmd_fd)?;
    Ok(())
}

fn sync_tree(
    cmd_fd: &mut UnixStream,
    prev_sizes: &mut HashMap<i64, (i32, i32)>,
    allow_pulse: bool,
) -> std::io::Result<()> {
    ipc_send(cmd_fd, IPC_GET_TREE, "")?;
    let (_, raw) = ipc_recv(cmd_fd)?;
    let Ok(root) = serde_json::from_slice::<Node>(&raw) else {
        return Ok(());
    };

    let mut ws_scan = WsScan::default();
    let mut all_sizes = HashMap::new();
    walk_tree(&root, false, false, true, &mut ws_scan, &mut all_sizes);

    if allow_pulse
        && !ws_scan.has_fullscreen
        && !ws_scan.focused_is_floating
        && ws_scan.focused_id != 0
        && ws_scan.leaves.len() >= 2
    {
        let mut to_pulse = Vec::new();
        for lf in &ws_scan.leaves {
            if lf.id == ws_scan.focused_id || !lf.visible {
                continue;
            }
            if let Some(&(pw, ph)) = prev_sizes.get(&lf.id) {
                if pw != lf.w || ph != lf.h {
                    to_pulse.push(lf.id);
                }
            }
        }

        if !to_pulse.is_empty() {
            for cid in to_pulse {
                if STOP.load(Ordering::Relaxed) {
                    break;
                }
                let _ = run_sway_cmd(cmd_fd, &format!("[con_id={cid}] focus"));
                thread::sleep(Duration::from_millis(PULSE_GAP_MS));
            }
            if !STOP.load(Ordering::Relaxed) {
                let _ = run_sway_cmd(cmd_fd, &format!("[con_id={}] focus", ws_scan.focused_id));
            }
        }
    }

    *prev_sizes = all_sizes;
    Ok(())
}

fn is_relevant_window_event(raw: &[u8]) -> bool {
    let Ok(ev) = serde_json::from_slice::<WindowEvent>(raw) else {
        return false;
    };
    let is_new_or_close = ev.change == "new" || ev.change == "close";
    let is_layout = is_new_or_close
        || ev.change == "move"
        || ev.change == "floating"
        || ev.change == "fullscreen_mode";
    if !is_layout {
        return false;
    }
    let is_floating = ev
        .container
        .and_then(|c| c.floating)
        .map(|f| f == "user_on" || f == "auto_on")
        .unwrap_or(false);
    !(is_floating && is_new_or_close)
}

fn is_relevant_workspace_event(raw: &[u8]) -> bool {
    let Ok(ev) = serde_json::from_slice::<WorkspaceEvent>(raw) else {
        return false;
    };
    ev.change == "focus" || ev.change == "move"
}

fn main() {
    setup_signals();

    let lock_path = runtime_dir().join("sway-sync.lock");
    let Ok(lock_file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&lock_path)
    else {
        return;
    };
    if !try_flock_nonblocking(&lock_file) {
        return;
    }

    let Ok(sock) = env::var("SWAYSOCK") else {
        return;
    };
    if sock.is_empty() {
        return;
    }

    let Ok(mut ev_fd) = UnixStream::connect(&sock) else {
        return;
    };
    let Ok(mut cmd_fd) = UnixStream::connect(&sock) else {
        return;
    };

    if ipc_send(&mut ev_fd, IPC_SUBSCRIBE, r#"["window","workspace"]"#).is_err() {
        return;
    }
    if ipc_recv(&mut ev_fd).is_err() {
        return;
    }

    let mut prev_sizes: HashMap<i64, (i32, i32)> = HashMap::new();
    let _ = sync_tree(&mut cmd_fd, &mut prev_sizes, false);

    let mut pending = false;
    let mut due_at = Instant::now();
    let mut cooldown_until = Instant::now();

    while !STOP.load(Ordering::Relaxed) {
        let timeout_ms: libc::c_int = if pending {
            let now = Instant::now();
            if due_at > now {
                due_at.duration_since(now).as_millis() as libc::c_int
            } else {
                0
            }
        } else {
            -1
        };

        let mut pfd = libc::pollfd {
            fd: ev_fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let pr = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        if pr < 0 {
            if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            break;
        }
        if pr == 0 && pending {
            pending = false;
            let allow = Instant::now() >= cooldown_until;
            if sync_tree(&mut cmd_fd, &mut prev_sizes, allow).is_err() {
                break;
            }
            cooldown_until = Instant::now() + Duration::from_millis(COOLDOWN_MS);
            continue;
        }
        if (pfd.revents & (libc::POLLHUP | libc::POLLERR)) != 0 {
            break;
        }
        if (pfd.revents & libc::POLLIN) != 0 {
            let Ok((mtype, raw)) = ipc_recv(&mut ev_fd) else {
                break;
            };
            let relevant = match mtype {
                IPC_EVENT_WINDOW => is_relevant_window_event(&raw),
                IPC_EVENT_WORKSPACE => is_relevant_workspace_event(&raw),
                _ => false,
            };
            if relevant {
                pending = true;
                due_at = Instant::now() + Duration::from_millis(DEBOUNCE_MS);
            }
        }
    }
}
