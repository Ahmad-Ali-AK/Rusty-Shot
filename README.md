# Rusty Shot

A lightweight, Windows 10–styled screenshot tool written in Rust, inspired by **Windows Snip & Sketch**.

## Features

- **Global Shortcut (with Manual Override)**: Defaults to `Ctrl+Shift+V` from anywhere (even when minimized to the system tray). If a shortcut is inactive or taken by another app, click **Settings / Help** (or the status bar shortcut badge) to enter a custom combo or choose a quick preset (`Ctrl+Shift+S`, `Ctrl+Alt+S`, `Alt+Shift+V`, `Ctrl+Shift+X`, `F9`).
- **Configurable Shortcut Mode**: Choose whether your global shortcut triggers **Region Snip** or **Full Screen** in **Settings / Help**.
- **Auto-Copy to Clipboard**: Captures taken via shortcut or toolbar are automatically copied to the clipboard without needing to click Save (toggleable in **Settings / Help**), with persistent clipboard ownership on Linux X11.
- **System Tray & Minimize-to-Tray**: Tray context menu with **New Capture**, **Show Rusty Shot**, **Start on Login** toggle, and **Exit**. Closing or minimizing the window hides it to the tray instead of exiting.
- **Auto-Start on Login** (synced between the tray menu and Help dialog):
  - **Windows**: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
  - **Linux**: `~/.config/autostart/rusty-shot.desktop`
- **Capture Modes**:
  - **Region Snip**: Frozen full-screen overlay with dimmed backdrop, bright cutout, `#0078D7` selection border, corner handles, live `W × H px` dimensions badge, and `Esc` / right-click to cancel.
  - **Full Screen**: Immediate primary monitor capture.
- **Clipboard & Export**: Every capture is automatically copied to the clipboard, previewed in the main window, and can be exported with **Save As (PNG)**.
- **Dark Windows 10 UI**: `#1F1F1F` toolbar and status bar with `#0078D7` accent buttons and active shortcut display.
- **Dialogs**:
  - **About**: Version, "Free Palestine", "Made with Love 🇵🇰", `احمد / Ahmed`, clickable GitHub link, and OS-appropriate fallback font loading for Urdu script and emoji.
  - **Help & Settings**: Feature guide, synced **Start on Login** toggle, and a non-blocking **Check for Updates** button querying GitHub Releases for `Ahmad-Ali-AK/Rusty-Shot`.

## Building from Source

### Windows (`.exe`)

Requirements: Rust toolchain (`stable-x86_64-pc-windows-msvc`) and Visual Studio Build Tools.

```powershell
cargo build --release
```

The standalone executable (no console window) is written to:

```text
target/release/rusty-shot.exe
```

### Linux Mint / Ubuntu / Debian (`.deb`)

Install the required system development libraries:

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config \
  libgtk-3-dev libayatana-appindicator3-dev \
  libx11-dev libxcb1-dev libxrandr-dev libdbus-1-dev \
  libxkbcommon-dev libwayland-dev libclang-dev \
  libpipewire-0.3-dev libspa-0.2-dev libgbm-dev
```

Build the binary and `.deb` package:

```bash
cargo install cargo-deb
cargo build --release
cargo deb --no-build
```

The `.deb` package is generated under `target/debian/rusty-shot_*.deb` and can be installed on Linux Mint with:

```bash
sudo apt install ./target/debian/rusty-shot_*.deb
```

### Portable Linux (`.AppImage`)

After running `cargo build --release`:

```bash
mkdir -p AppDir/usr/bin AppDir/usr/share/applications AppDir/usr/share/icons/hicolor/256x256/apps
cp target/release/rusty-shot AppDir/usr/bin/rusty-shot
cp packaging/rusty-shot.desktop AppDir/rusty-shot.desktop
cp packaging/rusty-shot.desktop AppDir/usr/share/applications/rusty-shot.desktop
cp assets/icon.png AppDir/rusty-shot.png
cp assets/icon.png AppDir/usr/share/icons/hicolor/256x256/apps/rusty-shot.png

cat > AppDir/AppRun <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="${HERE}/usr/bin:${PATH}"
exec "${HERE}/usr/bin/rusty-shot" "$@"
EOF
chmod +x AppDir/AppRun

curl -fsSL -o appimagetool \
  https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
chmod +x appimagetool
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 ./appimagetool AppDir Rusty-Shot-x86_64.AppImage
```

## Automated Releases (GitHub Actions)

Push a tag matching `v*` (for example `git tag v2.1.9 && git push origin v2.1.9`) or manually trigger `.github/workflows/release.yml` to build and attach:

- `Rusty-Shot-windows-x86_64.exe`
- `rusty-shot_2.1.9_amd64.deb`
- `Rusty-Shot-2.1.9-x86_64.AppImage`

## Notes

- On Linux **Wayland** sessions, global shortcuts via X11 (`global-hotkey`) and some direct screen captures depend on XWayland/PipeWire permissions. If `Ctrl+Shift+V` cannot be registered globally, you can bind `rusty-shot` or use the tray menu / toolbar buttons.
- Made with Love 🇵🇰 — **احمد / Ahmed** — **Free Palestine**.
