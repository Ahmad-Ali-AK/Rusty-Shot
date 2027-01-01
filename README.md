<p align="center">
  <img src="rusty-shot.png" alt="Rusty Shot Logo" width="128" />
</p>

<h1 align="center">Rusty Shot <code>v2.8.3</code></h1>

<p align="center">
  A lightweight, Windows 10–styled screenshot tool written in Rust, inspired by <strong>Windows Snip &amp; Sketch</strong>.
</p>

---

## Features

- **System-Embedded Global Shortcuts** (strictly 2 slots, overrides system screenshot tools):
  - **Slot 1**: `Alt + Shift + S` (`Alt+Shift+S`) and `Ctrl + Shift + S` (`Ctrl+Shift+S`)
  - **Slot 2**: `PrtScr` (`PrintScreen`)
  - Replaces `Ctrl + Alt + A` and automatically registers in Linux desktop environments (Cinnamon/Linux Mint, GNOME, MATE) via `gsettings`, clearing the conflicting default `PrintScreen` screenshot binding unless disabled in Settings.
  - Per-slot status (`Active`, `Conflict`, `Unavailable`, `Disabled`) with **Enable / Disable** and **Force Re-register**.
- **Reliable Background Tray & Re-Open**:
  - Closing or minimizing hides Rusty Shot to the system tray while keeping GTK tray events, global hotkeys, and IPC triggers alive.
  - Clicking the app icon in Applications always reopens the running tray instance using an ACK-verified single-instance Unix socket handshake (stale sockets are automatically cleaned up).
- **Single-Instance CLI Trigger (Wayland Friendly)**:
  - `rusty-shot --capture` — triggers the running tray instance using your default capture mode.
  - `rusty-shot --capture-mode region|fullscreen|window` — triggers a specific mode.
  - `rusty-shot --version` / `rusty-shot --help`
  - Bind `Alt + Shift + S` or `PrtScr` in **System Settings → Keyboard → Custom Shortcuts** to `rusty-shot --capture` when your compositor blocks X11 grabs.
- **Instant Silent Auto-Copy (No Pop-up on Shortcut)**:
  - Shortcuts take a screenshot using your selected **Default Capture Mode** (Region Snip, Full Screen, or Active Window), copy it immediately to the OS clipboard, and show a brief confirmation notification (`"Screenshot taken — copied to clipboard"`) without popping up the main window.
  - Uses `arboard` with persistent selection ownership on X11 plus automatic Linux CLI fallback (`wl-copy` on Wayland / `xclip` on X11).
- **Configurable Capture Modes**:
  - **Region Snip**, **Full Screen**, or **Active Window** (falls back gracefully to Full Screen if window metadata is unavailable).
- **Rolling Screenshot Cache / History**:
  - Stored separately from config in `~/.cache/rusty-shot/history/` (`index.json` + PNG files, powered by `std::time::SystemTime`).
  - Toggle caching on/off, set retention from **5 minutes to 30 days** (`Minutes` / `Hours` / `Days` + presets), cap total disk size (default `100 MB`) and max items (default `50`), and clear with one click.
  - Built-in **History** window with lazy 240px thumbnails, **Copy**, **Save As**, **Open Folder**, and **Delete**.
- **Dark Windows 10 UI & Dialogs**:
  - **About**: Dynamic version (`v2.8.3`), `"Say No to Genocide"`, `"Free Palestine"` + vector Palestine flag, `"Made with Love from Pakistan"` + vector Pakistan flag, `"Ahmed"`, and clickable link to `https://github.com/Ahmad-Ali-AK/Rusty-Shot`.
  - **Settings & Help**: Shortcut slot overrides, default capture mode, cache retention, autostart toggle (`~/.config/autostart/rusty-shot.desktop`), Wayland instructions, and a non-blocking GitHub Releases update checker.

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
cargo deb --no-build --output target/debian/rusty-shot_2.8.3_amd64.deb
```

Install on Linux Mint / Ubuntu / Debian:

```bash
sudo apt install ./target/debian/rusty-shot_2.8.3_amd64.deb
```

### Build Portable `.AppImage`

```bash
chmod +x scripts/build-appimage.sh
./scripts/build-appimage.sh
```

Produces `dist/Rusty-Shot-2.8.3-x86_64.AppImage`.

## Automated Releases

Push a tag matching `v*` (e.g., `git tag v2.8.3 && git push origin v2.8.3`) or trigger `.github/workflows/release.yml` manually to build and publish:

- `rusty-shot_2.8.3_amd64.deb`
- `Rusty-Shot-2.8.3-x86_64.AppImage`
- `SHA256SUMS.txt`

---

Made with Love 🇵🇰 — **Ahmed** — **Free Palestine**.
