use super::util::*;
use gtk4 as gtk;
use gtk4::gdk;
use gtk4::glib;
use gtk4::pango;
use gtk::prelude::*;
use gtk4_layer_shell as layer_shell;
use layer_shell::LayerShell;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone)]
struct WifiNet {
    ssid: String,
    in_use: bool,
    sig: i32,
    sec: String,
    saved_con: Option<String>,
}

#[derive(Clone)]
struct BtDev {
    mac: String,
    name: String,
    conn: bool,
    paired: bool,
    icon: &'static str,
}

#[derive(Clone)]
struct AudioEndpoint {
    id: String,
    name: String,
    is_def: bool,
}

#[derive(Clone)]
struct NotifItem {
    id: i64,
    app_name: String,
    summary: String,
    body: String,
}

pub struct ObsidianPanelWindow {
    pub win: gtk::ApplicationWindow,
    card: gtk::Box,
    stack: gtk::Stack,
    tab_buttons: HashMap<&'static str, gtk::Button>,
    pub current_tab: Rc<RefCell<String>>,
    last_opened_at: Rc<Cell<Instant>>,
    blur_timer_id: Rc<RefCell<Option<glib::SourceId>>>,

    // Wi-Fi widgets
    wifi_spinner: gtk::Spinner,
    wifi_switch: gtk::Switch,
    wifi_status_lbl: gtk::Label,
    wifi_list: gtk::Box,
    selected_ssid: Rc<RefCell<Option<String>>>,
    wifi_busy: Rc<Cell<bool>>,
    syncing_switch: Rc<Cell<bool>>,

    // Bluetooth widgets
    bt_spinner: gtk::Spinner,
    bt_switch: gtk::Switch,
    bt_status_lbl: gtk::Label,
    bt_list: gtk::Box,
    selected_bt_mac: Rc<RefCell<Option<String>>>,
    bt_busy: Rc<Cell<bool>>,

    // Audio & Brightness widgets
    vol_mute_btn: gtk::Button,
    vol_scale: gtk::Scale,
    vol_lbl: gtk::Label,
    mic_mute_btn: gtk::Button,
    mic_scale: gtk::Scale,
    mic_lbl: gtk::Label,
    bri_scale: gtk::Scale,
    bri_lbl: gtk::Label,
    sink_list: gtk::Box,
    source_list: gtk::Box,
    syncing_audio: Rc<Cell<bool>>,

    // Notifications widgets
    dnd_switch: gtk::Switch,
    dnd_updating: Rc<Cell<bool>>,
    notif_status_lbl: gtk::Label,
    notif_list: gtk::Box,

    // Power widgets
    bat_lbl: gtk::Label,
    prof_buttons: HashMap<&'static str, gtk::Button>,
}

impl ObsidianPanelWindow {
    pub fn new(app: &libadwaita::Application) -> Rc<Self> {
        let win = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Obsidian Control")
            .decorated(false)
            .resizable(true)
            .build();
        win.add_css_class("obsidian-popup");

        win.init_layer_shell();
        win.set_layer(layer_shell::Layer::Overlay);
        win.set_anchor(layer_shell::Edge::Top, true);
        win.set_anchor(layer_shell::Edge::Bottom, true);
        win.set_anchor(layer_shell::Edge::Left, true);
        win.set_anchor(layer_shell::Edge::Right, true);
        win.set_margin(layer_shell::Edge::Top, 36);
        win.set_exclusive_zone(-1);
        win.set_keyboard_mode(layer_shell::KeyboardMode::Exclusive);
        win.set_namespace("obsidian-panel");

        let overlay = gtk::Overlay::new();
        let backdrop = gtk::Box::new(gtk::Orientation::Vertical, 0);
        backdrop.set_hexpand(true);
        backdrop.set_vexpand(true);
        overlay.set_child(Some(&backdrop));

        let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
        card.add_css_class("popup-card");
        card.set_size_request(470, -1);
        card.set_halign(gtk::Align::End);
        card.set_valign(gtk::Align::Start);
        card.set_margin_top(6);
        card.set_margin_end(14);
        overlay.add_overlay(&card);
        win.set_child(Some(&overlay));

        let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let tab_strip = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        tab_strip.add_css_class("tab-strip");
        tab_strip.set_homogeneous(true);
        tab_strip.set_hexpand(true);

        let mut tab_buttons = HashMap::new();
        for (tid, label) in [
            ("wifi", "󰖩  Wi-Fi"),
            ("bluetooth", "󰂯  BT"),
            ("audio", "󰕾  Audio"),
            ("notifications", "󰂚  Notif"),
            ("power", "⏻  Power"),
        ] {
            let btn = gtk::Button::with_label(label);
            btn.add_css_class("tab-btn");
            tab_strip.append(&btn);
            tab_buttons.insert(tid, btn);
        }
        top_row.append(&tab_strip);

        let close_btn = gtk::Button::with_label("󰅖");
        close_btn.set_tooltip_text(Some("Close (Esc)"));
        close_btn.add_css_class("close-btn");
        close_btn.set_valign(gtk::Align::Center);
        close_btn.set_size_request(34, 34);
        top_row.append(&close_btn);
        card.append(&top_row);

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(100);
        stack.set_vhomogeneous(false);
        card.append(&stack);

        // --- Build Wi-Fi Page ---
        let wifi_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let wifi_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let wifi_title = gtk::Label::new(Some("Wi-Fi Networks"));
        wifi_title.set_xalign(0.0);
        wifi_title.add_css_class("section-title");
        wifi_title.set_hexpand(true);
        wifi_hdr.append(&wifi_title);

        let wifi_spinner = gtk::Spinner::new();
        wifi_hdr.append(&wifi_spinner);

        let wifi_rescan_btn = gtk::Button::with_label("󰑐");
        wifi_rescan_btn.set_tooltip_text(Some("Rescan networks"));
        wifi_rescan_btn.add_css_class("icon-btn");
        wifi_hdr.append(&wifi_rescan_btn);

        let wifi_switch = gtk::Switch::new();
        wifi_switch.set_valign(gtk::Align::Center);
        wifi_hdr.append(&wifi_switch);
        wifi_box.append(&wifi_hdr);

        let wifi_status_lbl = gtk::Label::new(Some(""));
        wifi_status_lbl.set_xalign(0.0);
        wifi_status_lbl.add_css_class("muted-label");
        wifi_box.append(&wifi_status_lbl);

        let wifi_scroll = gtk::ScrolledWindow::new();
        wifi_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        wifi_scroll.set_min_content_height(240);
        wifi_scroll.set_max_content_height(380);
        wifi_scroll.set_vexpand(true);
        wifi_scroll.set_propagate_natural_height(true);

        let wifi_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
        wifi_list.add_css_class("list-card");
        wifi_scroll.set_child(Some(&wifi_list));
        wifi_box.append(&wifi_scroll);
        stack.add_named(&wifi_box, Some("wifi"));

        // --- Build Bluetooth Page ---
        let bt_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let bt_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let bt_title = gtk::Label::new(Some("Bluetooth Devices"));
        bt_title.set_xalign(0.0);
        bt_title.add_css_class("section-title");
        bt_title.set_hexpand(true);
        bt_hdr.append(&bt_title);

        let bt_spinner = gtk::Spinner::new();
        bt_hdr.append(&bt_spinner);

        let bt_scan_btn = gtk::Button::with_label("󰂰  Scan");
        bt_scan_btn.add_css_class("icon-btn");
        bt_hdr.append(&bt_scan_btn);

        let bt_switch = gtk::Switch::new();
        bt_switch.set_valign(gtk::Align::Center);
        bt_hdr.append(&bt_switch);
        bt_box.append(&bt_hdr);

        let bt_status_lbl = gtk::Label::new(Some(""));
        bt_status_lbl.set_xalign(0.0);
        bt_status_lbl.add_css_class("muted-label");
        bt_box.append(&bt_status_lbl);

        let bt_scroll = gtk::ScrolledWindow::new();
        bt_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        bt_scroll.set_min_content_height(110);
        bt_scroll.set_max_content_height(380);
        bt_scroll.set_vexpand(true);
        bt_scroll.set_propagate_natural_height(true);

        let bt_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
        bt_list.add_css_class("list-card");
        bt_scroll.set_child(Some(&bt_list));
        bt_box.append(&bt_scroll);
        stack.add_named(&bt_box, Some("bluetooth"));

        // --- Build Audio & Brightness Page ---
        let audio_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let audio_title = gtk::Label::new(Some("Audio & Brightness"));
        audio_title.set_xalign(0.0);
        audio_title.add_css_class("section-title");
        audio_box.append(&audio_title);

        let sliders = gtk::Box::new(gtk::Orientation::Vertical, 10);
        sliders.add_css_class("list-card");
        sliders.set_margin_bottom(2);

        let v_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let vol_mute_btn = gtk::Button::with_label("󰕾");
        vol_mute_btn.add_css_class("icon-btn");
        v_row.append(&vol_mute_btn);
        let vol_scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
        vol_scale.set_hexpand(true);
        vol_scale.set_margin_end(4);
        vol_scale.set_draw_value(false);
        v_row.append(&vol_scale);
        let vol_lbl = gtk::Label::new(Some("0%"));
        vol_lbl.set_xalign(1.0);
        vol_lbl.set_width_chars(5);
        v_row.append(&vol_lbl);
        sliders.append(&v_row);

        let m_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let mic_mute_btn = gtk::Button::with_label("󰍬");
        mic_mute_btn.add_css_class("icon-btn");
        m_row.append(&mic_mute_btn);
        let mic_scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
        mic_scale.set_hexpand(true);
        mic_scale.set_margin_end(4);
        mic_scale.set_draw_value(false);
        m_row.append(&mic_scale);
        let mic_lbl = gtk::Label::new(Some("0%"));
        mic_lbl.set_xalign(1.0);
        mic_lbl.set_width_chars(5);
        m_row.append(&mic_lbl);
        sliders.append(&m_row);

        let b_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let b_icon = gtk::Label::new(Some("󰃠"));
        b_icon.add_css_class("static-icon-chip");
        b_row.append(&b_icon);
        let bri_scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 5.0, 100.0, 1.0);
        bri_scale.set_hexpand(true);
        bri_scale.set_margin_end(4);
        bri_scale.set_draw_value(false);
        b_row.append(&bri_scale);
        let bri_lbl = gtk::Label::new(Some("0%"));
        bri_lbl.set_xalign(1.0);
        bri_lbl.set_width_chars(5);
        b_row.append(&bri_lbl);
        sliders.append(&b_row);
        audio_box.append(&sliders);

