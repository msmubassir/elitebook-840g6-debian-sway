mod ui;

use gtk4 as gtk;
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use ui::call::CallBannerWindow;
use ui::clipboard::ClipboardWindow;
use ui::css::CSS;
use ui::launcher::LauncherWindow;
use ui::panel::ObsidianPanelWindow;
use ui::util::{runtime_dir, trim_memory};

fn try_flock_nonblocking(file: &fs::File) -> bool {
    use std::os::unix::io::AsRawFd;
    unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
}

struct DaemonState {
    app: adw::Application,
    hold_guard: RefCell<Option<gio::ApplicationHoldGuard>>,
    panel: RefCell<Option<Rc<ObsidianPanelWindow>>>,
    launcher: RefCell<Option<Rc<LauncherWindow>>>,
    clipboard: RefCell<Option<Rc<ClipboardWindow>>>,
    call_banner: RefCell<Option<Rc<CallBannerWindow>>>,
    last_cmd: RefCell<(String, Instant)>,
    reclaim_id: RefCell<Option<glib::SourceId>>,
    socket_bound: Cell<bool>,
}

impl DaemonState {
    fn cancel_reclaim(&self) {
        if let Some(id) = self.reclaim_id.borrow_mut().take() {
            id.remove();
        }
    }

    fn schedule_reclaim(self: &Rc<Self>) {
        self.cancel_reclaim();
        let me = self.clone();
        let id = glib::timeout_add_seconds_local_once(60, move || {
            *me.reclaim_id.borrow_mut() = None;
            let p_vis = me.panel.borrow().as_ref().map(|p| p.win.is_visible()).unwrap_or(false);
            if !p_vis {
                if let Some(p) = me.panel.borrow_mut().take() {
                    p.win.destroy();
                }
            }
            let l_vis = me.launcher.borrow().as_ref().map(|l| l.win.is_visible()).unwrap_or(false);
            if !l_vis {
                if let Some(l) = me.launcher.borrow_mut().take() {
                    l.win.destroy();
                }
            }
            let c_vis = me.clipboard.borrow().as_ref().map(|c| c.win.is_visible()).unwrap_or(false);
            if !c_vis {
                if let Some(c) = me.clipboard.borrow_mut().take() {
                    c.win.destroy();
                }
            }
            let call_vis = me.call_banner.borrow().as_ref().map(|cb| cb.win.is_visible()).unwrap_or(false);
            if !call_vis {
                if let Some(cb) = me.call_banner.borrow_mut().take() {
                    cb.win.destroy();
                }
            }
            trim_memory();
            if me.panel.borrow().is_none()
                && me.launcher.borrow().is_none()
                && me.clipboard.borrow().is_none()
                && me.call_banner.borrow().is_none()
            {
                if me.socket_bound.get() {
                    let _ = fs::remove_file(runtime_dir().join("obsidian-ui.sock"));
                }
                me.hold_guard.borrow_mut().take();
                me.app.quit();
            }
        });
        *self.reclaim_id.borrow_mut() = Some(id);
    }

    fn close_panel(self: &Rc<Self>) {
        if let Some(ref p) = *self.panel.borrow() {
            p.hide_panel();
            self.schedule_reclaim();
        }
    }

    fn close_launcher(self: &Rc<Self>) {
        if let Some(ref l) = *self.launcher.borrow() {
            l.hide_launcher();
            self.schedule_reclaim();
        }
    }

    fn close_clipboard(self: &Rc<Self>) {
        if let Some(ref c) = *self.clipboard.borrow() {
            c.hide_clipboard();
            self.schedule_reclaim();
        }
    }

