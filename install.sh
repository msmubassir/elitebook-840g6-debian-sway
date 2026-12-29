#!/usr/bin/env bash
set -euo pipefail

# HP EliteBook 840 G6 — Minimal Obsidian Sway Setup Installer (Debian 13 / Trixie)
# Safe, repeatable, no personal/AI apps included.

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET_USER="${SUDO_USER:-$USER}"
TARGET_HOME="$(getent passwd "$TARGET_USER" | cut -d: -f6)"

DRY_RUN=0
PURGE_GNOME=0
SKIP_BOOT=0
SKIP_HARDWARE=0
SKIP_FONTS=0
SKIP_PACKAGES=0
WITH_CHROME=0
BACKUP_DIR="$TARGET_HOME/.local/state/elitebook-sway-backup-$(date +%Y%m%d-%H%M%S)"

NERD_FONT_VERSION="v3.5.1"
NERD_FONT_URL="https://github.com/ryanoasis/nerd-fonts/releases/download/${NERD_FONT_VERSION}/JetBrainsMono.zip"

usage() {
  cat <<EOF
Usage: ./install.sh [options]

Options:
  --dry-run        Print actions without changing the system
  --purge-gnome    Purge default Debian GNOME desktop & bloat (packages/apt-purge.txt)
  --skip-packages  Skip apt install step
  --skip-boot      Skip GRUB, Plymouth, initramfs & greetd/nwg-hello configuration
  --skip-hardware  Skip HP EliteBook 840 G6 / Intel Whiskey Lake modprobe/udev/tmpfiles
  --skip-fonts     Skip downloading JetBrainsMono Nerd Font (${NERD_FONT_VERSION})
  --with-chrome    Also download and install Google Chrome stable (.deb)
  --user <name>    Target username for dotfiles and greeter (default: ${TARGET_USER})
  -h, --help       Show this help
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run)       DRY_RUN=1 ;;
    --purge-gnome)   PURGE_GNOME=1 ;;
    --skip-packages) SKIP_PACKAGES=1 ;;
    --skip-boot)     SKIP_BOOT=1 ;;
    --skip-hardware) SKIP_HARDWARE=1 ;;
    --skip-fonts)    SKIP_FONTS=1 ;;
    --with-chrome)   WITH_CHROME=1 ;;
    --user)
      TARGET_USER="$2"
      TARGET_HOME="$(getent passwd "$TARGET_USER" | cut -d: -f6)"
      shift
      ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage; exit 1 ;;
  esac
  shift
done

if [[ $EUID -eq 0 ]]; then
  echo "Please run ./install.sh as your normal user (it uses sudo where needed)." >&2
  exit 1
fi

if [[ -z "$TARGET_HOME" || ! -d "$TARGET_HOME" ]]; then
  echo "Could not resolve home directory for user: $TARGET_USER" >&2
  exit 1
fi

log() { printf '\033[1;36m==>\033[0m %s\n' "$*"; }
run() {
  if [[ $DRY_RUN -eq 1 ]]; then
    printf '[dry-run] %s\n' "$*"
  else
    "$@"
  fi
}

backup_file() {
  local path="$1"
  if [[ -e "$path" || -L "$path" ]]; then
    local rel="${path#/}"
    run mkdir -p "$BACKUP_DIR/$(dirname "$rel")"
    if [[ $DRY_RUN -eq 0 ]]; then
      sudo cp -a "$path" "$BACKUP_DIR/$rel" 2>/dev/null || cp -a "$path" "$BACKUP_DIR/$rel" 2>/dev/null || true
    fi
  fi
}

install_sys_file() {
  local src="$1"
  local dst="$2"
  local mode="${3:-0644}"
  backup_file "$dst"
  run sudo install -Dm"$mode" "$src" "$dst"
}

read_pkg_list() {
  grep -Ev '^\s*(#|$)' "$1" | tr '\n' ' '
}