        let dev_scroll = gtk::ScrolledWindow::new();
        dev_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        dev_scroll.set_max_content_height(410);
        dev_scroll.set_propagate_natural_height(true);

        let dev_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let out_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let ol = gtk::Label::new(Some("Output Devices"));
        ol.set_xalign(0.0);
        ol.add_css_class("muted-label");
        ol.set_hexpand(true);
        out_hdr.append(&ol);
        let mixer_btn = gtk::Button::with_label("Full Mixer");
        mixer_btn.add_css_class("icon-btn");
        out_hdr.append(&mixer_btn);
        dev_box.append(&out_hdr);

        let sink_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
        sink_list.add_css_class("list-card");
        dev_box.append(&sink_list);

        let in_lbl = gtk::Label::new(Some("Input Devices (Microphone)"));
        in_lbl.set_xalign(0.0);
        in_lbl.add_css_class("muted-label");
        in_lbl.set_margin_top(2);
        dev_box.append(&in_lbl);

        let source_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
        source_list.add_css_class("list-card");
        dev_box.append(&source_list);

        dev_scroll.set_child(Some(&dev_box));
        audio_box.append(&dev_scroll);
        stack.add_named(&audio_box, Some("audio"));

        // --- Build Notifications Page ---
        let notif_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let notif_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let notif_title = gtk::Label::new(Some("Notifications"));
        notif_title.set_xalign(0.0);
        notif_title.add_css_class("section-title");
        notif_title.set_hexpand(true);
        notif_hdr.append(&notif_title);

        let notif_clear_btn = gtk::Button::with_label("Clear");
        notif_clear_btn.set_tooltip_text(Some("Clear all notifications and history"));
        notif_clear_btn.add_css_class("icon-btn");
        notif_hdr.append(&notif_clear_btn);
        notif_box.append(&notif_hdr);

        let dnd_card = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        dnd_card.add_css_class("list-card");
        let dnd_labels = gtk::Box::new(gtk::Orientation::Vertical, 2);
        dnd_labels.set_hexpand(true);
        let dnd_title = gtk::Label::new(Some("Do Not Disturb"));
        dnd_title.set_xalign(0.0);
        let dnd_sub = gtk::Label::new(Some("Silence popup banners (still saved to history)"));
        dnd_sub.set_xalign(0.0);
        dnd_sub.add_css_class("muted-label");
        dnd_labels.append(&dnd_title);
        dnd_labels.append(&dnd_sub);
        dnd_card.append(&dnd_labels);

        let dnd_switch = gtk::Switch::new();
        dnd_switch.set_valign(gtk::Align::Center);
        dnd_card.append(&dnd_switch);
        notif_box.append(&dnd_card);

        let notif_status_lbl = gtk::Label::new(Some(""));
        notif_status_lbl.set_xalign(0.0);
        notif_status_lbl.add_css_class("muted-label");
        notif_box.append(&notif_status_lbl);

        let notif_scroll = gtk::ScrolledWindow::new();
        notif_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        notif_scroll.set_max_content_height(340);
        notif_scroll.set_propagate_natural_height(true);
        let notif_list = gtk::Box::new(gtk::Orientation::Vertical, 6);
        notif_scroll.set_child(Some(&notif_list));
        notif_box.append(&notif_scroll);
        stack.add_named(&notif_box, Some("notifications"));

        // --- Build Power Page ---
        let power_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let power_title = gtk::Label::new(Some("Power & Session"));
        power_title.set_xalign(0.0);
        power_title.add_css_class("section-title");
        power_box.append(&power_title);

        let bat_lbl = gtk::Label::new(Some(""));
        bat_lbl.set_xalign(0.0);
        bat_lbl.add_css_class("muted-label");
        power_box.append(&bat_lbl);

        let prof_lbl = gtk::Label::new(Some("Power Profile"));
        prof_lbl.set_xalign(0.0);
        prof_lbl.add_css_class("muted-label");
        power_box.append(&prof_lbl);

        let prof_strip = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        prof_strip.add_css_class("tab-strip");
        prof_strip.set_homogeneous(true);
        let mut prof_buttons = HashMap::new();
        for (pid, plabel) in [
            ("power-saver", "󰌪  Saver"),
            ("balanced", "󰗑  Balanced"),
            ("performance", "󱐋  Perf"),
        ] {
            let b = gtk::Button::with_label(plabel);
            b.add_css_class("tab-btn");
            prof_strip.append(&b);
            prof_buttons.insert(pid, b);
        }
        power_box.append(&prof_strip);

        let grid = gtk::Grid::builder()
            .column_spacing(8)
            .row_spacing(8)
            .column_homogeneous(true)
            .build();
        let pwr_lock = gtk::Button::with_label("󰌾  Lock");
        pwr_lock.add_css_class("power-tile");
        let pwr_susp = gtk::Button::with_label("󰤄  Suspend");
        pwr_susp.add_css_class("power-tile");
        let pwr_log = gtk::Button::with_label("󰗽  Logout");
        pwr_log.add_css_class("power-tile");
        let pwr_reb = gtk::Button::with_label("󰜉  Reboot");
        pwr_reb.add_css_class("power-tile");
        pwr_reb.add_css_class("danger");
        grid.attach(&pwr_lock, 0, 0, 1, 1);
        grid.attach(&pwr_susp, 1, 0, 1, 1);
        grid.attach(&pwr_log, 0, 1, 1, 1);
        grid.attach(&pwr_reb, 1, 1, 1, 1);
        power_box.append(&grid);

