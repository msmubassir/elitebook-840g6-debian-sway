use super::util::*;
use gtk4 as gtk;
use gtk4::gdk;
use gtk4::glib;
use gtk4::pango;
use gtk::prelude::*;
use gtk4_layer_shell as layer_shell;
use layer_shell::LayerShell;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;

const TERMINAL_APPS: [&str; 9] = [
    "foot",
    "alacritty",
    "kitty",
    "wezterm",
    "org.gnome.terminal",
    "gnome-terminal-server",
    "konsole",
    "xterm",
    "xfce4-terminal",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipEntry {
    #[serde(rename = "type", default = "default_type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<usize>,
    #[serde(default)]
    pub ts: u64,
    #[serde(default)]
    pub pinned: bool,
}

fn default_type() -> String {
    "text".to_string()
}

fn clip_file() -> PathBuf {
    home_dir().join(".local/share/obsidian-clipboard.json")
}

fn clip_img_dir() -> PathBuf {
    home_dir().join(".local/share/obsidian-clipboard-images")
}

fn item_key(it: &ClipEntry) -> (String, String) {
    if it.kind == "image" {
        ("image".into(), it.hash.clone().unwrap_or_default())
    } else {
        ("text".into(), it.text.clone().unwrap_or_default())
    }
}

fn load_items() -> Vec<ClipEntry> {
    let Ok(data) = fs::read_to_string(clip_file()) else {
        return Vec::new();
    };
    let Ok(raw) = serde_json::from_str::<Vec<ClipEntry>>(&data) else {
        return Vec::new();
    };
    let mut pinned = Vec::new();
    let mut unpinned = Vec::new();
    for it in raw {
        if it.kind == "image" {
            let Some(ref p) = it.path else { continue };
            if !PathBuf::from(p).exists() {
                continue;
            }
        } else if it.text.is_none() {
            continue;
        }
        if it.pinned {
            pinned.push(it);
        } else {
            unpinned.push(it);
        }
    }
    pinned.extend(unpinned);
    pinned
}

fn save_items(items: &mut Vec<ClipEntry>) {
    let cf = clip_file();
    if let Some(p) = cf.parent() {
        let _ = fs::create_dir_all(p);
    }
    let mut pinned = Vec::new();
    let mut unpinned = Vec::new();
    for it in items.drain(..) {
        if it.pinned {
            pinned.push(it);
        } else {
            unpinned.push(it);
        }
    }
    pinned.extend(unpinned);
    *items = pinned;

    let keep: HashSet<String> = items
        .iter()
        .filter(|it| it.kind == "image")
        .filter_map(|it| it.path.clone())
        .collect();
    if let Ok(rd) = fs::read_dir(clip_img_dir()) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_file() && !keep.contains(&p.to_string_lossy().to_string()) {
                let _ = fs::remove_file(p);
            }
        }
    }

    let tmp = cf.with_extension("tmp");
    if let Ok(json) = serde_json::to_string(items) {
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &cf);
        }
    }
}

