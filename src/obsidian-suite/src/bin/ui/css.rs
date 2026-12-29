pub const CSS: &str = r#"
window.obsidian-popup,
window.obsidian-popup > overlay,
window.launcher-win,
window.launcher-win > overlay {
  background: transparent;
  background-color: transparent;
}

.launcher-backdrop {
  background-color: rgba(6, 9, 14, 0.70);
}

.popup-card {
  background-color: #141b24;
  border: 1px solid rgba(255, 255, 255, 0.09);
  border-radius: 20px;
  padding: 18px;
  color: #edf2f7;
  box-shadow: 0 24px 60px rgba(0, 0, 0, 0.80);
}

.launcher-card {
  background-color: #141b24;
  border: 1px solid rgba(255, 255, 255, 0.095);
  border-radius: 22px;
  padding: 20px 22px 16px 22px;
  color: #edf2f7;
  box-shadow: 0 28px 72px rgba(0, 0, 0, 0.82);
}

.tab-strip,
.cat-strip {
  background-color: rgba(255, 255, 255, 0.045);
  border: 1px solid rgba(255, 255, 255, 0.05);
  border-radius: 999px;
  padding: 4px;
}

.tab-btn,
.cat-btn {
  background: transparent;
  border: 1px solid transparent;
  border-radius: 999px;
  color: #8b97a8;
  padding: 6px 12px;
  font-weight: 600;
  font-size: 12px;
  min-height: 28px;
}

.tab-btn:hover,
.cat-btn:hover {
  background-color: rgba(255, 255, 255, 0.06);
  color: #e6edf3;
}

.tab-btn.active,
.cat-btn.active {
  background: linear-gradient(135deg, rgba(115, 218, 202, 0.18), rgba(115, 218, 202, 0.08));
  border: 1px solid rgba(115, 218, 202, 0.16);
  color: #8be9d8;
}

.close-btn {
  background: rgba(255, 255, 255, 0.045);
  border: 1px solid rgba(255, 255, 255, 0.06);
  border-radius: 999px;
  color: #a6b2c4;
  padding: 0;
  min-width: 34px;
  min-height: 34px;
  font-size: 13px;
}

.close-btn:hover {
  background-color: rgba(247, 118, 142, 0.16);
  border-color: rgba(247, 118, 142, 0.22);
  color: #f7768e;
}

.section-title {
  font-size: 14.5px;
  font-weight: 700;
  letter-spacing: 0.15px;
  color: #eef0f6;
}

.muted-label {
  font-size: 11.5px;
  color: #8b95a7;
}

.list-card {
  background-color: rgba(255, 255, 255, 0.04);
  border: 1px solid rgba(255, 255, 255, 0.055);
  border-radius: 16px;
  padding: 10px;
}

.item-box {
  border-radius: 10px;
  padding: 7px 9px;
  background: transparent;
  border: 1px solid transparent;
}

.item-box:hover {
  background-color: rgba(255, 255, 255, 0.04);
}

.item-box.connected {
  background-color: rgba(115, 218, 202, 0.07);
  border: 1px solid rgba(115, 218, 202, 0.13);
}

.item-box.selected {
  background-color: rgba(115, 218, 202, 0.10);
  border: 1px solid rgba(115, 218, 202, 0.20);
}

.item-row {
  border-radius: 10px;
  padding: 7px 10px;
  background: transparent;
  border: 1px solid transparent;
  color: #dcdfe8;
}

.item-row:hover {
  background-color: rgba(255, 255, 255, 0.05);
}

.item-row.connected {
  background-color: rgba(115, 218, 202, 0.09);
  border: 1px solid rgba(115, 218, 202, 0.15);
}

.pill-btn {
  border-radius: 7px;
  padding: 3px 9px;
  min-height: 24px;
  font-size: 11.5px;
  font-weight: 600;
}

.badge-connected {
  background-color: rgba(115, 218, 202, 0.16);
  color: #73daca;
  border-radius: 6px;
  padding: 2px 7px;
  font-size: 11px;
  font-weight: 600;
}

