use super::util::*;
use gtk4 as gtk;
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::pango;
use gtk::prelude::*;
use gtk4_layer_shell as layer_shell;
use layer_shell::LayerShell;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::rc::Rc;

const CATEGORIES: [(&str, &str); 5] = [
    ("all", "All"),
    ("dev", "Dev & AI"),
    ("internet", "Web"),
    ("media", "Media"),
    ("system", "System"),
];

#[derive(Clone)]
struct AppEntry {
    info: gio::DesktopAppInfo,
    id: String,
    name: String,
    desc: String,
    exe: String,
    keywords: String,
    cat: &'static str,
}

#[derive(Default, Serialize, Deserialize)]
struct UsageMap(HashMap<String, u32>);

fn usage_file() -> std::path::PathBuf {
    home_dir().join(".local/share/obsidian-launcher-usage.json")
}

fn load_usage() -> HashMap<String, u32> {
    fs::read_to_string(usage_file())
        .ok()
        .and_then(|s| serde_json::from_str::<HashMap<String, u32>>(&s).ok())
        .unwrap_or_default()
}

fn save_usage(map: &HashMap<String, u32>) {
    let p = usage_file();
    if let Some(par) = p.parent() {
        let _ = fs::create_dir_all(par);
    }
    if let Ok(json) = serde_json::to_string(map) {
        let _ = fs::write(p, json);
    }
}

fn classify_app(info: &gio::DesktopAppInfo) -> &'static str {
    let cats = info
        .categories()
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    let name = info.name().to_lowercase();
    let id = info
        .id()
        .map(|s| s.to_lowercase())
        .unwrap_or_default();

    if ["deepseek", "hermes", "foot", "code", "vim", "terminal"]
        .iter()
        .any(|k| name.contains(k) || id.contains(k))
        || cats.contains("development")
        || cats.contains("terminalemulator")
    {
        return "dev";
    }
    if ["network", "webbrowser", "email", "chat"]
        .iter()
        .any(|k| cats.contains(k))
    {
        return "internet";
    }
    if ["audiovideo", "audio", "video", "graphics", "photography"]
        .iter()
        .any(|k| cats.contains(k))
    {
        return "media";
    }
    "system"
}

pub struct LauncherWindow {
    pub win: gtk::ApplicationWindow,
    card: gtk::Box,
    search_entry: gtk::Entry,
    count_lbl: gtk::Label,
    scroll: gtk::ScrolledWindow,
    flow: gtk::FlowBox,
    cat_buttons: HashMap<&'static str, gtk::Button>,
    active_cat: Rc<RefCell<&'static str>>,
    usage: Rc<RefCell<HashMap<String, u32>>>,
    all_apps: Rc<RefCell<Vec<AppEntry>>>,
    filtered: Rc<RefCell<Vec<AppEntry>>>,
    tile_buttons: Rc<RefCell<Vec<gtk::Button>>>,
    selected_idx: Rc<Cell<usize>>,
}