        let pwr_shut = gtk::Button::with_label("⏻  Shutdown");
        pwr_shut.add_css_class("power-tile");
        pwr_shut.add_css_class("danger");
        power_box.append(&pwr_shut);
        stack.add_named(&power_box, Some("power"));

        let this = Rc::new(Self {
            win,
            card,
            stack,
            tab_buttons,
            current_tab: Rc::new(RefCell::new("wifi".to_string())),
            last_opened_at: Rc::new(Cell::new(Instant::now())),
            blur_timer_id: Rc::new(RefCell::new(None)),
            wifi_spinner,
            wifi_switch,
            wifi_status_lbl,
            wifi_list,
            selected_ssid: Rc::new(RefCell::new(None)),
            wifi_busy: Rc::new(Cell::new(false)),
            syncing_switch: Rc::new(Cell::new(false)),
            bt_spinner,
            bt_switch,
            bt_status_lbl,
            bt_list,
            selected_bt_mac: Rc::new(RefCell::new(None)),
            bt_busy: Rc::new(Cell::new(false)),
            vol_mute_btn,
            vol_scale,
            vol_lbl,
            mic_mute_btn,
            mic_scale,
            mic_lbl,
            bri_scale,
            bri_lbl,
            sink_list,
            source_list,
            syncing_audio: Rc::new(Cell::new(false)),
            dnd_switch,
            dnd_updating: Rc::new(Cell::new(false)),
            notif_status_lbl,
            notif_list,
            bat_lbl,
            prof_buttons,
        });

