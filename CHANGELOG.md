# Changelog

All notable changes to **Rusty Shot** are documented in this file.

## [2.9.3] - 2027-01-02

### Added
- **Capture Mode Picker popup shortcut (`Ctrl + Alt + P`)**: Added a 3rd shortcut slot, `--picker` CLI flag, `IpcCommand::Picker`, tray menu entry (`"Capture Mode Picker..."`), and `.desktop` action. Opening the picker lets you choose **Region Snip**, **Full Screen**, or **Active Window** (or `Esc` to cancel) while keeping Slots 1 & 2 (`Alt + Shift + S` and `PrtScr`) for instant direct capture using the mode selected in Settings.
- **Snap packaging**: Added `snap/snapcraft.yaml` (`core24`, strict confinement plugs).
- **Flatpak / Flathub manifests**: Added `packaging/flathub/io.github.ahmad_ali_ak.RustyShot.yml` and AppStream metainfo XML (`packaging/flathub/io.github.ahmad_ali_ak.RustyShot.metainfo.xml`).
- **Windows Setup `.exe` installer**: Added Inno Setup script `packaging/windows/rusty-shot.iss` to build `Rusty-Shot-Setup-2.9.3-x86_64.exe` with Start Menu shortcut, optional Desktop shortcut, optional Start on Login entry, and uninstaller.
- **Independent multi-platform CI jobs**: Updated `.github/workflows/release.yml` so Linux (`.deb` + `.AppImage`), Windows (`.exe` + Setup `.exe`), Snap (`.snap`), and Flatpak (`.flatpak`) build independently without blocking each other.

### Changed
- Bumped package version to `2.9.3` across `Cargo.toml`, `Cargo.lock`, `README.md`, packaging manifests, and `.github/workflows/release.yml`.

## [2.8.3] - 2027-01-01

### Changed
- Bumped package version to `2.8.3` across `Cargo.toml`, `Cargo.lock`, `README.md`, and `.github/workflows/release.yml`.

## [2.7.6] - 2027-01-01

### Fixed
- **System tray icon click-to-open**: Reordered `"Show Rusty Shot"` to the top of the tray menu, set `with_menu_on_left_click(false)`, and handled both left single-click and double-click `TrayIconEvent`s.
- **Silent shortcut captures (no window pop-up)**: Captures triggered by global shortcuts or `--capture` now copy straight to the clipboard according to the selected mode (Region Snip, Full Screen, or Active Window) and show a brief desktop confirmation notification (`notify-send`) without popping up the main window.
- **Replaced `Ctrl + Alt + A` with `PrtScr` & system override**: Strictly two shortcuts now (`Alt + Shift + S` and `PrtScr`). Added Linux `system_shortcuts` integration (`gsettings`) to embed enabled bindings into Cinnamon/Linux Mint, GNOME, and MATE and override the default OS `PrintScreen` screenshot binding unless disabled in Settings.
- **About dialog**: Added `"Say No to Genocide"`, `"Free Palestine"` with a vector Palestine flag, `"Made with Love from Pakistan"` with a vector Pakistan flag, `"Ahmed"`, and the GitHub repo link. Removed the `"Flag font"` footer and emoji font loader.
- **App only opened once / dead after close**: Added `"OK\n"` ACK verification to the single-instance Unix socket IPC handshake (stale or unresponsive sockets are automatically removed so clicking the app icon in Applications always opens Rusty Shot) and moved `ipc::cleanup()` to after `eframe::run_native` returns.
- **No screenshots after closing to tray**: Spawned zero-CPU blocking forwarder threads for `GlobalHotKeyEvent`, `TrayIconEvent`, and `MenuEvent` to immediately wake the UI, and kept a lightweight `100ms` hidden-state timer so Linux GTK tray events remain responsive while hidden in the tray.
- **Cross-distro shortcuts**: Replaced `Ctrl + Shift + S` (which conflicted with Save As / Linux Mint) and OS-grabbed `PrtScr` with **`Alt + Shift + S`** and **`Ctrl + Alt + A`**, which work reliably across GNOME, Cinnamon, KDE, XFCE, and MATE. Existing configs migrate automatically.
- **Automatic clipboard copy**: Captures continue to copy immediately to the clipboard with zero manual click required, and Linux now has an automatic `wl-copy` / `xclip` PNG fallback if `arboard` fails on a compositor.

### Changed
- Bumped package version to `2.7.6` across `Cargo.toml`, `Cargo.lock`, `README.md`, and `.github/workflows/release.yml`.
- Updated `README.md` with the centered project logo (`rusty-shot.png`).

## [2.4.1] - 2026-12-30

### Changed
- Bumped package version to `2.4.1` across `Cargo.toml`, `Cargo.lock`, `README.md`, and `.github/workflows/release.yml`.

## [2.3.7] - 2026-12-30

