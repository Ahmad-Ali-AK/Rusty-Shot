# Rusty Shot `v2.1.9`

A lightweight, Windows 10–styled screenshot tool written in Rust, inspired by **Windows Snip & Sketch**.

## Features

- **Two Configurable Global Shortcut Slots**:
  - **Slot 1 (default)**: `PrtScr` (`PrintScreen`)
  - **Slot 2 (default)**: `Win + Shift + S` (`Super+Shift+S`)
  - Exact per-slot status (`Active`, `Conflict`, `Unavailable`, `Disabled`, `Invalid`) with real OS error messages.
  - Manual overwrite controls per slot: **Record Key** button, manual text input, quick presets (`PrtScr`, `Win + Shift + S`), **Reset Default**, **Clear / Disable**, and **Force Re-register**.
- **Single-Instance CLI Trigger (Wayland Friendly)**:
  - `rusty-shot --capture` — triggers the running tray instance using your default capture mode.
  - `rusty-shot --capture-mode region|fullscreen|window` — triggers a specific mode.
  - `rusty-shot --version` / `rusty-shot --help`
  - Bind `PrtScr` or `Win + Shift + S` in **System Settings → Keyboard → Custom Shortcuts** to `rusty-shot --capture` when your compositor blocks X11 grabs.
- **Instant Auto-Copy & Configurable Capture Modes**:
  - Every capture copies immediately to the OS clipboard with a lightweight `"Copied to clipboard"` toast confirmation.
  - Choose **Default Capture Mode (Shortcut Trigger)** in **Settings & Help**: **Region Snip**, **Full Screen**, or **Active Window** (falls back gracefully to Full Screen if window metadata is unavailable).
- **Rolling Screenshot Cache / History**:
  - Stored separately from config in `~/.cache/rusty-shot/history/` (`index.json` + PNG files, powered by `std::time::SystemTime`).
  - Toggle caching on/off, set retention from **5 minutes to 30 days** (`Minutes` / `Hours` / `Days` + presets: `15 min`, `1 hr`, `6 hr`, `1 day`, `3 days`, `7 days`, `30 days`), cap total disk size (default `100 MB`) and max items (default `50`), and clear with one click.
  - Built-in **History** window with lazy 240px thumbnails, **Copy**, **Save As**, **Open Folder**, and **Delete**.
- **System Tray & Minimize-to-Tray**:
  - Tray menu: **New Capture**, **Show Rusty Shot**, **Capture History**, **Start on Login** toggle (`~/.config/autostart/rusty-shot.desktop`), and **Exit**.
  - Event-driven idle behavior: zero continuous repaints while hidden in the tray, and full-resolution buffers are released on hide.
- **Dark Windows 10 UI & Dialogs**:
  - **About**: Dynamic version (`v2.1.9`), `"Free Palestine"`, `"Made with Love"` + Pakistan flag (emoji or vector fallback), `"احمد / Ahmed"` (with RTL/Arabic fallback font loading), and clickable link to `https://github.com/Ahmad-Ali-AK/Rusty-Shot`.
  - **Settings & Help**: Shortcut slot overrides, default capture mode, cache retention, autostart toggle, Wayland instructions, and a non-blocking GitHub Releases update checker.

## Building from Source (Linux `.deb` & `.AppImage`)

Install the required system development libraries:

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config \
  libgtk-3-dev libayatana-appindicator3-dev \
  libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxrandr-dev libdbus-1-dev libxkbcommon-dev libwayland-dev \
  libssl-dev libfontconfig1-dev libpipewire-0.3-dev libspa-0.2-dev libclang-dev file
```

### Build `.deb` (Linux Mint / Ubuntu / Debian)

```bash
cargo install cargo-deb --locked
cargo build --release --locked
cargo deb --no-build --output target/debian/rusty-shot_2.1.9_amd64.deb
```

Install on Linux Mint / Ubuntu / Debian:

```bash
sudo apt install ./target/debian/rusty-shot_2.1.9_amd64.deb
```

### Build Portable `.AppImage`

```bash
chmod +x scripts/build-appimage.sh
./scripts/build-appimage.sh
```

Produces `dist/Rusty-Shot-2.1.9-x86_64.AppImage`.

## Automated Releases

Push a tag matching `v*` (e.g., `git tag v2.1.9 && git push origin v2.1.9`) or trigger `.github/workflows/release.yml` manually to build and publish:

- `rusty-shot_2.1.9_amd64.deb`
- `Rusty-Shot-2.1.9-x86_64.AppImage`
- `SHA256SUMS.txt`

---

Made with Love 🇵🇰 — **احمد / Ahmed** — **Free Palestine**.
