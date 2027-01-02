<p align="center">
  <img src="rusty-shot.png" alt="Rusty Shot Logo" width="128" />
</p>

<h1 align="center">Rusty Shot <code>v2.9.3</code></h1>

<p align="center">
  A lightweight, Windows 10–styled screenshot tool written in Rust, inspired by <strong>Windows Snip &amp; Sketch</strong>.
</p>

---

## Features

- **Two Ways to Take Screenshots via Global Shortcuts**:
  - **Direct Capture** (uses your selected default mode — Region Snip, Full Screen, or Active Window — silently with no pop-up):
    - **Slot 1**: `Alt + Shift + S` (`Alt+Shift+S`)
    - **Slot 2**: `PrtScr` (`PrintScreen`) — automatically overrides the default Linux desktop screenshot binding (Cinnamon/Linux Mint, GNOME, MATE) via `gsettings` unless disabled in Settings.
  - **Capture Mode Picker Popup** (opens a compact popup asking **Region Snip**, **Full Screen**, or **Active Window**, or `Esc` to cancel):
    - **Slot 3**: `Ctrl + Alt + P` (`Ctrl+Alt+P`)
- **Reliable Background Tray & Re-Open**:
  - Closing or minimizing hides Rusty Shot to the system tray while keeping GTK tray events, global hotkeys, and IPC triggers alive.
  - Clicking the app icon in the tray or Applications menu restores the window reliably via an ACK-verified single-instance Unix socket handshake.
- **Single-Instance CLI Triggers (Wayland Friendly)**:
  - `rusty-shot --capture` — direct capture in your default mode.
  - `rusty-shot --capture-mode region|fullscreen|window` — capture in a specific mode.
  - `rusty-shot --picker` — open the Capture Mode Picker popup.
  - `rusty-shot --version` / `rusty-shot --help`
- **Instant Silent Auto-Copy**:
  - Every capture copies immediately to the OS clipboard with zero manual click needed and shows a brief confirmation notification (`notify-send` on Linux).
  - Uses `arboard` with persistent selection ownership on X11 plus automatic Linux CLI fallback (`wl-copy` on Wayland / `xclip` on X11).
- **Rolling Screenshot Cache / History**:
  - Stored separately from config in `~/.cache/rusty-shot/history/` (`index.json` + PNG files, powered by `std::time::SystemTime`).
  - Configurable enable/disable toggle, retention from **5 minutes to 30 days** (`Minutes` / `Hours` / `Days` + presets), max size (default `100 MB`), max items (default `50`), lazy 240px thumbnails, **Copy**, **Save As**, **Open Folder**, and **Delete**.
- **Dark Windows 10 UI & Dialogs**:
  - **About**: Dynamic version (`v2.9.3`), `"Say No to Genocide"`, `"Free Palestine"` + vector Palestine flag, `"Made with Love from Pakistan"` + vector Pakistan flag, `"Ahmed"`, and clickable link to `https://github.com/Ahmad-Ali-AK/Rusty-Shot`.
  - **Settings & Help**: Shortcut slots, default capture mode, cache retention, autostart toggle, Wayland instructions, and a non-blocking GitHub Releases update checker.

## Downloads & Supported Platforms

Automated GitHub Releases (`v2.9.3`) build independent packages for:

| Platform | Package |
| --- | --- |
| **Linux Mint / Ubuntu / Debian** | `rusty-shot_2.9.3_amd64.deb` |
| **Portable Linux** | `Rusty-Shot-2.9.3-x86_64.AppImage` |
| **Snap** | `rusty-shot_2.9.3_amd64.snap` (`snap/snapcraft.yaml`) |
| **Flatpak / Flathub** | `Rusty-Shot-2.9.3-x86_64.flatpak` (`packaging/flathub/`) |
| **Windows Setup Installer** | `Rusty-Shot-Setup-2.9.3-x86_64.exe` (`packaging/windows/rusty-shot.iss`) |
| **Windows Standalone** | `Rusty-Shot-2.9.3-windows-x86_64.exe` |

## Building from Source

### Linux `.deb` & `.AppImage`

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config \
  libgtk-3-dev libayatana-appindicator3-dev \
  libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxrandr-dev libdbus-1-dev libxkbcommon-dev libwayland-dev \
  libssl-dev libfontconfig1-dev libpipewire-0.3-dev libspa-0.2-dev libclang-dev file

cargo install cargo-deb --locked
cargo build --release --locked
cargo deb --no-build --output dist/rusty-shot_2.9.3_amd64.deb
chmod +x scripts/build-appimage.sh && ./scripts/build-appimage.sh
```

### Snap

```bash
snapcraft
```

### Flatpak (Flathub manifest)

```bash
flatpak-builder --force-clean --repo=flatpak-repo build-dir \
  packaging/flathub/io.github.ahmad_ali_ak.RustyShot.yml
flatpak build-bundle flatpak-repo dist/Rusty-Shot-2.9.3-x86_64.flatpak \
  io.github.ahmad_ali_ak.RustyShot
```

### Windows Setup `.exe`

```powershell
cargo build --release --locked
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" "packaging\windows\rusty-shot.iss"
```

---

Say No to Genocide • **Free Palestine** • Made with Love from Pakistan — **Ahmed**.
