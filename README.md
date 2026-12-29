# HP EliteBook 840 G6 — Debian 13 Obsidian Sway Setup

A repeatable, one-command setup that turns a fresh **Debian 13 (Trixie)** installation into a minimal, silent-boot, low-RAM **Sway + Waybar + custom Obsidian UI** laptop desktop tuned specifically for the **HP EliteBook 840 G6** (Intel Whiskey Lake-U).

No personal apps, no AI tools, no browser profiles, no credentials — just the clean OS, boot, hardware, and desktop experience.

---

## What You Get

### 1. Silent Obsidian Boot & Login
- **GRUB**: hidden `0s` timeout, `1920x1080` obsidian background (`#0b0c10`), completely quiet kernel cmdline (`quiet splash loglevel=0 ... fbcon=vc:2-6`).
- **Plymouth (`debian-minimal`)**: centered Debian logo on `#0b0c10`, all boot/reboot/poweroff text messages suppressed, early `i915` KMS in initramfs.
- **greetd + nwg-hello**: minimal dark Wayland login screen styled to match the boot splash & desktop, with automatic `gnome-keyring` unlock via PAM.
- **Quiet Sway launch**: `/usr/local/bin/sway-quiet` redirects stdout/stderr to `~/.local/state/sway.log`.

### 2. Obsidian Emerald Sway Desktop & Rust Control Center
- **Sway**: elevated Obsidian + Mint/Emerald (`#73daca`) palette with soft borders, `10px` inner / `4px` outer gaps, sculpted 3D matte emerald wallpaper (`obsidian-emerald.png` & lock variant), touchpad tap + natural scroll + DWT, `mouse_warping none` (no cursor jump on workspace clicks), `Alt+Shift` keyboard layout toggle, `swayidle` + `swaylock`, floating utility & Picture-in-Picture rules, plus Rust `sway-sync` (zero-polling IPC helper with `flock` guard to wake unfocused tiled windows on resize/workspace switch/fullscreen exit).
- **Waybar**: compact `28px` Swiss-Studio capsule bar with `[Launcher + Workspaces]`, `[Window Pill]`, `[Clock + MPRIS]`, and 3 consolidated right capsules (`CPU/RAM drawer`, `Wi-Fi/BT/Vol/Mic/Brightness/Battery`, `Clipboard/Notif/Tray/Power`), backed by `waybar-helper` — a single Rust multicall binary (`waybar-battery`, `waybar-bluetooth`, `waybar-mic`, `waybar-notifications`) using zero-subprocess D-Bus (`zbus` + sysfs) and `pw-mon`.
- **Obsidian UI Suite (Rust — `src/obsidian-suite/`)**: native GTK4 / libadwaita / `gtk4-layer-shell` daemon (`obsidian-ui-daemon`) + socket client (`obsidian-ui-ctl`) with automatic 60-second idle reclaim (`0 MB` idle RAM) for:
  - App Launcher (with usage ranking, category pills & keyboard navigation)
  - Wi-Fi manager (`nmcli`)
  - Bluetooth manager (`bluetoothctl`)
  - Audio / Mic / Brightness panel (`wpctl` / `brightnessctl` with coral-red muted states)
  - Power profiles & session menu (`powerprofilesctl` / `systemctl`)
  - Notification Center & DND (`swaync` + `swaync-client`, 3s normal timeout, persistent call popups with action buttons & inline reply)
  - Clipboard History overlay (`obsidian-clipboard-watch` + Rust `obsidian-clipboard-save`, searchable text & SHA-256 image previews, pin/unpin, auto-paste via `wtype`)
- **Foot, Fuzzel, SwayNC & btop**: matched Obsidian + Emerald dark-slate (`#121821`–`#141b24`) styling + crisp **Cantarell**, **JetBrainsMono Nerd Font** & **Noto Sans/Serif Bengali** fallback rules via fontconfig.
- **Preconfigured lightweight & media apps**: Kate (Breeze Dark), Thunar, Zathura, imv, Xarchiver, btop, pavucontrol, plus `mpv` (Intel UHD 620 `gpu-next` + `hwdec=auto-safe` + PipeWire + Bangla/EN prefs), `yt-dlp` (Node.js JS runtime), `ffmpeg`, and Wayland/VA-API flags for Chrome/Chromium/Electron and Qt.