.badge-saved {
  background-color: rgba(255, 255, 255, 0.08);
  color: #b4b9c8;
  border-radius: 6px;
  padding: 2px 7px;
  font-size: 11px;
  font-weight: 600;
}

.icon-btn {
  background-color: rgba(255, 255, 255, 0.055);
  border: 1px solid rgba(255, 255, 255, 0.08);
  border-radius: 9px;
  color: #dcdfe8;
  padding: 5px 10px;
  min-width: 34px;
  min-height: 28px;
  font-family: "JetBrainsMono Nerd Font", "Cantarell", sans-serif;
}

.icon-btn:hover {
  background-color: rgba(255, 255, 255, 0.11);
  border-color: rgba(255, 255, 255, 0.16);
}

.icon-btn.muted-btn {
  background-color: rgba(247, 118, 142, 0.16);
  border-color: rgba(247, 118, 142, 0.28);
  color: #f7768e;
}

.icon-btn.muted-btn:hover {
  background-color: rgba(247, 118, 142, 0.25);
}

.pin-btn {
  color: #8b95a7;
  border-radius: 999px;
  min-width: 30px;
  min-height: 30px;
  padding: 0;
}

.pin-btn.active {
  background-color: rgba(229, 192, 123, 0.18);
  border-color: rgba(229, 192, 123, 0.48);
  color: #e5c07b;
}

.pin-btn.active:hover {
  background-color: rgba(229, 192, 123, 0.28);
}

.action-primary {
  background-color: #73daca;
  color: #0b0e14;
  border: none;
  border-radius: 8px;
  padding: 5px 12px;
  font-weight: 700;
}

.action-primary:hover {
  background-color: #8be9d8;
}

.action-danger {
  background-color: rgba(224, 108, 117, 0.10);
  color: #d97780;
  border: 1px solid rgba(224, 108, 117, 0.22);
  border-radius: 8px;
  padding: 5px 11px;
  font-weight: 600;
}

.action-danger:hover {
  background-color: rgba(224, 108, 117, 0.20);
}

.power-tile {
  background-color: rgba(255, 255, 255, 0.045);
  border: 1px solid rgba(255, 255, 255, 0.07);
  border-radius: 10px;
  padding: 10px 12px;
  color: #dcdfe8;
  font-weight: 600;
}

.power-tile:hover {
  background-color: rgba(255, 255, 255, 0.10);
  border-color: rgba(255, 255, 255, 0.15);
}

.power-tile.danger:hover {
  background-color: rgba(224, 108, 117, 0.15);
  border-color: rgba(224, 108, 117, 0.28);
  color: #e06c75;
}

entry.pw-entry {
  background-color: rgba(10, 11, 16, 0.9);
  color: #e2e4ec;
  border: 1px solid rgba(255, 255, 255, 0.08);
  border-radius: 8px;
  padding: 4px 8px;
  outline: none;
  box-shadow: none;
}

entry.pw-entry:focus,
entry.pw-entry:focus-within {
  border-color: rgba(115, 218, 202, 0.22);
  outline: none;
  box-shadow: none;
}

scale {
  padding: 4px 0;
}

scale trough {
  background-color: rgba(255, 255, 255, 0.09);
  min-height: 8px;
  border-radius: 99px;
}

scale highlight {
  background-color: #73daca;
  border-radius: 99px;
}

scale slider {
  background-color: #eef3f8;
  min-width: 16px;
  min-height: 16px;
  margin: -4px 0;
  border-radius: 99px;
  box-shadow: 0 2px 6px rgba(0, 0, 0, 0.45);
}

scale.muted-scale highlight {
  background-color: rgba(247, 118, 142, 0.42);
}

scale.muted-scale slider {
  background-color: #f7768e;
}

.static-icon-chip {
  background-color: rgba(255, 255, 255, 0.045);
  border: 1px solid rgba(255, 255, 255, 0.06);
  border-radius: 9px;
  color: #cfd8e5;
  min-width: 34px;
  min-height: 28px;
  padding: 4px 10px;
  font-family: "JetBrainsMono Nerd Font", "Cantarell", sans-serif;
}

