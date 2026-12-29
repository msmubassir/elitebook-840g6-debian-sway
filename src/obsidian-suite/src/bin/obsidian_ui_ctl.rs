use std::env;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

fn runtime_dir() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

fn send_cmd(sock_path: &PathBuf, cmd: &str) -> bool {
    if let Ok(mut stream) = UnixStream::connect(sock_path) {
        let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
        if stream.write_all(format!("{cmd}\n").as_bytes()).is_ok() {
            let mut buf = [0u8; 32];
            let _ = stream.read(&mut buf);
            return true;
        }
    }
    false
}

fn main() {
    let cmd = env::args().nth(1).unwrap_or_else(|| "launcher".to_string());
    let sock_path = runtime_dir().join("obsidian-ui.sock");

    if send_cmd(&sock_path, &cmd) {
        return;
    }

    let daemon_path = env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".local/bin/obsidian-ui-daemon"))
        .unwrap_or_else(|| PathBuf::from("obsidian-ui-daemon"));

    let _ = Command::new(&daemon_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    for _ in 0..80 {
        if send_cmd(&sock_path, &cmd) {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
}