### 3. Memory, Power & Low-Latency Tuning
- **zram** (`zstd`, `100%` of RAM, priority `100`) + tuned `sysctl` (`vm.swappiness=180`, `page-cluster=0`, `watermark_boost_factor=0`, `nmi_watchdog=0`, `dirty_writeback_centisecs=1500`).
- **earlyoom**: protects `systemd`, `sway`, `Xwayland`, `dbus-daemon`, `pipewire`, `wireplumber`.
- **systemd**: compact journal (`64M` disk / `32M` runtime), no wall messages, `5s` default stop timeout, redundant user services masked (`waybar`, `mako`, `foot-server`, `evolution-*`, `localsearch-3`, unused `gvfs-*` monitors).
- **WirePlumber**: disables unused `monitor.bluez-midi`.

### 4. HP EliteBook 840 G6 Hardware Fixes (`system/hp-elitebook-840-g6/`)
- **Speaker & Mic Mute LEDs** (`99-hp-mute-led.conf` + `91-hp-mute-led.rules`): enables Realtek ALC215 / `sof-hda-dsp` GPIO mute LED quirk (`hda_model=103c:854a`).
- **Intel UHD 620** (`99-intel-whiskeylake.conf`): `i915 enable_guc=2 enable_fbc=0` (keeps GuC/HuC, disables forced FBC to avoid Wayland flicker) + early KMS (`i915` in initramfs).
- **Intel HWP Dynamic Boost** (`99-intel-hwp.conf`): snappier frequency ramp-up on Whiskey Lake.
- **Intel Wi-Fi 6 AX200** (`99-iwlwifi.conf`): `iwlwifi power_save=0`, `iwlmvm power_scheme=1`.
- **NVMe latency** (`60-nvme-scheduler.rules`): sets scheduler to `none`.

> **Hardware note:** If you're installing on a **different laptop**, pass `--skip-hardware` to skip the EliteBook 840 G6 modprobe/udev rules.
> **Wi-Fi note:** `system/common/etc/NetworkManager/conf.d/wifi-powersave.conf` sets `wifi.powersave = 3` (powersave on). Remove or set it to `2` if you prefer `iwlwifi power_save=0` without NetworkManager overriding it.

---

## Quick Install (Fresh Debian 13 ISO)

1. Install **Debian 13 (Trixie)** (minimal/standard install or default GNOME desktop — both work; make sure `main non-free-firmware` is enabled in `/etc/apt/sources.list`).
2. Clone this repo and run `./install.sh`:

```bash
sudo apt-get update && sudo apt-get install -y git
git clone https://github.com/msmubassir/elitebook-840g6-debian-sway.git
cd elitebook-840g6-debian-sway

# Preview everything first (recommended)
./install.sh --dry-run

# Full install on HP EliteBook 840 G6 (keep existing packages)
./install.sh

# Full install + purge default Debian GNOME & bloat
./install.sh --purge-gnome

# Optional: also install Google Chrome stable
./install.sh --purge-gnome --with-chrome
```

3. Reboot:
```bash
sudo reboot
```

### Useful Flags
| Flag | Description |
|---|---|
| `--dry-run` | Show every action without modifying files |
| `--purge-gnome` | Purge default GNOME desktop & bloat (`packages/apt-purge.txt`) |
| `--skip-packages` | Skip `apt-get install` |
| `--skip-boot` | Skip GRUB, Plymouth, initramfs & `greetd`/`nwg-hello` setup |
| `--skip-hardware` | Skip HP EliteBook 840 G6 / Intel Whiskey Lake tuning |
| `--skip-fonts` | Skip downloading JetBrainsMono Nerd Font (`v3.5.1`) |
| `--with-chrome` | Download & install official Google Chrome stable `.deb` |
| `--user <name>` | Override target username for dotfiles & greeter |