        // Wire backdrop click & Escape & active blur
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
                me.hide_panel();
            });
            backdrop.add_controller(click);
        }

        {
            let me = this.clone();
            let key_ctrl = gtk::EventControllerKey::new();
            key_ctrl.connect_key_pressed(move |_, keyval, _, _| {
                if keyval == gdk::Key::Escape {
                    me.hide_panel();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            this.win.add_controller(key_ctrl);
        }

        {
            let me = this.clone();
            this.win.connect_is_active_notify(move |w| {
                if !w.is_visible() {
                    me.cancel_blur_timer();
                    return;
                }
                if me.last_opened_at.get().elapsed() < Duration::from_millis(400) {
                    return;
                }
                if !w.is_active() {
                    me.cancel_blur_timer();
                    let me2 = me.clone();
                    let id = glib::timeout_add_local_once(Duration::from_millis(250), move || {
                        *me2.blur_timer_id.borrow_mut() = None;
                        if me2.win.is_visible()
                            && !me2.win.is_active()
                            && me2.last_opened_at.get().elapsed() >= Duration::from_millis(400)
                        {
                            me2.hide_panel();
                        }
                    });
                    *me.blur_timer_id.borrow_mut() = Some(id);
                } else {
                    me.cancel_blur_timer();
                }
            });
        }

        // Tab switches & close
        for (tid, btn) in &this.tab_buttons {
            let me = this.clone();
            let tab = *tid;
            btn.connect_clicked(move |_| me.switch_tab(tab));
        }
        {
            let me = this.clone();
            close_btn.connect_clicked(move |_| me.hide_panel());
        }

        // Wi-Fi signals
        {
            let me = this.clone();
            wifi_rescan_btn.connect_clicked(move |_| me.refresh_wifi(true, None));
        }
        {
            let me = this.clone();
            this.wifi_switch.connect_state_set(move |_, state| {
                if me.syncing_switch.get() || me.wifi_busy.get() {
                    return glib::Propagation::Proceed;
                }
                me.wifi_busy.set(true);
                me.wifi_spinner.start();
                let (tx, rx) = std::sync::mpsc::channel::<()>();
                thread::spawn(move || {
                    run_cmd("nmcli", &["radio", "wifi", if state { "on" } else { "off" }]);
                    if state {
                        thread::sleep(Duration::from_millis(1200));
                    }
                    let _ = tx.send(());
                });
                let me2 = me.clone();
                glib::idle_add_local(move || {
                    if rx.try_recv().is_ok() {
                        me2.wifi_busy.set(false);
                        me2.refresh_wifi(false, None);
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                });
                glib::Propagation::Proceed
            });
        }

        // BT signals
        {
            let me = this.clone();
            bt_scan_btn.connect_clicked(move |_| me.refresh_bt(true, None));
        }
        {
            let me = this.clone();
            this.bt_switch.connect_state_set(move |_, state| {
                if me.syncing_switch.get() || me.bt_busy.get() {
                    return glib::Propagation::Proceed;
                }
                me.bt_busy.set(true);
                me.bt_spinner.start();
                let (tx, rx) = std::sync::mpsc::channel::<()>();
                thread::spawn(move || {
                    run_cmd("bluetoothctl", &["power", if state { "on" } else { "off" }]);
                    thread::sleep(Duration::from_millis(500));
                    let _ = tx.send(());
                });
                let me2 = me.clone();
                glib::idle_add_local(move || {
                    if rx.try_recv().is_ok() {
                        me2.bt_busy.set(false);
                        me2.refresh_bt(false, None);
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                });
                glib::Propagation::Proceed
            });
        }

        // Audio signals
        {
            let me = this.clone();
            this.vol_mute_btn.connect_clicked(move |_| me.toggle_mute("@DEFAULT_AUDIO_SINK@"));
        }
        {
            let me = this.clone();
            this.mic_mute_btn.connect_clicked(move |_| me.toggle_mute("@DEFAULT_AUDIO_SOURCE@"));
        }
        {
            let me = this.clone();
            mixer_btn.connect_clicked(move |_| {
                spawn_detached("pavucontrol", &[]);
                me.hide_panel();
            });
        }
        {
            let me = this.clone();
            this.vol_scale.connect_value_changed(move |sc| {
                if me.syncing_audio.get() {
                    return;
                }
                let val = sc.value() as i32;
                me.vol_lbl.set_text(&format!("{val}%"));
                spawn_detached("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{val}%")]);
            });
        }
        {
            let me = this.clone();
            this.mic_scale.connect_value_changed(move |sc| {
                if me.syncing_audio.get() {
                    return;
                }
                let val = sc.value() as i32;
                me.mic_lbl.set_text(&format!("{val}%"));
                spawn_detached("wpctl", &["set-volume", "@DEFAULT_AUDIO_SOURCE@", &format!("{val}%")]);
            });
        }
        {
            let me = this.clone();
            this.bri_scale.connect_value_changed(move |sc| {
                if me.syncing_audio.get() {
                    return;
                }
                let val = sc.value() as i32;
                me.bri_lbl.set_text(&format!("{val}%"));
                spawn_detached("brightnessctl", &["set", &format!("{val}%")]);
            });
        }

        // Notifications signals
        {
            let me = this.clone();
            notif_clear_btn.connect_clicked(move |_| me.notif_clear_all());
        }
        {
            let me = this.clone();
            this.dnd_switch.connect_state_set(move |_, state| {
                if me.dnd_updating.get() {
                    return glib::Propagation::Proceed;
                }
                if state {
                    run_cmd("makoctl", &["mode", "-a", "do-not-disturb"]);
                } else {
                    run_cmd("makoctl", &["mode", "-r", "do-not-disturb"]);
                }
                let me2 = me.clone();
                glib::idle_add_local_once(move || me2.refresh_notifications());
                glib::Propagation::Proceed
            });
        }

        // Power signals
        for (pid, btn) in &this.prof_buttons {
            let me = this.clone();
            let p = *pid;
            btn.connect_clicked(move |_| {
                run_cmd("powerprofilesctl", &["set", p]);
                me.refresh_power();
            });
        }
        {
            let me = this.clone();
            pwr_lock.connect_clicked(move |_| {
                me.hide_panel();
                spawn_detached("swaylock", &["-f"]);
            });
        }
        {
            let me = this.clone();
            pwr_susp.connect_clicked(move |_| {
                me.hide_panel();
                spawn_detached("systemctl", &["suspend"]);
            });
        }
        {
            let me = this.clone();
            pwr_log.connect_clicked(move |_| {
                me.hide_panel();
                spawn_detached("swaymsg", &["exit"]);
            });
        }
        {
            let me = this.clone();
            pwr_reb.connect_clicked(move |_| {
                me.hide_panel();
                spawn_detached("systemctl", &["reboot", "--no-wall"]);
            });
        }
        {
            let me = this.clone();
            pwr_shut.connect_clicked(move |_| {
                me.hide_panel();
                spawn_detached("systemctl", &["poweroff", "--no-wall"]);
            });
        }

        this
    }

    pub fn cancel_blur_timer(&self) {
        if let Some(id) = self.blur_timer_id.borrow_mut().take() {
            id.remove();
        }
    }

    pub fn show_tab(self: &Rc<Self>, tab_id: &str) {
        self.cancel_blur_timer();
        self.last_opened_at.set(Instant::now());
        self.switch_tab(tab_id);
        if !self.win.is_visible() {
            self.win.present();
        }
    }

    pub fn hide_panel(&self) {
        self.cancel_blur_timer();
        if self.win.is_visible() {
            self.win.set_visible(false);
        }
    }

    pub fn switch_tab(self: &Rc<Self>, tab_id: &str) {
        *self.current_tab.borrow_mut() = tab_id.to_string();
        for (tid, btn) in &self.tab_buttons {
            if *tid == tab_id {
                btn.add_css_class("active");
            } else {
                btn.remove_css_class("active");
            }
        }
        self.stack.set_visible_child_name(tab_id);
        match tab_id {
            "wifi" => self.refresh_wifi(false, None),
            "bluetooth" => self.refresh_bt(false, None),
            "audio" => self.refresh_audio(),
            "notifications" => self.refresh_notifications(),
            "power" => self.refresh_power(),
            _ => {}
        }
    }

    // ==================== WI-FI ====================
    pub fn refresh_wifi(self: &Rc<Self>, rescan: bool, status_override: Option<String>) {
        self.wifi_spinner.start();
        if let Some(ref msg) = status_override {
            self.wifi_status_lbl.set_text(msg);
        } else {
            self.wifi_status_lbl.set_text(if rescan {
                "Scanning networks..."
            } else {
                "Refreshing..."
            });
        }

        let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<WifiNet>, Option<String>, Option<String>)>();
        thread::spawn(move || {
            let (_, r_out, _) = run_cmd("nmcli", &["radio", "wifi"]);
            let radio = r_out.trim() == "enabled";
            let mut nets = Vec::new();
            let mut active_con: Option<String> = None;
            let mut wifi_dev: Option<String> = None;

            let (_, d_out, _) = run_cmd("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "dev", "status"]);
            for line in d_out.lines() {
                let parts = split_nmcli_escaped(line);
                if parts.len() >= 4 && parts[1] == "wifi" {
                    wifi_dev = Some(parts[0].clone());
                    if parts[2] == "connected" && !parts[3].is_empty() {
                        active_con = Some(parts[3].clone());
                    }
                    break;
                }
            }

            if radio {
                if rescan {
                    let _ = run_cmd("nmcli", &["dev", "wifi", "rescan"]);
                }
                let mut saved_map: HashMap<String, String> = HashMap::new();
                let (_, s_out, _) = run_cmd("nmcli", &["-t", "-f", "NAME,TYPE", "con", "show"]);
                for line in s_out.lines() {
                    let parts = split_nmcli_escaped(line);
                    if parts.len() >= 2 && parts[1] == "802-11-wireless" {
                        let cname = &parts[0];
                        let (_, ssid_r, _) = run_cmd("nmcli", &["-g", "802-11-wireless.ssid", "con", "show", cname]);
                        let real_ssid = if ssid_r.trim().is_empty() {
                            cname.clone()
                        } else {
                            ssid_r.trim().to_string()
                        };
                        saved_map.insert(real_ssid, cname.clone());
                    }
                }

                let (_, w_out, _) = run_cmd("nmcli", &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list"]);
                let mut seen: HashMap<String, WifiNet> = HashMap::new();
                for line in w_out.lines() {
                    let parts = split_nmcli_escaped(line);
                    if parts.len() < 4 {
                        continue;
                    }
                    let in_use = parts[0].trim() == "*";
                    let ssid = parts[1].trim().to_string();
                    if ssid.is_empty() {
                        continue;
                    }
                    let sig = parts[2].trim().parse::<i32>().unwrap_or(0);
                    let sec = parts[3].trim().to_string();
                    let replace = match seen.get(&ssid) {
                        None => true,
                        Some(prev) => in_use || sig > prev.sig,
                    };
                    if replace {
                        seen.insert(
                            ssid.clone(),
                            WifiNet {
                                saved_con: saved_map.get(&ssid).cloned(),
                                ssid,
                                in_use,
                                sig,
                                sec,
                            },
                        );
                    }
                }
                nets = seen.into_values().collect();
                nets.sort_by(|a, b| {
                    b.in_use
                        .cmp(&a.in_use)
                        .then_with(|| b.sig.cmp(&a.sig))
                        .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
                });
            }

            let _ = tx.send((radio, nets, wifi_dev, active_con));
        });

        let me = self.clone();
        glib::idle_add_local(move || {
            if let Ok((enabled, nets, wifi_dev, active_con)) = rx.try_recv() {
                me.render_wifi(enabled, nets, wifi_dev, active_con, status_override.clone());
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn render_wifi(
        self: &Rc<Self>,
        enabled: bool,
        nets: Vec<WifiNet>,
        wifi_dev: Option<String>,
        active_con: Option<String>,
        status_override: Option<String>,
    ) {
        self.wifi_spinner.stop();
        self.syncing_switch.set(true);
        self.wifi_switch.set_active(enabled);
        self.syncing_switch.set(false);
        clear_box(&self.wifi_list);

        if !enabled {
            self.wifi_status_lbl.set_text(
                status_override
                    .as_deref()
                    .unwrap_or("Wi-Fi is turned off"),
            );
            let lbl = gtk::Label::new(Some("Turn on Wi-Fi switch to view networks"));
            lbl.add_css_class("muted-label");
            lbl.set_margin_top(20);
            lbl.set_margin_bottom(20);
            self.wifi_list.append(&lbl);
            return;
        }

        let connected_name = nets
            .iter()
            .find(|n| n.in_use)
            .map(|n| n.ssid.clone())
            .or(active_con.clone());

        if let Some(ref msg) = status_override {
            self.wifi_status_lbl.set_text(msg);
        } else if let Some(ref cn) = connected_name {
            self.wifi_status_lbl.set_text(&format!("Connected to {cn}"));
        } else {
            self.wifi_status_lbl
                .set_text(&format!("{} networks available", nets.len()));
        }

        if nets.is_empty() {
            let lbl = gtk::Label::new(Some("No networks found. Click rescan."));
            lbl.add_css_class("muted-label");
            lbl.set_margin_top(20);
            lbl.set_margin_bottom(20);
            self.wifi_list.append(&lbl);
            return;
        }

        let sel_ssid = self.selected_ssid.borrow().clone();
        for n in nets {
            let wrapper = gtk::Box::new(gtk::Orientation::Vertical, 6);
            let icon = if n.sig >= 75 {
                "󰤨"
            } else if n.sig >= 50 {
                "󰤥"
            } else if n.sig >= 25 {
                "󰤢"
            } else {
                "󰤟"
            };

            if n.in_use {
                let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
                card.add_css_class("item-box");
                card.add_css_class("connected");

                let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                top_row.append(&gtk::Label::new(Some(icon)));
                let name_lbl = gtk::Label::new(Some(&n.ssid));
                name_lbl.set_xalign(0.0);
                name_lbl.set_hexpand(true);
                name_lbl.set_ellipsize(pango::EllipsizeMode::End);
                top_row.append(&name_lbl);

                let sig_lbl = gtk::Label::new(Some(&format!("{}%", n.sig)));
                sig_lbl.add_css_class("muted-label");
                top_row.append(&sig_lbl);

                let badge = gtk::Label::new(Some("Connected"));
                badge.add_css_class("badge-connected");
                top_row.append(&badge);
                card.append(&top_row);

                let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let con_target = n
                    .saved_con
                    .clone()
                    .or(active_con.clone())
                    .unwrap_or_else(|| n.ssid.clone());

                let disc_btn = gtk::Button::with_label("󰅖  Disconnect");
                disc_btn.add_css_class("icon-btn");
                disc_btn.add_css_class("pill-btn");
                disc_btn.set_hexpand(true);
                {
                    let me = self.clone();
                    let wdev = wifi_dev.clone();
                    let ct = con_target.clone();
                    let ss = n.ssid.clone();
                    disc_btn.connect_clicked(move |_| me.wifi_disconnect(wdev.clone(), ct.clone(), ss.clone()));
                }

                let forget_btn = gtk::Button::with_label("󰆴  Forget");
                forget_btn.add_css_class("action-danger");
                forget_btn.add_css_class("pill-btn");
                {
                    let me = self.clone();
                    let ct = con_target.clone();
                    let ss = n.ssid.clone();
                    forget_btn.connect_clicked(move |_| me.wifi_forget(ct.clone(), ss.clone()));
                }

                actions.append(&disc_btn);
                actions.append(&forget_btn);
                card.append(&actions);
                wrapper.append(&card);
            } else {
                let btn = gtk::Button::new();
                btn.add_css_class("item-row");
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                row.append(&gtk::Label::new(Some(icon)));

                let name_lbl = gtk::Label::new(Some(&n.ssid));
                name_lbl.set_xalign(0.0);
                name_lbl.set_hexpand(true);
                name_lbl.set_ellipsize(pango::EllipsizeMode::End);
                row.append(&name_lbl);

                if !n.sec.is_empty() && n.sec != "--" {
                    let lock_lbl = gtk::Label::new(Some("󰌾"));
                    lock_lbl.add_css_class("muted-label");
                    row.append(&lock_lbl);
                }

                let sig_lbl = gtk::Label::new(Some(&format!("{}%", n.sig)));
                sig_lbl.add_css_class("muted-label");
                row.append(&sig_lbl);

                if n.saved_con.is_some() {
                    let b = gtk::Label::new(Some("Saved"));
                    b.add_css_class("badge-saved");
                    row.append(&b);
                }

                btn.set_child(Some(&row));
                {
                    let me = self.clone();
                    let ss = n.ssid.clone();
                    let sec = n.sec.clone();
                    let sc = n.saved_con.clone();
                    btn.connect_clicked(move |_| me.on_wifi_row_clicked(&ss, &sec, sc.is_some()));
                }
                wrapper.append(&btn);

                if sel_ssid.as_deref() == Some(&n.ssid) {
                    let sub = gtk::Box::new(gtk::Orientation::Vertical, 6);
                    sub.set_margin_start(10);
                    sub.set_margin_end(10);
                    sub.set_margin_bottom(6);

                    if let Some(ref sc) = n.saved_con {
                        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                        let conn_btn = gtk::Button::with_label("Connect");
                        conn_btn.add_css_class("action-primary");
                        conn_btn.add_css_class("pill-btn");
                        conn_btn.set_hexpand(true);
                        {
                            let me = self.clone();
                            let c = sc.clone();
                            let s = n.ssid.clone();
                            conn_btn.connect_clicked(move |_| me.wifi_connect_saved(c.clone(), s.clone()));
                        }

                        let forget_btn = gtk::Button::with_label("Forget");
                        forget_btn.add_css_class("action-danger");
                        forget_btn.add_css_class("pill-btn");
                        {
                            let me = self.clone();
                            let c = sc.clone();
                            let s = n.ssid.clone();
                            forget_btn.connect_clicked(move |_| me.wifi_forget(c.clone(), s.clone()));
                        }
                        actions.append(&conn_btn);
                        actions.append(&forget_btn);
                        sub.append(&actions);
                    } else {
                        let pw_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                        let entry = gtk::PasswordEntry::new();
                        entry.set_property("placeholder-text", &format!("Password for {}", n.ssid));
                        entry.set_show_peek_icon(true);
                        entry.add_css_class("pw-entry");
                        entry.set_hexpand(true);
                        let conn_btn = gtk::Button::with_label("Connect");
                        conn_btn.add_css_class("action-primary");
                        {
                            let me = self.clone();
                            let s = n.ssid.clone();
                            entry.connect_activate(move |e| {
                                me.wifi_connect_with_pw(s.clone(), Some(e.text().to_string()));
                            });
                        }
                        {
                            let me = self.clone();
                            let s = n.ssid.clone();
                            let e_ref = entry.clone();
                            conn_btn.connect_clicked(move |_| {
                                me.wifi_connect_with_pw(s.clone(), Some(e_ref.text().to_string()));
                            });
                        }
                        pw_row.append(&entry);
                        pw_row.append(&conn_btn);
                        sub.append(&pw_row);
                        let e_focus = entry.clone();
                        glib::idle_add_local_once(move || {
                            e_focus.grab_focus();
                        });
                    }
                    wrapper.append(&sub);
                }
            }
            self.wifi_list.append(&wrapper);
        }
    }

    fn on_wifi_row_clicked(self: &Rc<Self>, ssid: &str, sec: &str, has_saved: bool) {
        if has_saved {
            let cur = self.selected_ssid.borrow().clone();
            *self.selected_ssid.borrow_mut() = if cur.as_deref() == Some(ssid) {
                None
            } else {
                Some(ssid.to_string())
            };
            self.refresh_wifi(false, None);
            return;
        }
        if sec.is_empty() || sec == "--" {
            self.wifi_connect_with_pw(ssid.to_string(), None);
            return;
        }
        let cur = self.selected_ssid.borrow().clone();
        *self.selected_ssid.borrow_mut() = if cur.as_deref() == Some(ssid) {
            None
        } else {
            Some(ssid.to_string())
        };
        self.refresh_wifi(false, None);
    }

    fn wifi_disconnect(self: &Rc<Self>, wifi_dev: Option<String>, con_name: String, ssid: String) {
        self.wifi_spinner.start();
        self.wifi_status_lbl.set_text(&format!("Disconnecting {ssid}..."));
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        thread::spawn(move || {
            let (rc, _, err) = if let Some(dev) = wifi_dev {
                run_cmd("nmcli", &["dev", "disconnect", &dev])
            } else {
                run_cmd("nmcli", &["con", "down", "id", &con_name])
            };
            let msg = if rc == 0 {
                format!("Disconnected from {ssid}")
            } else if !err.trim().is_empty() {
                err.trim().to_string()
            } else {
                "Disconnect failed".into()
            };
            let _ = tx.send(msg);
        });
        let me = self.clone();
        glib::idle_add_local(move || {
            if let Ok(msg) = rx.try_recv() {
                *me.selected_ssid.borrow_mut() = None;
                me.refresh_wifi(false, Some(msg));
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn wifi_forget(self: &Rc<Self>, con_name: String, ssid: String) {
        self.wifi_spinner.start();
        self.wifi_status_lbl.set_text(&format!("Forgetting {ssid}..."));
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        thread::spawn(move || {
            let (rc, _, err) = run_cmd("nmcli", &["con", "delete", "id", &con_name]);
            let msg = if rc == 0 {
                format!("Forgot {ssid}")
            } else if !err.trim().is_empty() {
                err.trim().to_string()
            } else {
                "Failed to forget".into()
            };
            let _ = tx.send(msg);
        });
        let me = self.clone();
        glib::idle_add_local(move || {
            if let Ok(msg) = rx.try_recv() {
                *me.selected_ssid.borrow_mut() = None;
                me.refresh_wifi(false, Some(msg));
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn wifi_connect_saved(self: &Rc<Self>, con_name: String, ssid: String) {
        self.wifi_spinner.start();
        self.wifi_status_lbl.set_text(&format!("Connecting to {ssid}..."));
        let (tx, rx) = std::sync::mpsc::channel::<(bool, String)>();
        let ss = ssid.clone();
        thread::spawn(move || {
            let (rc, _, err) = run_cmd("nmcli", &["con", "up", "id", &con_name]);
            let ok = rc == 0;
            let msg = if ok {
                format!("Connected to {ssid}")
            } else if !err.trim().is_empty() {
                err.trim().to_string()
            } else {
                "Connection failed".into()
            };
            let _ = tx.send((ok, msg));
        });
        let me = self.clone();
        glib::idle_add_local(move || {
            if let Ok((ok, msg)) = rx.try_recv() {
                *me.selected_ssid.borrow_mut() = if ok { None } else { Some(ss.clone()) };
                me.refresh_wifi(false, Some(msg));
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn wifi_connect_with_pw(self: &Rc<Self>, ssid: String, password: Option<String>) {
        self.wifi_spinner.start();
        self.wifi_status_lbl.set_text(&format!("Connecting to {ssid}..."));
        let (tx, rx) = std::sync::mpsc::channel::<(bool, String)>();
        thread::spawn(move || {
            let (rc, _, err) = if let Some(ref pw) = password {
                if !pw.is_empty() {
                    run_cmd("nmcli", &["dev", "wifi", "connect", &ssid, "password", pw])
                } else {
                    run_cmd("nmcli", &["dev", "wifi", "connect", &ssid])
                }
            } else {
                run_cmd("nmcli", &["dev", "wifi", "connect", &ssid])
            };
            let ok = rc == 0;
            let msg = if ok {
                format!("Connected to {ssid}")
            } else if !err.trim().is_empty() {
                err.trim().to_string()
            } else {
                "Authentication failed".into()
            };
            let _ = tx.send((ok, msg));
        });
        let me = self.clone();
        glib::idle_add_local(move || {
            if let Ok((ok, msg)) = rx.try_recv() {
                if ok {
                    *me.selected_ssid.borrow_mut() = None;
                }
                me.refresh_wifi(false, Some(msg));
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    // ==================== BLUETOOTH ====================
    pub fn refresh_bt(self: &Rc<Self>, scan: bool, status_override: Option<String>) {
        self.bt_spinner.start();
        if let Some(ref msg) = status_override {
            self.bt_status_lbl.set_text(msg);
        } else {
            self.bt_status_lbl.set_text(if scan {
                "Scanning devices (5s)..."
            } else {
                "Refreshing..."
            });
        }

        let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<BtDev>)>();
        thread::spawn(move || {
            let (_, show, _) = run_cmd("bluetoothctl", &["show"]);
            let powered = show.contains("Powered: yes");
            let mut devices = Vec::new();
            if powered {
                if scan {
                    let _ = run_cmd("bluetoothctl", &["--timeout", "5", "scan", "on"]);
                }
                let (_, out, _) = run_cmd("bluetoothctl", &["devices"]);
                for line in out.lines() {
                    let s = line.trim();
                    if let Some(rest) = s.strip_prefix("Device ") {
                        if let Some((mac, name)) = rest.split_once(' ') {
                            let (_, info, _) = run_cmd("bluetoothctl", &["info", mac]);
                            let conn = info.contains("Connected: yes");
                            let paired = info.contains("Paired: yes");
                            let info_low = info.to_lowercase();
                            let icon = if info_low.contains("audio") || info_low.contains("headset") {
                                "󰋋"
                            } else if conn {
                                "󰂱"
                            } else {
                                "󰂯"
                            };
                            devices.push(BtDev {
                                mac: mac.to_string(),
                                name: name.to_string(),
                                conn,
                                paired,
                                icon,
                            });
                        }
                    }
                }
                devices.sort_by(|a, b| {
                    b.conn
                        .cmp(&a.conn)
                        .then_with(|| b.paired.cmp(&a.paired))
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
            }
            let _ = tx.send((powered, devices));
        });

        let me = self.clone();
        glib::idle_add_local(move || {
            if let Ok((powered, devices)) = rx.try_recv() {
                me.render_bt(powered, devices, status_override.clone());
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn render_bt(
        self: &Rc<Self>,
        powered: bool,
        devices: Vec<BtDev>,
        status_override: Option<String>,
    ) {
        self.bt_spinner.stop();
        self.syncing_switch.set(true);
        self.bt_switch.set_active(powered);
        self.syncing_switch.set(false);
        clear_box(&self.bt_list);

        if !powered {
            self.bt_status_lbl.set_text(
                status_override
                    .as_deref()
                    .unwrap_or("Bluetooth is turned off"),
            );
            let lbl = gtk::Label::new(Some("Turn on Bluetooth switch to connect devices"));
            lbl.add_css_class("muted-label");
            lbl.set_margin_top(20);
            lbl.set_margin_bottom(20);
            self.bt_list.append(&lbl);
            return;
        }

        let conn_count = devices.iter().filter(|d| d.conn).count();
        if let Some(ref msg) = status_override {
            self.bt_status_lbl.set_text(msg);
        } else if conn_count > 0 {
            self.bt_status_lbl.set_text(&format!("{conn_count} connected"));
        } else {
            let noun = if devices.len() == 1 { "device" } else { "devices" };
            self.bt_status_lbl
                .set_text(&format!("{} {noun} known", devices.len()));
        }

        if devices.is_empty() {
            let lbl = gtk::Label::new(Some("No devices found yet. Click Scan."));
            lbl.add_css_class("muted-label");
            lbl.set_margin_top(20);
            lbl.set_margin_bottom(20);
            self.bt_list.append(&lbl);
            return;
        }

        let sel_mac = self.selected_bt_mac.borrow().clone();
        for d in devices {
            let wrapper = gtk::Box::new(gtk::Orientation::Vertical, 6);
            if d.conn {
                let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
                card.add_css_class("item-box");
                card.add_css_class("connected");

                let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                top_row.append(&gtk::Label::new(Some(d.icon)));
                let nl = gtk::Label::new(Some(&d.name));
                nl.set_xalign(0.0);
                nl.set_hexpand(true);
                nl.set_ellipsize(pango::EllipsizeMode::End);
                top_row.append(&nl);
                let b = gtk::Label::new(Some("Connected"));
                b.add_css_class("badge-connected");
                top_row.append(&b);
                card.append(&top_row);

                let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let d_btn = gtk::Button::with_label("󰅖  Disconnect");
                d_btn.add_css_class("icon-btn");
                d_btn.add_css_class("pill-btn");
                d_btn.set_hexpand(true);
                {
                    let me = self.clone();
                    let m = d.mac.clone();
                    let n = d.name.clone();
                    d_btn.connect_clicked(move |_| me.bt_action("disconnect", m.clone(), n.clone(), true));
                }
                let r_btn = gtk::Button::with_label("󰆴  Remove");
                r_btn.add_css_class("action-danger");
                r_btn.add_css_class("pill-btn");
                {
                    let me = self.clone();
                    let m = d.mac.clone();
                    let n = d.name.clone();
                    r_btn.connect_clicked(move |_| me.bt_action("remove", m.clone(), n.clone(), true));
                }
                actions.append(&d_btn);
                actions.append(&r_btn);
                card.append(&actions);
                wrapper.append(&card);
            } else {
                let btn = gtk::Button::new();
                btn.add_css_class("item-row");
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                row.append(&gtk::Label::new(Some(d.icon)));

                let nl = gtk::Label::new(Some(&d.name));
                nl.set_xalign(0.0);
                nl.set_hexpand(true);
                nl.set_ellipsize(pango::EllipsizeMode::End);
                row.append(&nl);

                if d.paired {
                    let b = gtk::Label::new(Some("Paired"));
                    b.add_css_class("badge-saved");
                    row.append(&b);
                }
                btn.set_child(Some(&row));
                {
                    let me = self.clone();
                    let m = d.mac.clone();
                    btn.connect_clicked(move |_| {
                        let cur = me.selected_bt_mac.borrow().clone();
                        *me.selected_bt_mac.borrow_mut() = if cur.as_deref() == Some(&m) {
                            None
                        } else {
                            Some(m.clone())
                        };
                        me.refresh_bt(false, None);
                    });
                }
                wrapper.append(&btn);

                if sel_mac.as_deref() == Some(&d.mac) {
                    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                    actions.set_margin_start(10);
                    actions.set_margin_end(10);
                    actions.set_margin_bottom(6);

                    let c_btn = gtk::Button::with_label("Connect");
                    c_btn.add_css_class("action-primary");
                    c_btn.add_css_class("pill-btn");
                    c_btn.set_hexpand(true);
                    {
                        let me = self.clone();
                        let m = d.mac.clone();
                        let n = d.name.clone();
                        let p = d.paired;
                        c_btn.connect_clicked(move |_| me.bt_action("connect", m.clone(), n.clone(), p));
                    }

                    let r_btn = gtk::Button::with_label("Remove");
                    r_btn.add_css_class("action-danger");
                    r_btn.add_css_class("pill-btn");
                    {
                        let me = self.clone();
                        let m = d.mac.clone();
                        let n = d.name.clone();
                        r_btn.connect_clicked(move |_| me.bt_action("remove", m.clone(), n.clone(), d.paired));
                    }

                    actions.append(&c_btn);
                    actions.append(&r_btn);
                    wrapper.append(&actions);
                }
            }
            self.bt_list.append(&wrapper);
        }
    }

    fn bt_action(self: &Rc<Self>, action: &'static str, mac: String, name: String, paired: bool) {
        self.bt_spinner.start();
        self.bt_status_lbl.set_text(&format!("{action}ing {name}..."));
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        thread::spawn(move || {
            let msg = match action {
                "connect" => {
                    if !paired {
                        let _ = run_cmd("bluetoothctl", &["pair", &mac]);
                    }
                    let _ = run_cmd("bluetoothctl", &["trust", &mac]);
                    let (rc, _, _) = run_cmd("bluetoothctl", &["connect", &mac]);
                    if rc == 0 {
                        format!("Connected to {name}")
                    } else {
                        format!("Failed to connect {name}")
                    }
                }
                "disconnect" => {
                    let _ = run_cmd("bluetoothctl", &["disconnect", &mac]);
                    format!("Disconnected {name}")
                }
                _ => {
                    let _ = run_cmd("bluetoothctl", &["remove", &mac]);
                    format!("Removed {name}")
                }
            };
            let _ = tx.send(msg);
        });
        let me = self.clone();
        glib::idle_add_local(move || {
            if let Ok(msg) = rx.try_recv() {
                *me.selected_bt_mac.borrow_mut() = None;
                me.refresh_bt(false, Some(msg));
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    // ==================== AUDIO & BRIGHTNESS ====================
    fn parse_wpctl_vol(target: &str) -> (i32, bool) {
        let (_, out, _) = run_cmd("wpctl", &["get-volume", target]);
        let pct = out
            .split("Volume:")
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| (v * 100.0).round() as i32)
            .unwrap_or(0)
            .clamp(0, 100);
        let muted = out.contains("[MUTED]");
        (pct, muted)
    }

    fn parse_audio_endpoints() -> (Vec<AudioEndpoint>, Vec<AudioEndpoint>) {
        let (_, out, _) = run_cmd("wpctl", &["status"]);
        let mut sinks = Vec::new();
        let mut sources = Vec::new();
        let mut in_audio = false;
        let mut section = "";

        for line in out.lines() {
            let trimmed = line.trim();
            if trimmed == "Audio" {
                in_audio = true;
                section = "";
                continue;
            }
            if trimmed == "Video" || trimmed == "Settings" {
                in_audio = false;
                section = "";
                continue;
            }
            if !in_audio {
                continue;
            }
            if line.contains("├─ Sinks:") || line.contains("└─ Sinks:") {
                section = "sinks";
                continue;
            }
            if line.contains("├─ Sources:") || line.contains("└─ Sources:") {
                section = "sources";
                continue;
            }
            if line.contains("├─ Devices:")
                || line.contains("├─ Filters:")
                || line.contains("└─ Filters:")
                || line.contains("├─ Streams:")
                || line.contains("└─ Streams:")
            {
                section = "";
                continue;
            }
            if section == "sinks" || section == "sources" {
                let s = line.trim_start_matches(|c: char| c == '│' || c.is_whitespace());
                let (is_def, rest) = if let Some(r) = s.strip_prefix('*') {
                    (true, r.trim_start())
                } else {
                    (false, s)
                };
                if let Some((id_part, tail)) = rest.split_once('.') {
                    if id_part.chars().all(|c| c.is_ascii_digit()) && !id_part.is_empty() {
                        let name = tail
                            .split("[vol:")
                            .next()
                            .unwrap_or(tail)
                            .trim()
                            .to_string();
                        let ep = AudioEndpoint {
                            id: id_part.to_string(),
                            name,
                            is_def,
                        };
                        if section == "sinks" {
                            sinks.push(ep);
                        } else {
                            sources.push(ep);
                        }
                    }
                }
            }
        }
        (sinks, sources)
    }

    fn clean_audio_name(name: &str) -> String {
        let mut s = name.trim();
        for prefix in [
            "Cannon Point-LP High Definition Audio Controller ",
            "Built-in Audio ",
            "Family 17h/19h HD Audio Controller ",
        ] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest;
                break;
            }
        }
        let cleaned = s.replace("HDMI / DisplayPort ", "HDMI / DP ");
        if cleaned.is_empty() {
            name.to_string()
        } else {
            cleaned
        }
    }

    pub fn refresh_audio(self: &Rc<Self>) {
        let (vol, v_muted) = Self::parse_wpctl_vol("@DEFAULT_AUDIO_SINK@");
        let (mic, m_muted) = Self::parse_wpctl_vol("@DEFAULT_AUDIO_SOURCE@");
        let (_, bri_out, _) = run_cmd("brightnessctl", &["-m"]);
        let bri = bri_out
            .trim()
            .split(',')
            .nth(3)
            .and_then(|s| s.trim_end_matches('%').parse::<i32>().ok())
            .unwrap_or(50);

        self.syncing_audio.set(true);
        self.vol_scale.set_value(vol as f64);
        self.vol_lbl.set_text(&format!("{vol}%"));
        self.vol_mute_btn
            .set_label(if v_muted { "󰖁" } else { "󰕾" });
        if v_muted {
            self.vol_mute_btn.add_css_class("muted-btn");
            self.vol_scale.add_css_class("muted-scale");
        } else {
            self.vol_mute_btn.remove_css_class("muted-btn");
            self.vol_scale.remove_css_class("muted-scale");
        }

        self.mic_scale.set_value(mic as f64);
        self.mic_lbl.set_text(&format!("{mic}%"));
        self.mic_mute_btn
            .set_label(if m_muted { "󰍭" } else { "󰍬" });
        if m_muted {
            self.mic_mute_btn.add_css_class("muted-btn");
            self.mic_scale.add_css_class("muted-scale");
        } else {
            self.mic_mute_btn.remove_css_class("muted-btn");
            self.mic_scale.remove_css_class("muted-scale");
        }

        self.bri_scale.set_value(bri as f64);
        self.bri_lbl.set_text(&format!("{bri}%"));
        self.syncing_audio.set(false);

        let (sinks, sources) = Self::parse_audio_endpoints();

        clear_box(&self.sink_list);
        for ep in sinks {
            let b = gtk::Button::new();
            b.add_css_class("item-row");
            b.set_tooltip_text(Some(&ep.name));
            if ep.is_def {
                b.add_css_class("connected");
            }
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.append(&gtk::Label::new(Some(if ep.is_def { "󰓃" } else { "󰕿" })));
            let nl = gtk::Label::new(Some(&Self::clean_audio_name(&ep.name)));
            nl.set_xalign(0.0);
            nl.set_hexpand(true);
            nl.set_ellipsize(pango::EllipsizeMode::End);
            row.append(&nl);
            if ep.is_def {
                let tag = gtk::Label::new(Some("Active"));
                tag.add_css_class("badge-connected");
                row.append(&tag);
            }
            b.set_child(Some(&row));
            let me = self.clone();
            let eid = ep.id.clone();
            b.connect_clicked(move |_| {
                run_cmd("wpctl", &["set-default", &eid]);
                me.refresh_audio();
            });
            self.sink_list.append(&b);
        }

        clear_box(&self.source_list);
        for ep in sources {
            let b = gtk::Button::new();
            b.add_css_class("item-row");
            b.set_tooltip_text(Some(&ep.name));
            if ep.is_def {
                b.add_css_class("connected");
            }
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.append(&gtk::Label::new(Some(if ep.is_def { "󰍬" } else { "󰍮" })));
            let nl = gtk::Label::new(Some(&Self::clean_audio_name(&ep.name)));
            nl.set_xalign(0.0);
            nl.set_hexpand(true);
            nl.set_ellipsize(pango::EllipsizeMode::End);
            row.append(&nl);
            if ep.is_def {
                let tag = gtk::Label::new(Some("Active"));
                tag.add_css_class("badge-connected");
                row.append(&tag);
            }
            b.set_child(Some(&row));
            let me = self.clone();
            let eid = ep.id.clone();
            b.connect_clicked(move |_| {
                run_cmd("wpctl", &["set-default", &eid]);
                me.refresh_audio();
            });
            self.source_list.append(&b);
        }
    }

    fn toggle_mute(self: &Rc<Self>, target: &str) {
        run_cmd("wpctl", &["set-mute", target, "toggle"]);
        self.refresh_audio();
    }

    // ==================== NOTIFICATIONS ====================
    fn mako_bus_json(method: &str) -> serde_json::Value {
        let (rc, out, _) = run_cmd(
            "busctl",
            &[
                "--user",
                "--json=short",
                "call",
                "org.freedesktop.Notifications",
                "/fr/emersion/Mako",
                "fr.emersion.Mako",
                method,
            ],
        );
        if rc != 0 || out.trim().is_empty() {
            return serde_json::Value::Array(Vec::new());
        }
        serde_json::from_str::<serde_json::Value>(&out)
            .ok()
            .and_then(|v| v.get("data").and_then(|d| d.get(0)).cloned())
            .unwrap_or_else(|| serde_json::Value::Array(Vec::new()))
    }

    fn parse_notif_list(val: &serde_json::Value) -> Vec<NotifItem> {
        let mut out = Vec::new();
        let Some(arr) = val.as_array() else {
            return out;
        };
        for item in arr {
            let get_str = |k: &str, def: &str| -> String {
                item.get(k)
                    .and_then(|v| v.get("data"))
                    .and_then(|d| d.as_str())
                    .unwrap_or(def)
                    .to_string()
            };
            let id = item
                .get("id")
                .and_then(|v| v.get("data"))
                .and_then(|d| d.as_i64())
                .unwrap_or(0);
            out.push(NotifItem {
                id,
                app_name: {
                    let a = get_str("app-name", "");
                    if a.is_empty() { "System".into() } else { a }
                },
                summary: {
                    let s = get_str("summary", "");
                    if s.is_empty() { "(No title)".into() } else { s }
                },
                body: get_str("body", "").trim().to_string(),
            });
        }
        out
    }

    fn add_notif_card(self: &Rc<Self>, entry: &NotifItem, is_active: bool) {
        let card = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        card.add_css_class("item-box");
        if is_active {
            card.add_css_class("connected");
        }
        let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
        col.set_hexpand(true);

        let tag = if is_active { "Active" } else { "History" };
        let meta = gtk::Label::new(Some(&format!("{}  •  {tag}", entry.app_name)));
        meta.set_xalign(0.0);
        meta.add_css_class("muted-label");
        meta.set_ellipsize(pango::EllipsizeMode::End);
        col.append(&meta);

        let title = gtk::Label::new(Some(&entry.summary));
        title.set_xalign(0.0);
        title.set_wrap(true);
        title.set_wrap_mode(pango::WrapMode::WordChar);
        col.append(&title);

        if !entry.body.is_empty() {
            let bl = gtk::Label::new(Some(&entry.body));
            bl.set_xalign(0.0);
            bl.add_css_class("muted-label");
            bl.set_wrap(true);
            bl.set_wrap_mode(pango::WrapMode::WordChar);
            bl.set_lines(3);
            bl.set_ellipsize(pango::EllipsizeMode::End);
            col.append(&bl);
        }
        card.append(&col);

        if is_active && entry.id > 0 {
            let btn = gtk::Button::with_label("󰅖");
            btn.set_tooltip_text(Some("Dismiss"));
            btn.add_css_class("close-btn");
            btn.set_valign(gtk::Align::Center);
            btn.set_size_request(30, 30);
            let me = self.clone();
            let nid = entry.id;
            btn.connect_clicked(move |_| {
                run_cmd("makoctl", &["dismiss", "-n", &nid.to_string()]);
                me.refresh_notifications();
            });
            card.append(&btn);
        }
        self.notif_list.append(&card);
    }

    pub fn refresh_notifications(self: &Rc<Self>) {
        let modes = Self::mako_bus_json("ListModes");
        let dnd = modes
            .as_array()
            .map(|a| a.iter().any(|v| v.as_str() == Some("do-not-disturb")))
            .unwrap_or(false);

        self.dnd_updating.set(true);
        self.dnd_switch.set_active(dnd);
        self.dnd_switch.set_state(dnd);
        self.dnd_updating.set(false);

        let active = Self::parse_notif_list(&Self::mako_bus_json("ListNotifications"));
        let history = Self::parse_notif_list(&Self::mako_bus_json("ListHistory"));
        clear_box(&self.notif_list);

        let mut status = format!("Active: {}   •   History: {}", active.len(), history.len());
        if dnd {
            status.push_str("   •   DND ON");
        }
        self.notif_status_lbl.set_text(&status);

        if active.is_empty() && history.is_empty() {
            let empty = gtk::Label::new(Some("No notifications yet"));
            empty.set_xalign(0.5);
            empty.add_css_class("muted-label");
            empty.set_margin_top(20);
            empty.set_margin_bottom(20);
            self.notif_list.append(&empty);
            return;
        }

        for e in &active {
            self.add_notif_card(e, true);
        }
        for e in &history {
            self.add_notif_card(e, false);
        }
    }

    fn notif_clear_all(self: &Rc<Self>) {
        let modes = Self::mako_bus_json("ListModes");
        let had_dnd = modes
            .as_array()
            .map(|a| a.iter().any(|v| v.as_str() == Some("do-not-disturb")))
            .unwrap_or(false);
        let has_history = !Self::parse_notif_list(&Self::mako_bus_json("ListHistory")).is_empty();

        clear_box(&self.notif_list);
        let mut status = "Active: 0   •   History: 0".to_string();
        if had_dnd {
            status.push_str("   •   DND ON");
        }
        self.notif_status_lbl.set_text(&status);
        let empty = gtk::Label::new(Some("No notifications yet"));
        empty.set_xalign(0.5);
        empty.add_css_class("muted-label");
        empty.set_margin_top(20);
        empty.set_margin_bottom(20);
        self.notif_list.append(&empty);

        thread::spawn(move || {
            let _ = run_cmd("makoctl", &["dismiss", "-a", "--no-history"]);
            if has_history {
                let _ = run_cmd("pkill", &["-x", "mako"]);
                thread::sleep(Duration::from_millis(30));
                spawn_detached("mako", &[]);
                if had_dnd {
                    for _ in 0..10 {
                        thread::sleep(Duration::from_millis(40));
                        if run_cmd("makoctl", &["mode", "-a", "do-not-disturb"]).0 == 0 {
                            break;
                        }
                    }
                }
            }
        });
    }

    // ==================== POWER ====================
    pub fn refresh_power(&self) {
        if let Ok(cap) = fs::read_to_string("/sys/class/power_supply/BAT0/capacity") {
            let st = fs::read_to_string("/sys/class/power_supply/BAT0/status").unwrap_or_default();
            self.bat_lbl
                .set_text(&format!("Battery: {}% ({})", cap.trim(), st.trim()));
        } else {
            self.bat_lbl.set_text("AC Power");
        }
        let (_, cur, _) = run_cmd("powerprofilesctl", &["get"]);
        let cur = cur.trim();
        for (pid, btn) in &self.prof_buttons {
            if *pid == cur {
                btn.add_css_class("active");
            } else {
                btn.remove_css_class("active");
            }
        }
    }
}