switch {
  background-color: rgba(255, 255, 255, 0.14);
  border: 1px solid rgba(255, 255, 255, 0.12);
  border-radius: 14px;
}

switch:checked {
  background-color: rgba(115, 218, 202, 0.35);
  border-color: rgba(115, 218, 202, 0.70);
}

switch slider {
  background-color: #cbd5e1;
  border-radius: 99px;
}

switch:checked slider {
  background-color: #73daca;
}

.search-box {
  background-color: rgba(255, 255, 255, 0.05);
  border: 1px solid rgba(255, 255, 255, 0.075);
  border-radius: 12px;
  padding: 7px 12px;
}

.search-box:focus-within {
  border-color: rgba(115, 218, 202, 0.24);
  background-color: rgba(255, 255, 255, 0.065);
}

entry.search-input,
entry.search-input:focus,
entry.search-input:focus-within,
entry.search-input > text {
  background: transparent;
  background-color: transparent;
  border: none;
  box-shadow: none;
  outline: none;
  outline-width: 0;
  outline-style: none;
  color: #eef0f6;
  font-size: 14px;
  font-weight: 500;
  min-height: 24px;
}

.search-icon {
  color: #8b90a3;
  font-size: 15px;
}

.count-pill {
  background-color: rgba(255, 255, 255, 0.06);
  color: #9aa0b2;
  border-radius: 8px;
  padding: 2px 8px;
  font-size: 11px;
  font-weight: 600;
}

flowboxchild {
  padding: 2px;
  background: transparent;
  border-radius: 12px;
}

flowboxchild:selected {
  background: transparent;
}

.app-tile {
  background-color: rgba(255, 255, 255, 0.045);
  border: 1px solid rgba(255, 255, 255, 0.055);
  border-radius: 14px;
  padding: 13px 8px;
  color: #edf2f7;
  transition: all 120ms ease;
}

.app-tile:hover {
  background-color: rgba(115, 218, 202, 0.07);
  border-color: rgba(115, 218, 202, 0.14);
}

.app-tile.selected {
  background-color: rgba(115, 218, 202, 0.12);
  border: 1px solid rgba(115, 218, 202, 0.22);
}

.app-name {
  font-size: 12px;
  font-weight: 600;
  color: #e6edf3;
}

.app-sub {
  font-size: 11px;
  color: #8b95a7;
}

.hint-bar {
  color: #8b95a7;
  font-size: 11.5px;
  padding-top: 2px;
}

/* Incoming Call Banner */
.call-card {
  background-color: #141b24;
  border: 1px solid rgba(115, 218, 202, 0.42);
  border-radius: 18px;
  padding: 14px 16px;
  color: #edf2f7;
  box-shadow: 0 20px 54px rgba(0, 0, 0, 0.85);
}

.call-avatar {
  border-radius: 12px;
  min-width: 48px;
  min-height: 48px;
}

.call-badge {
  background-color: rgba(255, 255, 255, 0.07);
  color: #c8d2e0;
  border-radius: 6px;
  padding: 1px 7px;
  font-size: 10.5px;
  font-weight: 700;
}

.call-ringing-pill {
  color: #73daca;
  font-size: 11px;
  font-weight: 700;
}

.call-accept-btn {
  background-color: rgba(115, 218, 202, 0.18);
  border: 1px solid rgba(115, 218, 202, 0.34);
  border-radius: 10px;
  color: #8be9d8;
  padding: 7px 12px;
  font-weight: 700;
  font-size: 12.5px;
  font-family: "JetBrainsMono Nerd Font", "Cantarell", sans-serif;
}

.call-accept-btn:hover {
  background-color: rgba(115, 218, 202, 0.30);
}

.call-decline-btn {
  background-color: rgba(247, 118, 142, 0.14);
  border: 1px solid rgba(247, 118, 142, 0.30);
  border-radius: 10px;
  color: #ff9eb0;
  padding: 7px 12px;
  font-weight: 700;
  font-size: 12.5px;
  font-family: "JetBrainsMono Nerd Font", "Cantarell", sans-serif;
}

.call-decline-btn:hover {
  background-color: rgba(247, 118, 142, 0.26);
  color: #f7768e;
}
"#;