impl LauncherWindow {
    pub fn new(app: &libadwaita::Application) -> Rc<Self> {
        let win = gtk::ApplicationWindow::builder()
            .application(app)
            .title("App Launcher")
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
        win.set_namespace("obsidian-launcher");

        let overlay = gtk::Overlay::new();
        let backdrop = gtk::Box::new(gtk::Orientation::Vertical, 0);
        backdrop.add_css_class("launcher-backdrop");
        backdrop.set_hexpand(true);
        backdrop.set_vexpand(true);
        overlay.set_child(Some(&backdrop));

        let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
        card.add_css_class("launcher-card");
        card.set_size_request(740, 534);
        card.set_halign(gtk::Align::Center);
        card.set_valign(gtk::Align::Center);
        overlay.add_overlay(&card);
        win.set_child(Some(&overlay));

        let top_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let brand_lbl = gtk::Label::new(Some("  Obsidian Studio"));
        brand_lbl.set_xalign(0.0);
        brand_lbl.add_css_class("section-title");
        brand_lbl.set_hexpand(true);
        top_hdr.append(&brand_lbl);

        let hint_pill = gtk::Label::new(Some("Super + Space"));
        hint_pill.add_css_class("count-pill");
        top_hdr.append(&hint_pill);
        card.append(&top_hdr);

        let sbox = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        sbox.add_css_class("search-box");
        let sicon = gtk::Label::new(Some("󰍉"));
        sicon.add_css_class("search-icon");
        sbox.append(&sicon);

        let search_entry = gtk::Entry::new();
        search_entry.set_placeholder_text(Some("Search apps, tools, or commands..."));
        search_entry.add_css_class("search-input");
        search_entry.set_hexpand(true);
        sbox.append(&search_entry);

        let count_lbl = gtk::Label::new(Some(""));
        count_lbl.add_css_class("count-pill");
        sbox.append(&count_lbl);
        card.append(&sbox);

        let cat_strip = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        cat_strip.add_css_class("cat-strip");
        cat_strip.set_homogeneous(true);
        let mut cat_buttons = HashMap::new();
        for (cid, clabel) in CATEGORIES {
            let b = gtk::Button::with_label(clabel);
            b.add_css_class("cat-btn");
            cat_strip.append(&b);
            cat_buttons.insert(cid, b);
        }
        card.append(&cat_strip);

        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_vexpand(true);
        scroll.set_margin_bottom(4);

        let flow = gtk::FlowBox::new();
        flow.set_valign(gtk::Align::Start);
        flow.set_max_children_per_line(4);
        flow.set_min_children_per_line(4);
        flow.set_homogeneous(true);
        flow.set_column_spacing(10);
        flow.set_row_spacing(10);
        flow.set_selection_mode(gtk::SelectionMode::None);
        scroll.set_child(Some(&flow));
        card.append(&scroll);

        let hints = gtk::Label::new(Some("Enter: Launch   •   Arrows / Tab: Navigate   •   Esc: Close"));
        hints.set_xalign(0.5);
        hints.add_css_class("hint-bar");
        card.append(&hints);

        let this = Rc::new(Self {
            win,
            card,
            search_entry,
            count_lbl,
            scroll,
            flow,
            cat_buttons,
            active_cat: Rc::new(RefCell::new("all")),
            usage: Rc::new(RefCell::new(load_usage())),
            all_apps: Rc::new(RefCell::new(Vec::new())),
            filtered: Rc::new(RefCell::new(Vec::new())),
            tile_buttons: Rc::new(RefCell::new(Vec::new())),
            selected_idx: Rc::new(Cell::new(0)),
        });

        // Wire signals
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
                me.hide_launcher();
            });
            backdrop.add_controller(click);
        }

        {
            let me = this.clone();
            this.search_entry.connect_changed(move |_| {
                me.apply_filter();
            });
        }

        for (cid, btn) in &this.cat_buttons {
            let me = this.clone();
            let cat = *cid;
            btn.connect_clicked(move |_| {
                me.set_category(cat);
            });
        }

        {
            let me = this.clone();
            let key_ctrl = gtk::EventControllerKey::new();
            key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);
            key_ctrl.connect_key_pressed(move |_, keyval, _, _| {
                if keyval == gdk::Key::Escape {
                    me.hide_launcher();
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter {
                    let idx = me.selected_idx.get();
                    let app_opt = me.filtered.borrow().get(idx).cloned();
                    if let Some(entry) = app_opt {
                        me.launch_app(&entry);
                    }
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::Right {
                    if !me.search_entry.text().is_empty() {
                        return glib::Propagation::Proceed;
                    }
                    me.update_selection(me.selected_idx.get().saturating_add(1));
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::Left {
                    if !me.search_entry.text().is_empty() {
                        return glib::Propagation::Proceed;
                    }
                    me.update_selection(me.selected_idx.get().saturating_sub(1));
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::Down {
                    me.update_selection(me.selected_idx.get().saturating_add(4));
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::Up {
                    me.update_selection(me.selected_idx.get().saturating_sub(4));
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::Tab {
                    let cur = *me.active_cat.borrow();
                    let pos = CATEGORIES.iter().position(|c| c.0 == cur).unwrap_or(0);
                    let next = CATEGORIES[(pos + 1) % CATEGORIES.len()].0;
                    me.set_category(next);
                    me.search_entry.grab_focus();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            this.win.add_controller(key_ctrl);
        }

        this.reload_apps();
        this
    }

    pub fn reload_apps(&self) {
        let usage = load_usage();
        *self.usage.borrow_mut() = usage.clone();

        let mut list = Vec::new();
        for app_info in gio::AppInfo::all() {
            let Ok(dapp) = app_info.downcast::<gio::DesktopAppInfo>() else {
                continue;
            };
            if !dapp.should_show() {
                continue;
            }
            let id = dapp.id().map(|s| s.to_string()).unwrap_or_default();
            if id == "foot-server.desktop" || id == "footclient.desktop" {
                continue;
            }
            let name = dapp.name().to_string();
            let desc = dapp.description().map(|s| s.to_string()).unwrap_or_default();
            let exe = dapp
                .executable()
                .to_string_lossy()
                .to_string();
            let keywords = dapp
                .keywords()
                .into_iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            let cat = classify_app(&dapp);
            list.push(AppEntry {
                info: dapp,
                id,
                name,
                desc,
                exe,
                keywords,
                cat,
            });
        }

        list.sort_by(|a, b| {
            let ua = usage.get(&a.id).copied().unwrap_or(0);
            let ub = usage.get(&b.id).copied().unwrap_or(0);
            ub.cmp(&ua)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        *self.all_apps.borrow_mut() = list;
    }

    pub fn show_launcher(self: &Rc<Self>) {
        self.reload_apps();
        self.search_entry.set_text("");
        self.set_category("all");
        self.scroll.vadjustment().set_value(0.0);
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

    pub fn hide_launcher(&self) {
        if self.win.is_visible() {
            self.win.set_visible(false);
        }
    }

    fn set_category(self: &Rc<Self>, cid: &'static str) {
        *self.active_cat.borrow_mut() = cid;
        for (k, b) in &self.cat_buttons {
            if *k == cid {
                b.add_css_class("active");
            } else {
                b.remove_css_class("active");
            }
        }
        self.apply_filter();
    }

    fn apply_filter(self: &Rc<Self>) {
        let q = self.search_entry.text().trim().to_lowercase();
        let cat = *self.active_cat.borrow();
        let usage = self.usage.borrow();
        let all = self.all_apps.borrow();

        let words: Vec<&str> = q.split_whitespace().collect();
        let mut matches: Vec<(u32, AppEntry)> = Vec::new();

        for app in all.iter() {
            if cat != "all" && app.cat != cat {
                continue;
            }
            let n_low = app.name.to_lowercase();
            let d_low = app.desc.to_lowercase();
            let e_low = app.exe.to_lowercase();
            let k_low = app.keywords.to_lowercase();
            let hay = format!("{n_low} {d_low} {e_low} {k_low}");

            if words.is_empty() || words.iter().all(|w| hay.contains(w)) {
                let mut score: u32 = 0;
                if !q.is_empty() {
                    if n_low.starts_with(&q) {
                        score += 100;
                    } else if n_low.contains(&q) {
                        score += 50;
                    }
                }
                score += usage.get(&app.id).copied().unwrap_or(0).min(40);
                matches.push((score, app.clone()));
            }
        }

        if !q.is_empty() {
            matches.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
            });
        }

        *self.filtered.borrow_mut() = matches.into_iter().map(|m| m.1).collect();
        self.selected_idx.set(0);
        self.render_grid();
    }

    fn render_grid(self: &Rc<Self>) {
        clear_flow(&self.flow);
        self.tile_buttons.borrow_mut().clear();

        let items = self.filtered.borrow();
        self.count_lbl.set_text(&format!("{} apps", items.len()));

        if items.is_empty() {
            let lbl = gtk::Label::new(Some("No matching applications"));
            lbl.add_css_class("app-sub");
            lbl.set_margin_top(40);
            self.flow.append(&lbl);
            return;
        }

        let sel = self.selected_idx.get();
        let mut btns = Vec::with_capacity(items.len());

        for (idx, app) in items.iter().enumerate() {
            let btn = gtk::Button::new();
            btn.add_css_class("app-tile");
            btn.set_can_focus(false);
            if idx == sel {
                btn.add_css_class("selected");
            }

            let vbox = gtk::Box::new(gtk::Orientation::Vertical, 7);
            vbox.set_halign(gtk::Align::Center);
            vbox.set_valign(gtk::Align::Center);

            let img = if let Some(gicon) = app.info.icon() {
                gtk::Image::from_gicon(&gicon)
            } else {
                gtk::Image::from_icon_name("application-x-executable")
            };
            img.set_pixel_size(42);
            vbox.append(&img);

            let name_lbl = gtk::Label::new(Some(&app.name));
            name_lbl.add_css_class("app-name");
            name_lbl.set_max_width_chars(15);
            name_lbl.set_ellipsize(pango::EllipsizeMode::End);
            name_lbl.set_justify(gtk::Justification::Center);
            vbox.append(&name_lbl);

            btn.set_child(Some(&vbox));
            btn.set_tooltip_text(Some(if app.desc.is_empty() {
                &app.name
            } else {
                &app.desc
            }));

            let me = self.clone();
            let entry = app.clone();
            btn.connect_clicked(move |_| {
                me.launch_app(&entry);
            });

            self.flow.append(&btn);
            btns.push(btn);
        }

        *self.tile_buttons.borrow_mut() = btns;
    }

    fn update_selection(&self, new_idx: usize) {
        let btns = self.tile_buttons.borrow();
        if btns.is_empty() {
            return;
        }
        let new_idx = new_idx.min(btns.len() - 1);
        let old = self.selected_idx.get();
        if old < btns.len() {
            btns[old].remove_css_class("selected");
        }
        self.selected_idx.set(new_idx);
        btns[new_idx].add_css_class("selected");

        if let Some(child) = btns[new_idx].parent() {
            let adj = self.scroll.vadjustment();
            if let Some(rect) = child.compute_bounds(&self.flow) {
                let top = rect.y() as f64;
                let bottom = top + rect.height() as f64;
                let cur = adj.value();
                let page = adj.page_size();
                if top < cur {
                    adj.set_value((top - 8.0).max(0.0));
                } else if bottom > cur + page {
                    adj.set_value(bottom - page + 8.0);
                }
            }
        }
    }

    fn launch_app(&self, entry: &AppEntry) {
        {
            let mut u = self.usage.borrow_mut();
            let c = u.entry(entry.id.clone()).or_insert(0);
            *c += 1;
            save_usage(&u);
        }
        self.hide_launcher();

        if let Some(disp) = gdk::Display::default() {
            let ctx = disp.app_launch_context();
            ctx.unsetenv("XDG_ACTIVATION_TOKEN");
            if entry.info.launch(&[], Some(&ctx)).is_ok() {
                return;
            }
        }

        if let Some(cmd) = entry.info.commandline() {
            let mut clean = cmd.to_string_lossy().to_string();
            for pat in ["%f", "%F", "%u", "%U", "%d", "%D", "%n", "%N", "%i", "%c", "%k", "%v", "%m"] {
                clean = clean.replace(pat, "");
            }
            let clean = clean.trim().to_string();
            if !clean.is_empty() {
                if entry.info.boolean("Terminal") {
                    spawn_shell_detached(&format!("foot -e {clean}"));
                } else {
                    spawn_shell_detached(&clean);
                }
            }
        }
    }
}