Existing files are automatically backed up to `~/.local/state/elitebook-sway-backup-<timestamp>/` before anything is overwritten.

---

## Keybindings

| Shortcut | Action |
|---|---|
| `Super + Return` | Terminal (`foot`) |
| `Super + Space` / `Super + d` | Obsidian App Launcher |
| `Super + q` | Close window |
| `Super + b` | Default browser (`x-www-browser`) |
| `Super + e` | File manager (`thunar`, centered float) |
| `Super + Shift + w` | Wi-Fi panel |
| `Super + Shift + b` | Bluetooth panel |
| `Super + n` | Notification Center |
| `Super + Shift + n` | Toggle Do Not Disturb |
| `Super + Shift + v` | Clipboard History overlay |
| `Super + Escape` | Power menu |
| `Super + Ctrl + l` | Lock screen (`swaylock`) |
| `Print` | Area screenshot → `~/Pictures/screenshot` + clipboard |
| `Shift + Print` | Full screenshot → `~/Pictures/screenshot` + clipboard |
| `Super + h/j/k/l` (or Arrows) | Move focus (`+Shift` to move window) |
| `Super + r` | Resize mode |
| `Super + f` | Fullscreen |
| `Super + Shift + Space` | Toggle floating |
| `Super + v` / `Super + g` | Vertical / horizontal split |
| `Super + s` / `w` / `t` | Stacking / tabbed / toggle split layout |
| `Super + 1..9` | Switch workspace (`+Shift` to move window) |
| `Super + Shift + c` | Reload Sway config |
| `Super + Shift + e` | Exit Sway |
| `Alt + Shift` | Switch keyboard layout |

---

## Repository Layout

```text
.
├── install.sh                       # One-command idempotent installer
├── packages/
│   ├── apt-install.txt              # Packages installed on top of base Debian 13
│   └── apt-purge.txt                # Optional GNOME/bloat purge list (--purge-gnome)
├── src/
│   └── obsidian-suite/              # Native Rust workspace (Cargo.toml + Cargo.lock)
│       └── src/bin/
│           ├── obsidian_ui_daemon.rs # On-demand GTK4/Adw LayerShell UI + ui/ modules
│           ├── obsidian_ui_ctl.rs    # Unix socket client with auto-spawn
│           ├── obsidian_clipboard_save.rs # Fast clipboard history & image saver
│           ├── waybar_helper.rs      # Multicall D-Bus/sysfs status helper (zbus)
│           └── sway_sync.rs          # Zero-polling Sway IPC tiled-window resize sync
├── dotfiles/
│   ├── .config/                     # Sway, Waybar, SwayNC, Foot, Fuzzel, btop, GTK3/4,
│   │                                # Fontconfig (EN+BN), PipeWire/WirePlumber, portals, flags
│   └── .local/
│       ├── bin/                     # Wrapper scripts (obsidian-launcher/panel/clipboard-watch)
│       └── share/
│           ├── applications/        # Hide noisy Thunar helper entries
│           └── backgrounds/         # Sculpted obsidian-emerald wallpapers
├── system/
│   ├── common/                      # GRUB, Plymouth theme, greetd/nwg-hello, PAM, zram,
│   │                                # earlyoom, sysctl, systemd drop-ins, sway-quiet
│   └── hp-elitebook-840-g6/         # ALC215 mute LED, i915, HWP, AX200, NVMe scheduler
└── docs/
    └── grub-10_linux.md             # Details of the 10_linux quiet-boot patch
```

---

## Notes
- **JetBrainsMono Nerd Font (`v3.5.1`)** is downloaded from the official Nerd Fonts GitHub release at install time instead of bloating this git repo (~233 MB saved).
- **GRUB upgrades**: If a Debian `grub2-common` upgrade overwrites `/etc/grub.d/10_linux`, re-run `./install.sh --skip-packages --skip-fonts --skip-hardware` to reapply the quiet boot patch.
- **License**: MIT