fn get_focused_app() -> Option<String> {
    let (rc, out, _) = run_cmd("swaymsg", &["-t", "get_tree"]);
    if rc != 0 {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(&out).ok()?;
    fn find_focused(node: &serde_json::Value) -> Option<&serde_json::Value> {
        if node.get("focused").and_then(|v| v.as_bool()) == Some(true) {
            return Some(node);
        }
        for key in ["nodes", "floating_nodes"] {
            if let Some(arr) = node.get(key).and_then(|v| v.as_array()) {
                for ch in arr {
                    if let Some(res) = find_focused(ch) {
                        return Some(res);
                    }
                }
            }
        }
        None
    }
    let focused = find_focused(&val)?;
    let app_id = focused
        .get("app_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    if !app_id.is_empty() {
        return Some(app_id);
    }
    let cls = focused
        .pointer("/window_properties/class")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_lowercase();
    Some(if cls.is_empty() { "unknown".into() } else { cls })
}

pub struct ClipboardWindow {
    pub win: gtk::ApplicationWindow,
    card: gtk::Box,
    search_entry: gtk::Entry,
    count_lbl: gtk::Label,
    list_box: gtk::Box,
    items: Rc<RefCell<Vec<ClipEntry>>>,
    filtered: Rc<RefCell<Vec<ClipEntry>>>,
    row_boxes: Rc<RefCell<Vec<gtk::Box>>>,
    selected_idx: Rc<Cell<usize>>,
    prev_focused_app: Rc<RefCell<Option<String>>>,
}

impl ClipboardWindow {
    pub fn new(app: &libadwaita::Application) -> Rc<Self> {
        let win = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Clipboard History")
            .decorated(false)
            .resizable(true)
            .build();
        win.add_css_class("launcher-win");

        win.init_layer_shell();
        win.set_layer(layer_shell::Layer::Overlay);
        win.set_anchor(layer_shell::Edge::Top, true);
        win.set_anchor(layer_shell::Edge::Bottom, true);
        win.set_anchor(layer_shell::Edge::Left, true);
        win.set_anchor(layer_shell::Edge::Right, true);
        win.set_margin(layer_shell::Edge::Top, 36);
        win.set_exclusive_zone(-1);
        win.set_keyboard_mode(layer_shell::KeyboardMode::Exclusive);
        win.set_namespace("obsidian-clipboard");

        let overlay = gtk::Overlay::new();
        let backdrop = gtk::Box::new(gtk::Orientation::Vertical, 0);
        backdrop.add_css_class("launcher-backdrop");
        backdrop.set_hexpand(true);
        backdrop.set_vexpand(true);
        overlay.set_child(Some(&backdrop));

        let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
        card.add_css_class("launcher-card");
        card.set_size_request(600, 486);
        card.set_halign(gtk::Align::Center);
        card.set_valign(gtk::Align::Center);
        overlay.add_overlay(&card);
        win.set_child(Some(&overlay));

        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let title = gtk::Label::new(Some("󰅌  Clipboard History"));
        title.set_xalign(0.0);
        title.add_css_class("section-title");
        title.set_hexpand(true);
        hdr.append(&title);

        let clear_btn = gtk::Button::with_label("Clear");
        clear_btn.set_tooltip_text(Some("Clear unpinned items"));
        clear_btn.add_css_class("icon-btn");
        hdr.append(&clear_btn);
        card.append(&hdr);

        let sbox = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        sbox.add_css_class("search-box");
        let sicon = gtk::Label::new(Some("󰍉"));
        sicon.add_css_class("search-icon");
        sbox.append(&sicon);

        let search_entry = gtk::Entry::new();
        search_entry.set_placeholder_text(Some("Search clipboard history..."));
        search_entry.add_css_class("search-input");
        search_entry.set_hexpand(true);
        sbox.append(&search_entry);

        let count_lbl = gtk::Label::new(Some(""));
        count_lbl.add_css_class("count-pill");
        sbox.append(&count_lbl);
        card.append(&sbox);

        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_vexpand(true);
        scroll.set_margin_bottom(2);
        let list_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        scroll.set_child(Some(&list_box));
        card.append(&scroll);

        let hints = gtk::Label::new(Some(
            "Click / Enter: Paste (or Copy)   •   󰐃 Pin   •   Esc: Close",
        ));
        hints.set_xalign(0.5);
        hints.add_css_class("hint-bar");
        card.append(&hints);

        let this = Rc::new(Self {
            win,
            card,
            search_entry,
            count_lbl,
            list_box,
            items: Rc::new(RefCell::new(Vec::new())),
            filtered: Rc::new(RefCell::new(Vec::new())),
            row_boxes: Rc::new(RefCell::new(Vec::new())),
            selected_idx: Rc::new(Cell::new(0)),
            prev_focused_app: Rc::new(RefCell::new(None)),
        });

        {
            let me = this.clone();
            let click = gtk::GestureClick::new();
            click.set_button(0);
            click.connect_pressed(move |_, _, x, y| {
                if let Some(ch) = me.win.child() {
                    if let Some(rect) = me.card.compute_bounds(&ch) {
                        if x >= rect.x() as f64
                            && x <= (rect.x() + rect.width()) as f64
                            && y >= rect.y() as f64
                            && y <= (rect.y() + rect.height()) as f64
                        {
                            return;
                        }
                    }
                }
                me.hide_clipboard();
            });
            backdrop.add_controller(click);
        }

        {
            let me = this.clone();
            clear_btn.connect_clicked(move |_| me.clear_unpinned());
        }

        {
            let me = this.clone();
            this.search_entry.connect_changed(move |_| me.apply_filter());
        }

        {
            let me = this.clone();
            let key_ctrl = gtk::EventControllerKey::new();
            key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);
            key_ctrl.connect_key_pressed(move |_, keyval, _, _| {
                if keyval == gdk::Key::Escape {
                    me.hide_clipboard();
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter {
                    let idx = me.selected_idx.get();
                    let it_opt = me.filtered.borrow().get(idx).cloned();
                    if let Some(it) = it_opt {
                        me.activate_item(&it);
                    }
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::Down {
                    let len = me.row_boxes.borrow().len();
                    if len > 0 {
                        let next = (me.selected_idx.get() + 1).min(len - 1);
                        me.update_selection(next);
                    }
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::Up {
                    let next = me.selected_idx.get().saturating_sub(1);
                    me.update_selection(next);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            this.win.add_controller(key_ctrl);
        }

        this
    }

    pub fn show_clipboard(self: &Rc<Self>) {
        *self.prev_focused_app.borrow_mut() = get_focused_app();
        *self.items.borrow_mut() = load_items();
        self.search_entry.set_text("");
        self.apply_filter();
        if !self.win.is_visible() {
            self.win.present();
        }
        let me = self.clone();
        glib::idle_add_local_once(move || {
            me.search_entry.grab_focus();
        });
        let me2 = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
            if me2.win.is_visible() {
                me2.search_entry.grab_focus();
            }
        });
    }

    pub fn hide_clipboard(&self) {
        if self.win.is_visible() {
            self.win.set_visible(false);
        }
    }

    fn update_selection(&self, new_idx: usize) {
        let rows = self.row_boxes.borrow();
        if rows.is_empty() {
            return;
        }
        let new_idx = new_idx.min(rows.len() - 1);
        let old = self.selected_idx.get();
        if old < rows.len() {
            rows[old].remove_css_class("selected");
        }
        self.selected_idx.set(new_idx);
        rows[new_idx].add_css_class("selected");
    }

    fn activate_item(&self, it: &ClipEntry) {
        let focused_app = self.prev_focused_app.borrow().clone();
        self.hide_clipboard();

        if it.kind == "image" {
            if let Some(ref p) = it.path {
                if let Ok(bytes) = fs::read(p) {
                    let mime = it.mime.as_deref().unwrap_or("image/png");
                    if let Ok(mut ch) = Command::new("wl-copy")
                        .args(["--type", mime])
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                    {
                        if let Some(mut stdin) = ch.stdin.take() {
                            let _ = stdin.write_all(&bytes);
                        }
                        let _ = ch.wait();
                    }
                }
            }
        } else if let Some(ref text) = it.text {
            if let Ok(mut ch) = Command::new("wl-copy")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(mut stdin) = ch.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                let _ = ch.wait();
            }
        }

        if let Some(app_name) = focused_app {
            let is_term = TERMINAL_APPS.iter().any(|t| app_name.contains(t));
            glib::timeout_add_local_once(std::time::Duration::from_millis(180), move || {
                if is_term {
                    spawn_detached(
                        "wtype",
                        &[
                            "-d", "25", "-M", "ctrl", "-M", "shift", "-P", "v", "-p", "v", "-m",
                            "shift", "-m", "ctrl",
                        ],
                    );
                } else {
                    spawn_detached(
                        "wtype",
                        &["-d", "25", "-M", "ctrl", "-P", "v", "-p", "v", "-m", "ctrl"],
                    );
                }
            });
        }
    }

    fn toggle_pin(self: &Rc<Self>, it: &ClipEntry) {
        let key = item_key(it);
        {
            let mut items = self.items.borrow_mut();
            for e in items.iter_mut() {
                if item_key(e) == key {
                    e.pinned = !e.pinned;
                    break;
                }
            }
            save_items(&mut items);
        }
        self.apply_filter();
    }

    fn delete_item(self: &Rc<Self>, it: &ClipEntry) {
        let key = item_key(it);
        {
            let mut items = self.items.borrow_mut();
            items.retain(|e| item_key(e) != key);
            save_items(&mut items);
        }
        self.apply_filter();
    }

    fn clear_unpinned(self: &Rc<Self>) {
        {
            let mut items = self.items.borrow_mut();
            items.retain(|e| e.pinned);
            save_items(&mut items);
        }
        self.apply_filter();
    }

    fn apply_filter(self: &Rc<Self>) {
        let q = self.search_entry.text().trim().to_lowercase();
        let items = self.items.borrow();
        let mut out = Vec::new();

        for it in items.iter() {
            if q.is_empty() {
                out.push(it.clone());
            } else if it.kind == "image" {
                if q.contains("image") || q.contains("img") || q.contains("png") {
                    out.push(it.clone());
                }
            } else if let Some(ref t) = it.text {
                if t.to_lowercase().contains(&q) {
                    out.push(it.clone());
                }
            }
        }
        drop(items);

        self.count_lbl.set_text(&format!("{} items", out.len()));
        *self.filtered.borrow_mut() = out.clone();
        self.selected_idx.set(0);

        clear_box(&self.list_box);
        self.row_boxes.borrow_mut().clear();

        if out.is_empty() {
            let empty = gtk::Label::new(Some("Clipboard history is empty"));
            empty.set_xalign(0.5);
            empty.add_css_class("muted-label");
            empty.set_margin_top(28);
            self.list_box.append(&empty);
            return;
        }

        let mut rows = Vec::new();
        for (idx, it) in out.iter().take(35).enumerate() {
            let pinned = it.pinned;
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("item-box");
            if pinned {
                row.add_css_class("connected");
            }
            if idx == 0 {
                row.add_css_class("selected");
            }

            let pick_btn = gtk::Button::new();
            pick_btn.add_css_class("item-row");
            pick_btn.set_hexpand(true);

            if it.kind == "image" {
                let content = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let mut dims = String::from("Image");
                if let Some(ref p) = it.path {
                    if let Ok(tex) = gdk::Texture::from_filename(p) {
                        dims = format!("{}×{}", tex.width(), tex.height());
                        let pic = gtk::Picture::for_paintable(&tex);
                        pic.set_size_request(84, 52);
                        pic.set_content_fit(gtk::ContentFit::Cover);
                        pic.set_can_shrink(true);
                        content.append(&pic);
                    }
                }
                let kb = (it.size.unwrap_or(0) / 1024).max(1);
                let meta_col = gtk::Box::new(gtk::Orientation::Vertical, 2);
                meta_col.set_valign(gtk::Align::Center);
                let t_lbl = gtk::Label::new(Some(&format!("󰋩  Image ({dims})")));
                t_lbl.set_xalign(0.0);
                let s_lbl = gtk::Label::new(Some(&format!("{kb} KB  •  Click to paste/copy")));
                s_lbl.set_xalign(0.0);
                s_lbl.add_css_class("muted-label");
                meta_col.append(&t_lbl);
                meta_col.append(&s_lbl);
                content.append(&meta_col);
                pick_btn.set_child(Some(&content));
            } else {
                let raw = it.text.as_deref().unwrap_or("");
                let single_line: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                let preview = if single_line.chars().count() > 90 {
                    let s: String = single_line.chars().take(90).collect();
                    format!("{s}…")
                } else {
                    single_line
                };
                let lbl = gtk::Label::new(Some(&preview));
                lbl.set_xalign(0.0);
                lbl.set_ellipsize(pango::EllipsizeMode::End);
                pick_btn.set_child(Some(&lbl));
            }

            {
                let me = self.clone();
                let item_c = it.clone();
                pick_btn.connect_clicked(move |_| me.activate_item(&item_c));
            }
            row.append(&pick_btn);

            let pin_btn = gtk::Button::with_label(if pinned { "󰐃" } else { "󰤱" });
            pin_btn.set_tooltip_text(Some(if pinned { "Unpin" } else { "Pin to top" }));
            pin_btn.add_css_class("icon-btn");
            pin_btn.add_css_class("pin-btn");
            if pinned {
                pin_btn.add_css_class("active");
            }
            pin_btn.set_valign(gtk::Align::Center);
            pin_btn.set_size_request(30, 30);
            {
                let me = self.clone();
                let item_c = it.clone();
                pin_btn.connect_clicked(move |_| me.toggle_pin(&item_c));
            }
            row.append(&pin_btn);

            let del_btn = gtk::Button::with_label("󰅖");
            del_btn.set_tooltip_text(Some("Remove"));
            del_btn.add_css_class("close-btn");
            del_btn.set_valign(gtk::Align::Center);
            del_btn.set_size_request(30, 30);
            {
                let me = self.clone();
                let item_c = it.clone();
                del_btn.connect_clicked(move |_| me.delete_item(&item_c));
            }
            row.append(&del_btn);

            self.list_box.append(&row);
            rows.push(row);
        }

        *self.row_boxes.borrow_mut() = rows;
    }
}