    fn handle_command(self: &Rc<Self>, cmd: &str) {
        let now = Instant::now();
        {
            let mut lc = self.last_cmd.borrow_mut();
            if lc.0 == cmd && now.duration_since(lc.1) < Duration::from_millis(150) {
                return;
            }
            *lc = (cmd.to_string(), now);
        }
        self.cancel_reclaim();

        match cmd {
            "hide" => {
                self.close_panel();
                self.close_launcher();
                self.close_clipboard();
            }
            "launcher" => {
                self.close_panel();
                self.close_clipboard();
                let is_vis = self
                    .launcher
                    .borrow()
                    .as_ref()
                    .map(|l| l.win.is_visible())
                    .unwrap_or(false);
                if is_vis {
                    self.close_launcher();
                } else {
                    let l = {
                        let mut slot = self.launcher.borrow_mut();
                        if slot.is_none() {
                            let lw = LauncherWindow::new(&self.app);
                            let me = self.clone();
                            lw.win.connect_destroy(move |_| {
                                *me.launcher.borrow_mut() = None;
                                trim_memory();
                            });
                            *slot = Some(lw);
                        }
                        slot.as_ref().unwrap().clone()
                    };
                    l.show_launcher();
                }
            }
            "clipboard" => {
                self.close_panel();
                self.close_launcher();
                let is_vis = self
                    .clipboard
                    .borrow()
                    .as_ref()
                    .map(|c| c.win.is_visible())
                    .unwrap_or(false);
                if is_vis {
                    self.close_clipboard();
                } else {
                    let c = {
                        let mut slot = self.clipboard.borrow_mut();
                        if slot.is_none() {
                            let cw = ClipboardWindow::new(&self.app);
                            let me = self.clone();
                            cw.win.connect_destroy(move |_| {
                                *me.clipboard.borrow_mut() = None;
                                trim_memory();
                            });
                            *slot = Some(cw);
                        }
                        slot.as_ref().unwrap().clone()
                    };
                    c.show_clipboard();
                }
            }
            "wifi" | "bluetooth" | "audio" | "notifications" | "power" => {
                self.close_launcher();
                self.close_clipboard();
                let same_vis = self
                    .panel
                    .borrow()
                    .as_ref()
                    .map(|p| {
                        p.cancel_blur_timer();
                        p.win.is_visible() && p.current_tab.borrow().as_str() == cmd
                    })
                    .unwrap_or(false);
                if same_vis {
                    self.close_panel();
                } else {
                    let p = {
                        let mut slot = self.panel.borrow_mut();
                        if slot.is_none() {
                            let pw = ObsidianPanelWindow::new(&self.app);
                            let me = self.clone();
                            pw.win.connect_destroy(move |_| {
                                *me.panel.borrow_mut() = None;
                                trim_memory();
                            });
                            *slot = Some(pw);
                        }
                        slot.as_ref().unwrap().clone()
                    };
                    p.show_tab(cmd);
                }
            }
            "call" => {
                let cb = {
                    let mut slot = self.call_banner.borrow_mut();
                    if slot.is_none() {
                        let cw = CallBannerWindow::new(&self.app);
                        let me = self.clone();
                        cw.win.connect_destroy(move |_| {
                            *me.call_banner.borrow_mut() = None;
                            trim_memory();
                        });
                        *slot = Some(cw);
                    }
                    slot.as_ref().unwrap().clone()
                };
                cb.show_from_runtime_file();
            }
            "call-hide" => {
                if let Some(ref cb) = *self.call_banner.borrow() {
                    cb.hide_call();
                    self.schedule_reclaim();
                }
            }
            _ => {}
        }
    }
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        std::env::set_var("GSK_RENDERER", "cairo");
    }

    let lock_path = runtime_dir().join("obsidian-ui.lock");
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

    let app = adw::Application::builder()
        .application_id("dev.obsidian.ui.daemon")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    app.connect_activate(move |app| {
        let hold_guard = app.hold();
        let provider = gtk::CssProvider::new();
        provider.load_from_string(CSS);
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);

        let sock_path = runtime_dir().join("obsidian-ui.sock");
        let _ = fs::remove_file(&sock_path);
        let listener = match UnixListener::bind(&sock_path) {
            Ok(l) => l,
            Err(_) => return,
        };

        let state = Rc::new(DaemonState {
            app: app.clone(),
            hold_guard: RefCell::new(Some(hold_guard)),
            panel: RefCell::new(None),
            launcher: RefCell::new(None),
            clipboard: RefCell::new(None),
            call_banner: RefCell::new(None),
            last_cmd: RefCell::new((String::new(), Instant::now() - Duration::from_secs(5))),
            reclaim_id: RefCell::new(None),
            socket_bound: Cell::new(true),
        });

        let (tx, rx) = mpsc::channel::<String>();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(1000)));
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() {
                    let cmd = line.trim().to_string();
                    if !cmd.is_empty() {
                        let _ = tx.send(cmd);
                    }
                }
                let mut writer = stream;
                let _ = writer.write_all(b"OK\n");
            }
        });

        let st = state.clone();
        glib::timeout_add_local(Duration::from_millis(15), move || {
            while let Ok(cmd) = rx.try_recv() {
                st.handle_command(&cmd);
            }
            glib::ControlFlow::Continue
        });

        glib::idle_add_local_once(|| trim_memory());
    });

    app.run_with_args::<&str>(&[]);

    let _ = fs::remove_file(runtime_dir().join("obsidian-ui.sock"));
    drop(lock_file);
}