check_debian() {
  if [[ -r /etc/os-release ]]; then
    # shellcheck disable=SC1091
    . /etc/os-release
    if [[ "${ID:-}" != "debian" || "${VERSION_CODENAME:-}" != "trixie" ]]; then
      echo "Warning: This setup was built for Debian 13 (trixie). Detected: ${PRETTY_NAME:-unknown}" >&2
    fi
  fi
}

install_packages() {
  log "Ensuring main + non-free-firmware APT repos & installing packages..."
  local pkgs
  pkgs="$(read_pkg_list "$REPO_DIR/packages/apt-install.txt")"
  run sudo apt-get update
  # shellcheck disable=SC2086
  run sudo apt-get install -y --no-install-recommends $pkgs
}

purge_gnome() {
  log "Purging default Debian GNOME desktop & bloat..."
  local pkgs
  pkgs="$(read_pkg_list "$REPO_DIR/packages/apt-purge.txt")"
  local installed=()
  for p in $pkgs; do
    if dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q "install ok installed"; then
      installed+=("$p")
    fi
  done
  if [[ ${#installed[@]} -gt 0 ]]; then
    run sudo apt-get purge -y "${installed[@]}"
    run sudo apt-get autoremove --purge -y
  else
    log "No GNOME bloat packages found to purge."
  fi
}

install_chrome() {
  log "Downloading and installing Google Chrome stable..."
  local tmp_deb="/tmp/google-chrome-stable_current_amd64.deb"
  run curl -fLo "$tmp_deb" "https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb"
  run sudo apt-get install -y "$tmp_deb"
  run rm -f "$tmp_deb"
}

install_nerd_font() {
  local font_dir="$TARGET_HOME/.local/share/fonts/JetBrainsMonoNF"
  if [[ -d "$font_dir" ]] && compgen -G "$font_dir/*.ttf" >/dev/null; then
    log "JetBrainsMono Nerd Font already installed at $font_dir (skipping download)."
    return
  fi
  log "Downloading JetBrainsMono Nerd Font (${NERD_FONT_VERSION})..."
  local tmp_zip="/tmp/JetBrainsMonoNF.zip"
  run curl -fLo "$tmp_zip" "$NERD_FONT_URL"
  run mkdir -p "$font_dir"
  run unzip -oq "$tmp_zip" -d "$font_dir"
  run rm -f "$tmp_zip"
}

build_obsidian_suite() {
  log "Building Rust obsidian-suite (obsidian-ui-daemon, obsidian-ui-ctl, obsidian-clipboard-save, obsidian-focus-app, waybar-helper, sway-sync)..."
  local manifest="$REPO_DIR/src/obsidian-suite/Cargo.toml"
  run cargo build --release --locked --manifest-path "$manifest"
  local rel_dir="$REPO_DIR/src/obsidian-suite/target/release"
  run mkdir -p "$TARGET_HOME/.local/bin"
  run install -Dm755 "$rel_dir/obsidian-ui-daemon" "$TARGET_HOME/.local/bin/obsidian-ui-daemon"
  run install -Dm755 "$rel_dir/obsidian-ui-ctl" "$TARGET_HOME/.local/bin/obsidian-ui-ctl"
  run install -Dm755 "$rel_dir/obsidian-clipboard-save" "$TARGET_HOME/.local/bin/obsidian-clipboard-save"
  run install -Dm755 "$rel_dir/obsidian-focus-app" "$TARGET_HOME/.local/bin/obsidian-focus-app"
  run install -Dm755 "$rel_dir/sway-sync" "$TARGET_HOME/.local/bin/sway-sync"
  run install -Dm755 "$rel_dir/waybar-helper" "$TARGET_HOME/.local/bin/waybar-battery"
  run ln -sf "$TARGET_HOME/.local/bin/waybar-battery" "$TARGET_HOME/.local/bin/waybar-mic"
  run ln -sf "$TARGET_HOME/.local/bin/waybar-battery" "$TARGET_HOME/.local/bin/waybar-bluetooth"
  run ln -sf "$TARGET_HOME/.local/bin/waybar-battery" "$TARGET_HOME/.local/bin/waybar-notifications"
}

install_dotfiles() {
  log "Installing user dotfiles, scripts, and themes for $TARGET_USER..."
  run mkdir -p "$TARGET_HOME/.config" "$TARGET_HOME/.local/bin" "$TARGET_HOME/.local/share/applications" "$TARGET_HOME/.local/state"

  # Copy .config files
  while IFS= read -r -d '' src; do
    local rel="${src#"$REPO_DIR/dotfiles/"}"
    local dst="$TARGET_HOME/$rel"
    backup_file "$dst"
    run mkdir -p "$(dirname "$dst")"
    run cp -a "$src" "$dst"
  done < <(find "$REPO_DIR/dotfiles/.config" -type f -print0)

  # Copy .local/bin scripts & .desktop overrides
  while IFS= read -r -d '' src; do
    local rel="${src#"$REPO_DIR/dotfiles/"}"
    local dst="$TARGET_HOME/$rel"
    backup_file "$dst"
    run mkdir -p "$(dirname "$dst")"
    run cp -a "$src" "$dst"
  done < <(find "$REPO_DIR/dotfiles/.local" -type f -print0)

  # Render __HOME__ placeholder in waybar & swaync configs
  if [[ $DRY_RUN -eq 0 ]]; then
    sed -i "s|__HOME__|${TARGET_HOME}|g" \
      "$TARGET_HOME/.config/waybar/config.jsonc" \
      "$TARGET_HOME/.config/swaync/config.json"
    chmod +x \
      "$TARGET_HOME/.local/bin/obsidian-clipboard-watch" \
      "$TARGET_HOME/.local/bin/obsidian-launcher" \
      "$TARGET_HOME/.local/bin/obsidian-panel"
  fi

  # Mask redundant systemd user services (Sway manages waybar, mako, etc.)
  log "Masking redundant systemd user units..."
  run mkdir -p "$TARGET_HOME/.config/systemd/user"
  while IFS= read -r unit; do
    [[ -z "$unit" ]] && continue
    run ln -sf /dev/null "$TARGET_HOME/.config/systemd/user/$unit"
  done < "$REPO_DIR/system/common/systemd-user-masked.txt"

  # Update font cache & desktop database
  run fc-cache -f "$TARGET_HOME/.local/share/fonts" || true
  run update-desktop-database "$TARGET_HOME/.local/share/applications" || true

  # Ensure dark preference & default font
  if command -v gsettings >/dev/null 2>&1; then
    run gsettings set org.gnome.desktop.interface color-scheme 'prefer-dark' || true
    run gsettings set org.gnome.desktop.interface icon-theme 'Papirus-Dark' || true
    run gsettings set org.gnome.desktop.interface font-name 'Cantarell 10.5' || true
  fi
}

install_system_common() {
  log "Installing system-level tuning (zram, earlyoom, sysctl, journald, logind, sway-quiet)..."
  install_sys_file "$REPO_DIR/system/common/etc/default/zramswap" /etc/default/zramswap 0644
  install_sys_file "$REPO_DIR/system/common/etc/default/earlyoom" /etc/default/earlyoom 0644
  install_sys_file "$REPO_DIR/system/common/etc/sysctl.d/99-idle-power.conf" /etc/sysctl.d/99-idle-power.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/sysctl.d/99-lowram-tuning.conf" /etc/sysctl.d/99-lowram-tuning.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/sysctl.d/99-quiet-printk.conf" /etc/sysctl.d/99-quiet-printk.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/NetworkManager/conf.d/wifi-powersave.conf" /etc/NetworkManager/conf.d/wifi-powersave.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/systemd/journald.conf.d/99-compact.conf" /etc/systemd/journald.conf.d/99-compact.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/systemd/logind.conf.d/99-no-wall.conf" /etc/systemd/logind.conf.d/99-no-wall.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/systemd/system.conf.d/99-quiet.conf" /etc/systemd/system.conf.d/99-quiet.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/systemd/system/zramswap.service.d/override.conf" /etc/systemd/system/zramswap.service.d/override.conf 0644
  install_sys_file "$REPO_DIR/system/common/usr/local/bin/sway-quiet" /usr/local/bin/sway-quiet 0755
  install_sys_file "$REPO_DIR/system/common/usr/share/wayland-sessions/sway.desktop" /usr/share/wayland-sessions/sway.desktop 0644

  # Apply sysctl and enable core services
  run sudo systemctl daemon-reload
  run sudo sysctl --system >/dev/null || true
  for svc in zramswap.service earlyoom.service thermald.service irqbalance.service power-profiles-daemon.service; do
    run sudo systemctl enable --now "$svc" || true
  done

  # Set default terminal alternative to foot
  if command -v foot >/dev/null 2>&1; then
    run sudo update-alternatives --set x-terminal-emulator /usr/bin/foot || true
  fi
}

install_boot_and_greeter() {
  log "Installing Silent Obsidian Boot (GRUB + Plymouth) & greetd/nwg-hello..."

  # Plymouth theme
  backup_file /usr/share/plymouth/themes/debian-minimal
  run sudo mkdir -p /usr/share/plymouth/themes/debian-minimal
  run sudo cp -a "$REPO_DIR/system/common/usr/share/plymouth/themes/debian-minimal/." /usr/share/plymouth/themes/debian-minimal/

  install_sys_file "$REPO_DIR/system/common/etc/plymouth/plymouthd.conf" /etc/plymouth/plymouthd.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/initramfs-tools/scripts/init-premount/plymouth" /etc/initramfs-tools/scripts/init-premount/plymouth 0755
  install_sys_file "$REPO_DIR/system/common/etc/systemd/system/plymouth-start.service.d/override.conf" /etc/systemd/system/plymouth-start.service.d/override.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/systemd/system/plymouth-quit.service.d/override.conf" /etc/systemd/system/plymouth-quit.service.d/override.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/systemd/system/plymouth-halt.service" /etc/systemd/system/plymouth-halt.service 0644
  install_sys_file "$REPO_DIR/system/common/etc/systemd/system/plymouth-poweroff.service" /etc/systemd/system/plymouth-poweroff.service 0644
  install_sys_file "$REPO_DIR/system/common/etc/systemd/system/plymouth-reboot.service" /etc/systemd/system/plymouth-reboot.service 0644

  # GRUB defaults + clean 10_linux quiet patch
  install_sys_file "$REPO_DIR/system/common/etc/default/grub" /etc/default/grub 0644
  if [[ -f /etc/grub.d/10_linux ]]; then
    backup_file /etc/grub.d/10_linux
    if [[ $DRY_RUN -eq 0 ]]; then
      sudo sed -i \
        -e 's/^quiet_boot="0"/quiet_boot="1"/' \
        -e 's/^quick_boot="1"/quick_boot="0"/' \
        -e 's/^vt_handoff="1"/vt_handoff="0"/' \
        /etc/grub.d/10_linux
    else
      echo "[dry-run] patch quiet_boot/quick_boot/vt_handoff in /etc/grub.d/10_linux"
    fi
  fi

  # greetd + nwg-hello + PAM keyring unlock
  install_sys_file "$REPO_DIR/system/common/etc/greetd/config.toml" /etc/greetd/config.toml 0644
  install_sys_file "$REPO_DIR/system/common/etc/systemd/system/greetd.service.d/override.conf" /etc/systemd/system/greetd.service.d/override.conf 0644
  install_sys_file "$REPO_DIR/system/common/etc/pam.d/greetd" /etc/pam.d/greetd 0644
  install_sys_file "$REPO_DIR/system/common/etc/pam.d/greetd-greeter" /etc/pam.d/greetd-greeter 0644

  for f in en_US minimal.glade nwg-hello.css nwg-hello.json sway-config; do
    install_sys_file "$REPO_DIR/system/common/etc/nwg-hello/$f" "/etc/nwg-hello/$f" 0644
  done
  if [[ $DRY_RUN -eq 0 ]]; then
    sudo sed -i "s|__USERNAME__|${TARGET_USER}|g" /etc/nwg-hello/en_US /etc/nwg-hello/minimal.glade
  else
    echo "[dry-run] substitute __USERNAME__ -> ${TARGET_USER} in /etc/nwg-hello/{en_US,minimal.glade}"
  fi

  run sudo systemctl daemon-reload
  run sudo systemctl mask getty@tty1.service
  run sudo systemctl enable greetd.service
  run sudo systemctl set-default graphical.target

  # Ensure i915 early KMS is listed before rebuilding initramfs (when hardware layer enabled)
  if [[ $SKIP_HARDWARE -eq 0 ]]; then
    install_hardware_tuning
  fi

  log "Rebuilding initramfs and GRUB config..."
  run sudo update-initramfs -u -k all
  run sudo update-grub
}

HARDWARE_DONE=0
install_hardware_tuning() {
  [[ $HARDWARE_DONE -eq 1 ]] && return
  HARDWARE_DONE=1
  log "Applying HP EliteBook 840 G6 / Intel Whiskey Lake hardware tuning..."
  install_sys_file "$REPO_DIR/system/hp-elitebook-840-g6/etc/modprobe.d/99-hp-mute-led.conf" /etc/modprobe.d/99-hp-mute-led.conf 0644
  install_sys_file "$REPO_DIR/system/hp-elitebook-840-g6/etc/modprobe.d/99-intel-whiskeylake.conf" /etc/modprobe.d/99-intel-whiskeylake.conf 0644
  install_sys_file "$REPO_DIR/system/hp-elitebook-840-g6/etc/modprobe.d/99-iwlwifi.conf" /etc/modprobe.d/99-iwlwifi.conf 0644
  install_sys_file "$REPO_DIR/system/hp-elitebook-840-g6/etc/udev/rules.d/60-nvme-scheduler.rules" /etc/udev/rules.d/60-nvme-scheduler.rules 0644
  install_sys_file "$REPO_DIR/system/hp-elitebook-840-g6/etc/udev/rules.d/91-hp-mute-led.rules" /etc/udev/rules.d/91-hp-mute-led.rules 0644
  install_sys_file "$REPO_DIR/system/hp-elitebook-840-g6/etc/tmpfiles.d/99-intel-hwp.conf" /etc/tmpfiles.d/99-intel-hwp.conf 0644

  # Append i915 to /etc/initramfs-tools/modules if missing
  if [[ -f /etc/initramfs-tools/modules ]] && ! grep -qx 'i915' /etc/initramfs-tools/modules; then
    backup_file /etc/initramfs-tools/modules
    if [[ $DRY_RUN -eq 0 ]]; then
      echo "i915" | sudo tee -a /etc/initramfs-tools/modules >/dev/null
    else
      echo "[dry-run] append i915 to /etc/initramfs-tools/modules"
    fi
  fi

  run sudo systemd-tmpfiles --create /etc/tmpfiles.d/99-intel-hwp.conf || true
  run sudo udevadm control --reload-rules || true
}

main() {
  check_debian
  log "Starting HP EliteBook 840 G6 Debian Sway setup for user: $TARGET_USER"
  [[ $DRY_RUN -eq 1 ]] && log "DRY-RUN mode enabled — no files will be modified."

  [[ $SKIP_PACKAGES -eq 0 ]] && install_packages
  [[ $PURGE_GNOME -eq 1 ]] && purge_gnome
  [[ $WITH_CHROME -eq 1 ]] && install_chrome
  [[ $SKIP_FONTS -eq 0 ]] && install_nerd_font

  build_obsidian_suite
  install_dotfiles
  install_system_common

  if [[ $SKIP_HARDWARE -eq 0 ]]; then
    install_hardware_tuning
  fi

  if [[ $SKIP_BOOT -eq 0 ]]; then
    install_boot_and_greeter
  fi

  log "Done! Existing files (if any) were backed up to: $BACKUP_DIR"
  log "Reboot to enjoy the Silent Obsidian boot -> nwg-hello -> Sway desktop."
}

main "$@"