### Changed
- Bumped package version to `2.3.7` across `Cargo.toml`, `Cargo.lock`, `README.md`, and `.github/workflows/release.yml`.
- Updated the second global shortcut from `Win + Shift + S` (which conflicts on Linux Mint) to **`Ctrl + Shift + S`**. Strictly two shortcuts are supported: **`PrtScr`** and **`Ctrl + Shift + S`**.
- Optimized release builds for smaller package size (`opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`) and enabled `--comp xz` compression in `scripts/build-appimage.sh`.
- Fixed clicking the app icon in Applications to reliably reopen the running tray instance (`BufReader::read_line` + `Shutdown::Write` IPC handshake and `StartupNotify=true` in `.desktop`).

### Removed
- Removed all other shortcuts (including `Win + Shift + S`), arbitrary key-string parsing, the `Record Key` widget, and alternate shortcut bindings.
- Removed the Urdu script name and Urdu/Arabic font loader from the app and About dialog (displays `Ahmed`).

## [2.1.9] - 2026-12-30

### Changed
- Bumped package version to `2.1.9` across `Cargo.toml`, `Cargo.lock`, packaging metadata, docs, and release workflow.
- Switched all runtime version strings (window title, About dialog, CLI `--version`, update checker `User-Agent`, and cache metadata) strictly to `env!("CARGO_PKG_VERSION")`.
- Replaced legacy shortcuts completely (removed `Ctrl+Shift+V` and older experimental bindings) with **strictly two configurable global shortcut slots**:
  - Slot 1 (default): **PrtScr** (`PrintScreen`)
  - Slot 2 (default): **Win + Shift + S** (`Super+Shift+S`)
- Updated `.github/workflows/release.yml` to build and publish **only two Linux packages**: `rusty-shot_2.1.9_amd64.deb` and `Rusty-Shot-2.1.9-x86_64.AppImage`, with Node 24-compatible GitHub Actions and `SHA256SUMS.txt`.

### Added
- **Manual Shortcut Overwrite & Conflict Recovery**:
  - Per-slot status indicator: `Active`, `Conflict`, `Unavailable`, `Disabled`, or `Invalid` with real OS error messages.
  - Per-slot controls: key-capture **Record Key** button, manual key-string input + **Apply**, presets for `PrtScr` and `Win + Shift + S`, **Reset Default**, **Clear / Disable**, and **Force Re-register**.
  - Automatic config migration on load (strips unknown/legacy keys, fills missing Slot 1 / Slot 2 defaults, preserves valid user overrides).
- **Single-Instance IPC & Wayland CLI Trigger**:
  - Added `--capture`, `--capture-mode region|fullscreen|window`, `--version`, and `--help`.
  - Signals the running tray instance over a Unix domain socket with zero duplicate processes so Wayland users can bind `PrtScr` / `Win + Shift + S` in System Settings → Keyboard → Custom Shortcuts.
- **Instant Auto-Copy & Default Capture Mode**:
  - Captures triggered by shortcuts or `--capture` immediately copy to the OS clipboard with a lightweight non-intrusive `"Copied to clipboard"` toast confirmation.
  - Added **Default Capture Mode (Shortcut Trigger)** setting: **Region Snip**, **Full Screen**, or **Active Window** (with graceful fallback to Full Screen if window metadata is unavailable).
  - Atomic config writes (temp file + `sync_all` + rename).
- **Rolling Screenshot Cache / History**:
  - Stores cached PNG captures and compact `index.json` separately in the OS cache directory (`$XDG_CACHE_HOME/rusty-shot/history/` on Linux) using `std::time::SystemTime` (no `chrono`).
  - Configurable enable/disable toggle, retention duration (`Minutes`, `Hours`, `Days`, clamped 5 min – 30 days) with quick presets (`15 min`, `1 hr`, `6 hr`, `1 day`, `3 days`, `7 days`, `30 days`), max size in MB (default `100 MB`), max item count (default `50`), and **Clear Cache Now** showing item count and disk usage.
  - Lightweight **History** view with lazy 240px thumbnails, re-copy, Save As PNG, Open Folder, and delete entry.
- **Resource Usage Optimizations**:
  - Event-driven idle behavior when hidden in the system tray (zero continuous `egui` repaints).
  - Releases full-resolution RGBA buffers and GPU textures immediately when hidden to tray; drops history thumbnails when History closes.
  - Offloads PNG cache writes and update checks to short-lived on-demand `std::thread` workers (no async runtime).
  - Release profile optimized with `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, and `strip = true`.
- **About Dialog Vector Flag Fallback**:
  - Added a crisp vector Pakistan flag fallback rendered with `egui::Painter` when color emoji fonts are unavailable.
- **Unit Tests**:
  - Added tests for CLI argument parsing, legacy config migration, cache TTL expiration (minutes/hours/days + bounds), cache size/item cap eviction, and hotkey parsing/display formatting.

### Removed
- Removed all references to legacy `Ctrl+Shift+V` shortcut.
- Removed Windows `.exe` job from `.github/workflows/release.yml` (release builds now produce `.deb` and `.AppImage` only).
