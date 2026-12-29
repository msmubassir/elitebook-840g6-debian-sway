use super::util::*;
use gtk4 as gtk;
use gtk4::gdk;
use gtk4::gio;
use gtk4::pango;
use gtk::prelude::*;
use gtk4_layer_shell as layer_shell;
use layer_shell::LayerShell;
use serde::Deserialize;
use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

#[derive(Debug, Clone, Deserialize)]
pub struct CallInfo {
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub desktop_entry: String,
    #[serde(default)]
    pub app_icon: String,
    #[serde(default)]
    pub image_path: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub actions: Vec<String>,
}

pub struct CallBannerWindow {
    pub win: gtk::ApplicationWindow,
    avatar_box: gtk::Box,
    app_badge: gtk::Label,
    caller_lbl: gtk::Label,
    status_lbl: gtk::Label,
    accept_btn: gtk::Button,
    decline_btn: gtk::Button,
    current_call: Rc<RefCell<Option<CallInfo>>>,
}

fn find_sway_window(needle: &str) -> Option<i64> {
    let (rc, out, _) = run_cmd("swaymsg", &["-t", "get_tree"]);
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
    let (_, out, _) = run_cmd("busctl", &["--user", "--list"]);
    let nlow = needle.to_lowercase();

    let (_, ps_out, _) = run_cmd("ps", &["-eo", "pid,comm"]);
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
            let (_, prop_out, _) = run_cmd(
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
            let (rc, _, _) = run_cmd(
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

fn focus_calling_app(info: &CallInfo) {
    let candidates: Vec<String> = [
        info.desktop_entry.trim(),
        info.app_name.trim(),
        info.app_icon.trim(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .map(|s| s.to_lowercase())
    .collect();

    for cand in &candidates {
        let key = if cand.contains("zapfast") {
            "zapfast"
        } else if cand.contains("telegram") {
            "telegram"
        } else if cand.contains("discord") {
            "discord"
        } else if cand.contains("vesktop") {
            "vesktop"
        } else if cand.contains("chrome") {
            "google-chrome"
        } else if cand.contains("firefox") {
            "firefox"
        } else {
            cand.as_str()
        };

        if let Some(con_id) = find_sway_window(key) {
            let _ = run_cmd("swaymsg", &[&format!("[con_id={con_id}] focus")]);
            return;
        }
        if activate_tray_item_for(key) {
            return;
        }
    }
}

impl CallBannerWindow {
    pub fn new(app: &libadwaita::Application) -> Rc<Self> {
        let win = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Incoming Call")
            .decorated(false)
            .resizable(false)
            .build();
        win.add_css_class("obsidian-popup");

        win.init_layer_shell();
        win.set_layer(layer_shell::Layer::Overlay);
        win.set_anchor(layer_shell::Edge::Top, true);
        win.set_anchor(layer_shell::Edge::Right, true);
        win.set_margin(layer_shell::Edge::Top, 40);
        win.set_margin(layer_shell::Edge::Right, 14);
        win.set_exclusive_zone(-1);
        win.set_keyboard_mode(layer_shell::KeyboardMode::None);
        win.set_namespace("obsidian-call");

        let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
        card.add_css_class("call-card");
        card.set_size_request(368, -1);

        let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);

        let avatar_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        avatar_box.set_valign(gtk::Align::Center);
        top_row.append(&avatar_box);

        let meta_col = gtk::Box::new(gtk::Orientation::Vertical, 3);
        meta_col.set_hexpand(true);
        meta_col.set_valign(gtk::Align::Center);

        let hdr_line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let app_badge = gtk::Label::new(Some("CALL"));
        app_badge.add_css_class("call-badge");
        app_badge.set_halign(gtk::Align::Start);
        hdr_line.append(&app_badge);

        let ring_lbl = gtk::Label::new(Some("●  Ringing"));
        ring_lbl.add_css_class("call-ringing-pill");
        hdr_line.append(&ring_lbl);
        meta_col.append(&hdr_line);

        let caller_lbl = gtk::Label::new(Some("Incoming Call"));
        caller_lbl.set_xalign(0.0);
        caller_lbl.add_css_class("section-title");
        caller_lbl.set_ellipsize(pango::EllipsizeMode::End);
        meta_col.append(&caller_lbl);

        let status_lbl = gtk::Label::new(Some("Incoming voice call"));
        status_lbl.set_xalign(0.0);
        status_lbl.add_css_class("muted-label");
        status_lbl.set_ellipsize(pango::EllipsizeMode::End);
        meta_col.append(&status_lbl);

        top_row.append(&meta_col);
        card.append(&top_row);

        let btn_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        btn_row.set_homogeneous(true);

        let accept_btn = gtk::Button::with_label("󰏲  Receive");
        accept_btn.add_css_class("call-accept-btn");
        let decline_btn = gtk::Button::with_label("󰏴  Dismiss");
        decline_btn.add_css_class("call-decline-btn");

        btn_row.append(&accept_btn);
        btn_row.append(&decline_btn);
        card.append(&btn_row);

        win.set_child(Some(&card));

        let this = Rc::new(Self {
            win,
            avatar_box,
            app_badge,
            caller_lbl,
            status_lbl,
            accept_btn,
            decline_btn,
            current_call: Rc::new(RefCell::new(None)),
        });

        {
            let me = this.clone();
            this.accept_btn.connect_clicked(move |_| {
                let info_opt = me.current_call.borrow().clone();
                me.hide_call();
                if let Some(info) = info_opt {
                    std::thread::spawn(move || {
                        if info.id > 0 {
                            let _ = run_cmd(
                                "busctl",
                                &[
                                    "--user",
                                    "call",
                                    "org.freedesktop.Notifications",
                                    "/org/freedesktop/Notifications",
                                    "org.freedesktop.Notifications",
                                    "CloseNotification",
                                    "u",
                                    &info.id.to_string(),
                                ],
                            );
                        }
                        focus_calling_app(&info);
                    });
                }
            });
        }

        {
            let me = this.clone();
            this.decline_btn.connect_clicked(move |_| {
                let info_opt = me.current_call.borrow().clone();
                me.hide_call();
                if let Some(info) = info_opt {
                    if info.id > 0 {
                        std::thread::spawn(move || {
                            let _ = run_cmd(
                                "busctl",
                                &[
                                    "--user",
                                    "call",
                                    "org.freedesktop.Notifications",
                                    "/org/freedesktop/Notifications",
                                    "org.freedesktop.Notifications",
                                    "CloseNotification",
                                    "u",
                                    &info.id.to_string(),
                                ],
                            );
                        });
                    }
                }
            });
        }

        this
    }

    pub fn show_from_runtime_file(self: &Rc<Self>) {
        let p = runtime_dir().join("obsidian-call.json");
        let Ok(raw) = fs::read_to_string(p) else {
            return;
        };
        let Ok(info) = serde_json::from_str::<CallInfo>(&raw) else {
            return;
        };
        self.show_call(info);
    }

    pub fn show_call(self: &Rc<Self>, info: CallInfo) {
        clear_box(&self.avatar_box);

        let mut loaded_avatar = false;
        if !info.image_path.is_empty() {
            let path = info
                .image_path
                .strip_prefix("file://")
                .unwrap_or(&info.image_path);
            if let Ok(pb) = gtk4::gdk_pixbuf::Pixbuf::from_file_at_scale(path, 48, 48, true) {
                let tex = gdk::Texture::for_pixbuf(&pb);
                let pic = gtk::Picture::for_paintable(&tex);
                pic.set_size_request(48, 48);
                pic.set_halign(gtk::Align::Center);
                pic.set_valign(gtk::Align::Center);
                pic.set_hexpand(false);
                pic.set_vexpand(false);
                pic.set_content_fit(gtk::ContentFit::Cover);
                pic.set_can_shrink(true);
                pic.add_css_class("call-avatar");
                self.avatar_box.append(&pic);
                loaded_avatar = true;
            }
        }
        if !loaded_avatar {
            let icon_name = if !info.app_icon.is_empty() {
                info.app_icon.as_str()
            } else if !info.desktop_entry.is_empty() {
                info.desktop_entry.as_str()
            } else {
                "call-start"
            };
            let gicon = gio::ThemedIcon::from_names(&[icon_name, "call-start", "audio-headset"]);
            let img = gtk::Image::from_gicon(&gicon);
            img.set_pixel_size(42);
            self.avatar_box.append(&img);
        }

        let app_label = if info.app_name.is_empty() {
            "Call".to_string()
        } else {
            info.app_name.clone()
        };
        self.app_badge.set_text(&app_label);

        let caller = if info.summary.is_empty() {
            "Incoming Call".to_string()
        } else {
            info.summary.clone()
        };
        self.caller_lbl.set_text(&caller);

        let body = if info.body.is_empty() {
            "Incoming call".to_string()
        } else {
            info.body.clone()
        };
        self.status_lbl.set_text(&body);

        *self.current_call.borrow_mut() = Some(info);
        if !self.win.is_visible() {
            self.win.present();
        }
    }

    pub fn hide_call(&self) {
        *self.current_call.borrow_mut() = None;
        if self.win.is_visible() {
            self.win.set_visible(false);
        }
    }
}
