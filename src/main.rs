#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use arboard::{Clipboard, ImageData};
use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, Context, CornerRadius, CursorIcon, FontId,
    Frame as EguiFrame, Id, Key, Layout, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, ViewportCommand, Visuals,
};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use image::{imageops::FilterType, ColorType, ImageFormat};
use serde_json::{json, Value};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use xcap::{Monitor, Window as CaptureWindow};

const APP_NAME: &str = "Rusty Shot";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const GITHUB_REPO_URL: &str = "https://github.com/Ahmad-Ali-AK/Rusty-Shot";
const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/Ahmad-Ali-AK/Rusty-Shot/releases/latest";

// Strictly three global shortcut slots:
// - Slots 1 & 2: Direct capture using the mode selected in Settings
// - Slot 3: Opens the Capture Mode Picker popup (Region Snip / Full Screen / Active Window)
const DEFAULT_SLOT_1: &str = "Alt+Shift+S";
const DEFAULT_SLOT_2: &str = "PrtScr";
const DEFAULT_SLOT_3: &str = "Ctrl+Alt+P";

// Cache bounds and defaults
const MIN_RETENTION_SECS: u64 = 5 * 60; // 5 minutes
const MAX_RETENTION_SECS: u64 = 30 * 24 * 3600; // 30 days
const DEFAULT_RETENTION_VALUE: u64 = 1;
const DEFAULT_RETENTION_UNIT: RetentionUnit = RetentionUnit::Days;
const DEFAULT_MAX_CACHE_MB: u64 = 100;
const DEFAULT_MAX_CACHE_ITEMS: usize = 50;
const CACHE_PRUNE_INTERVAL: Duration = Duration::from_secs(10 * 60); // 10 minutes
const THUMBNAIL_MAX_WIDTH: u32 = 240;

const ICON_PNG_BYTES: &[u8] = include_bytes!("../assets/icon.png");

// Windows 10 dark theme palette
const BG_DARK: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x1F);
const BG_ELEVATED: Color32 = Color32::from_rgb(0x28, 0x28, 0x28);
const BG_CONTROL: Color32 = Color32::from_rgb(0x30, 0x30, 0x30);
const BG_CANVAS: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
const BORDER_COLOR: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x3A);
const ACCENT: Color32 = Color32::from_rgb(0x00, 0x78, 0xD7);
const ACCENT_HOVER: Color32 = Color32::from_rgb(0x1A, 0x86, 0xDC);
const ACCENT_ACTIVE: Color32 = Color32::from_rgb(0x00, 0x5A, 0x9E);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF5, 0xF5, 0xF5);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xC2, 0xC2, 0xC2);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x8C, 0x8C, 0x8C);
const STATUS_OK: Color32 = Color32::from_rgb(0x4C, 0xC3, 0x8A);
const STATUS_WARN: Color32 = Color32::from_rgb(0xF0, 0xB4, 0x4C);
const STATUS_ERR: Color32 = Color32::from_rgb(0xF4, 0x70, 0x67);
const STATUS_INFO: Color32 = Color32::from_rgb(0x4C, 0xC2, 0xFF);

const MAIN_WIN_SIZE: Vec2 = Vec2::new(960.0, 640.0);
const MAIN_WIN_MIN_SIZE: Vec2 = Vec2::new(660.0, 440.0);

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// CLI Parsing & Single-Instance IPC
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliAction {
    RunGui,
    ShowVersion,
    ShowHelp,
    Capture(Option<CaptureMode>),
    Picker,
}

fn parse_cli_args(args: &[String]) -> Result<CliAction, String> {
    let mut i = 0;
    let mut capture_requested = false;
    let mut capture_mode: Option<CaptureMode> = None;

    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--version" | "-V" => return Ok(CliAction::ShowVersion),
            "--help" | "-h" => return Ok(CliAction::ShowHelp),
            "--picker" | "--capture-picker" => return Ok(CliAction::Picker),
            "--capture" => {
                capture_requested = true;
            }
            "--capture-mode" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --capture-mode (use region, fullscreen, or window).".to_owned())?;
                capture_mode = Some(CaptureMode::parse_strict(value)?);
                capture_requested = true;
            }
            _ if arg.starts_with("--capture-mode=") => {
                let value = &arg["--capture-mode=".len()..];
                capture_mode = Some(CaptureMode::parse_strict(value)?);
                capture_requested = true;
            }
            other => {
                return Err(format!(
                    "Unknown argument '{other}'. Run 'rusty-shot --help' for usage."
                ));
            }
        }
        i += 1;
    }

    if capture_requested {
        Ok(CliAction::Capture(capture_mode))
    } else {
        Ok(CliAction::RunGui)
    }
}

fn print_cli_help() {
    println!(
        "{APP_NAME} v{APP_VERSION}\n\
         A lightweight, Windows 10-styled screenshot tool.\n\n\
         USAGE:\n\
         \trusty-shot [OPTIONS]\n\n\
         OPTIONS:\n\
         \t--capture                          Trigger a screenshot using the default mode\n\
         \t--capture-mode region|fullscreen|window\n\
         \t                                   Trigger a screenshot in the specified mode\n\
         \t--picker                           Open the Capture Mode Picker popup\n\
         \t-V, --version                      Print version information and exit\n\
         \t-h, --help                         Print this help message and exit\n\n\
         WAYLAND SHORTCUT TIP:\n\
         \tBind Alt+Shift+S or PrtScr to: rusty-shot --capture\n\
         \tBind Ctrl+Alt+P to:            rusty-shot --picker"
    );
}

#[derive(Debug, Clone)]
enum IpcCommand {
    Show,
    Capture(Option<CaptureMode>),
    Picker,
}

impl IpcCommand {
    fn encode(&self) -> &'static str {
        match self {
            IpcCommand::Show => "SHOW\n",
            IpcCommand::Capture(None) => "CAPTURE:default\n",
            IpcCommand::Capture(Some(CaptureMode::Region)) => "CAPTURE:region\n",
            IpcCommand::Capture(Some(CaptureMode::FullScreen)) => "CAPTURE:fullscreen\n",
            IpcCommand::Capture(Some(CaptureMode::ActiveWindow)) => "CAPTURE:window\n",
            IpcCommand::Picker => "PICKER\n",
        }
    }

    fn decode(line: &str) -> Option<Self> {
        match line.trim() {
            "SHOW" => Some(IpcCommand::Show),
            "CAPTURE:default" => Some(IpcCommand::Capture(None)),
            "CAPTURE:region" => Some(IpcCommand::Capture(Some(CaptureMode::Region))),
            "CAPTURE:fullscreen" => Some(IpcCommand::Capture(Some(CaptureMode::FullScreen))),
            "CAPTURE:window" => Some(IpcCommand::Capture(Some(CaptureMode::ActiveWindow))),
            "PICKER" => Some(IpcCommand::Picker),
            _ => None,
        }
    }
}

#[cfg(unix)]
mod ipc {
    use super::{IpcCommand, Receiver, Sender};
    use std::io::{BufRead, BufReader, Write};
    use std::net::Shutdown;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::time::Duration;

    pub fn socket_path() -> PathBuf {
        #[cfg(target_os = "linux")]
        let base = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir);
        #[cfg(not(target_os = "linux"))]
        let base = std::env::temp_dir();
        base.join("rusty-shot.sock")
    }

    /// Tries to send a command to an already-running Rusty Shot instance and waits for an ACK.
    /// Returns `true` only if a live instance confirmed receipt; stale sockets are removed.
    pub fn try_send(cmd: &IpcCommand) -> bool {
        let path = socket_path();
        let Ok(mut stream) = UnixStream::connect(&path) else {
            let _ = std::fs::remove_file(&path);
            return false;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        if stream.write_all(cmd.encode().as_bytes()).is_err() {
            let _ = std::fs::remove_file(&path);
            return false;
        }
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Write);
        let mut ack = String::new();
        let mut reader = BufReader::new(stream);
        if reader.read_line(&mut ack).is_ok() && ack.trim() == "OK" {
            true
        } else {
            let _ = std::fs::remove_file(&path);
            false
        }
    }

    /// Starts the single-instance Unix socket listener on a dedicated blocking thread.
    /// Zero CPU usage while idle; wakes the UI immediately when a command arrives.
    pub fn start_listener(tx: Sender<IpcCommand>, wake_cb: Box<dyn Fn() + Send + Sync>) {
        let path = socket_path();
        let _ = std::fs::remove_file(&path);
        let Ok(listener) = UnixListener::bind(&path) else {
            return;
        };
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    continue;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                let mut line = String::new();
                let read_ok = {
                    let mut reader = BufReader::new(&mut stream);
                    reader.read_line(&mut line).is_ok()
                };
                if read_ok {
                    if let Some(cmd) = IpcCommand::decode(&line) {
                        if tx.send(cmd).is_ok() {
                            let _ = stream.write_all(b"OK\n");
                            let _ = stream.flush();
                            wake_cb();
                        }
                    }
                }
            }
        });
    }

    pub fn cleanup() {
        let _ = std::fs::remove_file(socket_path());
    }

    #[allow(dead_code)]
    pub type IpcRx = Receiver<IpcCommand>;
}

#[cfg(not(unix))]
mod ipc {
    use super::{IpcCommand, Sender};
    pub fn try_send(_cmd: &IpcCommand) -> bool {
        false
    }
    pub fn start_listener(_tx: Sender<IpcCommand>, _wake_cb: Box<dyn Fn() + Send + Sync>) {}
    pub fn cleanup() {}
}

// ---------------------------------------------------------------------------
// Capture Image & Modes
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct CapturedImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl CapturedImage {
    fn from_rgba_image(img: image::RgbaImage) -> Self {
        let (width, height) = img.dimensions();
        Self {
            width,
            height,
            rgba: img.into_raw(),
        }
    }

    fn to_color_image(&self) -> ColorImage {
        ColorImage::from_rgba_unmultiplied([self.width as usize, self.height as usize], &self.rgba)
    }

    fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Option<Self> {
        let x0 = x.min(self.width);
        let y0 = y.min(self.height);
        let x1 = x0.saturating_add(w).min(self.width);
        let y1 = y0.saturating_add(h).min(self.height);
        let cw = x1.saturating_sub(x0);
        let ch = y1.saturating_sub(y0);
        if cw == 0 || ch == 0 {
            return None;
        }
        let mut out = Vec::with_capacity((cw * ch * 4) as usize);
        let src_stride = (self.width * 4) as usize;
        let row_bytes = (cw * 4) as usize;
        for row in y0..y1 {
            let start = row as usize * src_stride + (x0 * 4) as usize;
            out.extend_from_slice(&self.rgba[start..start + row_bytes]);
        }
        Some(Self {
            width: cw,
            height: ch,
            rgba: out,
        })
    }

    fn save_png(&self, path: &Path) -> Result<(), String> {
        image::save_buffer_with_format(
            path,
            &self.rgba,
            self.width,
            self.height,
            ColorType::Rgba8,
            ImageFormat::Png,
        )
        .map_err(|e| format!("Failed to save PNG: {e}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptureMode {
    Region,
    FullScreen,
    ActiveWindow,
}

impl CaptureMode {
    fn as_str(self) -> &'static str {
        match self {
            CaptureMode::Region => "region",
            CaptureMode::FullScreen => "fullscreen",
            CaptureMode::ActiveWindow => "window",
        }
    }

    fn from_config_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "fullscreen" | "full" | "screen" => CaptureMode::FullScreen,
            "window" | "activewindow" | "active_window" | "active" => CaptureMode::ActiveWindow,
            _ => CaptureMode::Region,
        }
    }

    fn parse_strict(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "region" => Ok(CaptureMode::Region),
            "fullscreen" | "full" => Ok(CaptureMode::FullScreen),
            "window" | "active" => Ok(CaptureMode::ActiveWindow),
            other => Err(format!(
                "Invalid capture mode '{other}'. Expected: region, fullscreen, or window."
            )),
        }
    }

    fn label(self) -> &'static str {
        match self {
            CaptureMode::Region => "Region Snip",
            CaptureMode::FullScreen => "Full Screen",
            CaptureMode::ActiveWindow => "Active Window",
        }
    }
}

// ---------------------------------------------------------------------------
// Configuration & Migration (Strictly 2 Shortcut Slots + Cache Settings)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RetentionUnit {
    Minutes,
    Hours,
    Days,
}

impl RetentionUnit {
    fn as_str(self) -> &'static str {
        match self {
            RetentionUnit::Minutes => "minutes",
            RetentionUnit::Hours => "hours",
            RetentionUnit::Days => "days",
        }
    }

    fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "minutes" | "minute" | "min" | "m" => RetentionUnit::Minutes,
            "hours" | "hour" | "hr" | "h" => RetentionUnit::Hours,
            _ => RetentionUnit::Days,
        }
    }

    fn multiplier_secs(self) -> u64 {
        match self {
            RetentionUnit::Minutes => 60,
            RetentionUnit::Hours => 3600,
            RetentionUnit::Days => 24 * 3600,
        }
    }

    fn label(self) -> &'static str {
        match self {
            RetentionUnit::Minutes => "Minutes",
            RetentionUnit::Hours => "Hours",
            RetentionUnit::Days => "Days",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CacheConfig {
    enabled: bool,
    retention_value: u64,
    retention_unit: RetentionUnit,
    max_size_mb: u64,
    max_items: usize,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            retention_value: DEFAULT_RETENTION_VALUE,
            retention_unit: DEFAULT_RETENTION_UNIT,
            max_size_mb: DEFAULT_MAX_CACHE_MB,
            max_items: DEFAULT_MAX_CACHE_ITEMS,
        }
    }
}

impl CacheConfig {
    fn clamped_retention_secs(&self) -> u64 {
        let raw = self
            .retention_value
            .saturating_mul(self.retention_unit.multiplier_secs());
        raw.clamp(MIN_RETENTION_SECS, MAX_RETENTION_SECS)
    }

    fn clamp_in_place(&mut self) {
        let clamped_secs = self.clamped_retention_secs();
        let unit_secs = self.retention_unit.multiplier_secs();
        self.retention_value = (clamped_secs / unit_secs).max(1);
        self.max_size_mb = self.max_size_mb.clamp(5, 2048);
        self.max_items = self.max_items.clamp(1, 500);
    }

    fn max_bytes(&self) -> u64 {
        self.max_size_mb.saturating_mul(1024 * 1024)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AppConfig {
    /// Slot 1 global shortcut spec — direct capture (empty string means disabled).
    slot_1: String,
    /// Slot 2 global shortcut spec — direct capture (empty string means disabled).
    slot_2: String,
    /// Slot 3 global shortcut spec — capture mode picker popup (empty string means disabled).
    slot_3: String,
    default_capture_mode: CaptureMode,
    cache: CacheConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            slot_1: DEFAULT_SLOT_1.to_owned(),
            slot_2: DEFAULT_SLOT_2.to_owned(),
            slot_3: DEFAULT_SLOT_3.to_owned(),
            default_capture_mode: CaptureMode::Region,
            cache: CacheConfig::default(),
        }
    }
}

fn atomic_write(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    let tmp_path = path.with_extension("json.tmp");
    {
        let mut file = std::fs::File::create(&tmp_path)
            .map_err(|e| format!("Failed to create temp file: {e}"))?;
        file.write_all(contents.as_bytes())
            .map_err(|e| format!("Failed to write temp file: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("Failed to sync temp file: {e}"))?;
    }
    std::fs::rename(&tmp_path, path).map_err(|e| format!("Failed to commit config file: {e}"))
}

/// Pure migration helper: strips legacy/unknown keys, fills defaults for Slot 1 and Slot 2,
/// and preserves valid user overrides. Returns `(migrated_config, did_migrate)`.
fn migrate_config_value(value: &Value) -> (AppConfig, bool) {
    let mut cfg = AppConfig::default();
    let mut migrated = false;

    let Some(obj) = value.as_object() else {
        return (cfg, true);
    };

    // Any legacy/unknown top-level key triggers migration rewrite.
    for key in obj.keys() {
        if !matches!(
            key.as_str(),
            "shortcuts" | "default_capture_mode" | "cache" | "version"
        ) {
            migrated = true;
        }
    }

    if let Some(shortcuts) = obj.get("shortcuts").and_then(|v| v.as_object()) {
        for key in shortcuts.keys() {
            if !matches!(key.as_str(), "slot_1" | "slot_2" | "slot_3") {
                migrated = true;
            }
        }
        if let Some(s1) = shortcuts.get("slot_1") {
            if s1.is_null() {
                cfg.slot_1.clear();
            } else if let Some(s) = s1.as_str() {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    cfg.slot_1.clear();
                } else if parse_hotkey(trimmed).is_ok() {
                    cfg.slot_1 = parse_hotkey(trimmed).map(|(_, c)| c).unwrap_or_default();
                } else {
                    migrated = true;
                }
            }
        } else {
            migrated = true;
        }

        if let Some(s2) = shortcuts.get("slot_2") {
            if s2.is_null() {
                cfg.slot_2.clear();
            } else if let Some(s) = s2.as_str() {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    cfg.slot_2.clear();
                } else if parse_hotkey(trimmed).is_ok() {
                    cfg.slot_2 = parse_hotkey(trimmed).map(|(_, c)| c).unwrap_or_default();
                } else {
                    migrated = true;
                }
            }
        } else {
            migrated = true;
        }

        if let Some(s3) = shortcuts.get("slot_3") {
            if s3.is_null() {
                cfg.slot_3.clear();
            } else if let Some(s) = s3.as_str() {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    cfg.slot_3.clear();
                } else if parse_hotkey(trimmed).is_ok() {
                    cfg.slot_3 = parse_hotkey(trimmed).map(|(_, c)| c).unwrap_or_default();
                } else {
                    migrated = true;
                }
            }
        } else {
            migrated = true;
        }
    } else {
        migrated = true;
    }

    if let Some(m) = obj.get("default_capture_mode").and_then(|v| v.as_str()) {
        cfg.default_capture_mode = CaptureMode::from_config_str(m);
    }

    if let Some(cache_obj) = obj.get("cache").and_then(|v| v.as_object()) {
        if let Some(enabled) = cache_obj.get("enabled").and_then(|v| v.as_bool()) {
            cfg.cache.enabled = enabled;
        }
        if let Some(unit) = cache_obj.get("retention_unit").and_then(|v| v.as_str()) {
            cfg.cache.retention_unit = RetentionUnit::from_str(unit);
        }
        if let Some(val) = cache_obj.get("retention_value").and_then(|v| v.as_u64()) {
            cfg.cache.retention_value = val;
        }
        if let Some(max_mb) = cache_obj.get("max_size_mb").and_then(|v| v.as_u64()) {
            cfg.cache.max_size_mb = max_mb;
        }
        if let Some(max_items) = cache_obj.get("max_items").and_then(|v| v.as_u64()) {
            cfg.cache.max_items = max_items as usize;
        }
        cfg.cache.clamp_in_place();
    }

    (cfg, migrated)
}

impl AppConfig {
    fn path() -> Option<PathBuf> {
        #[cfg(target_os = "linux")]
        {
            dirs::config_dir().map(|d| d.join("rusty-shot").join("config.json"))
        }
        #[cfg(windows)]
        {
            std::env::var_os("APPDATA")
                .map(|p| PathBuf::from(p).join("rusty-shot").join("config.json"))
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            None
        }
    }

    fn load() -> (Self, bool) {
        let Some(path) = Self::path() else {
            return (Self::default(), false);
        };
        let Ok(content) = std::fs::read_to_string(&path) else {
            return (Self::default(), false);
        };
        let Ok(value) = serde_json::from_str::<Value>(&content) else {
            return (Self::default(), false);
        };
        let (cfg, migrated) = migrate_config_value(&value);
        if migrated {
            let _ = cfg.save();
        }
        (cfg, migrated)
    }

    fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or_else(|| "Could not determine config directory".to_owned())?;
        let payload = json!({
            "version": APP_VERSION,
            "shortcuts": {
                "slot_1": self.slot_1,
                "slot_2": self.slot_2,
                "slot_3": self.slot_3,
            },
            "default_capture_mode": self.default_capture_mode.as_str(),
            "cache": {
                "enabled": self.cache.enabled,
                "retention_value": self.cache.retention_value,
                "retention_unit": self.cache.retention_unit.as_str(),
                "max_size_mb": self.cache.max_size_mb,
                "max_items": self.cache.max_items,
            }
        });
        let text = serde_json::to_string_pretty(&payload)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        atomic_write(&path, &text)
    }
}

// ---------------------------------------------------------------------------
// Global Hotkey Parsing, Formatting & Status Classification
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum SlotStatus {
    Active,
    Conflict(String),
    Unavailable(String),
    Disabled,
    Invalid(String),
}

impl SlotStatus {
    fn badge_label(&self) -> &'static str {
        match self {
            SlotStatus::Active => "Active",
            SlotStatus::Conflict(_) => "Conflict",
            SlotStatus::Unavailable(_) => "Unavailable",
            SlotStatus::Disabled => "Disabled",
            SlotStatus::Invalid(_) => "Invalid",
        }
    }

    fn color(&self) -> Color32 {
        match self {
            SlotStatus::Active => STATUS_OK,
            SlotStatus::Conflict(_) => STATUS_WARN,
            SlotStatus::Unavailable(_) => STATUS_ERR,
            SlotStatus::Disabled => TEXT_MUTED,
            SlotStatus::Invalid(_) => STATUS_ERR,
        }
    }
}

fn is_wayland_session() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|v| v.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn classify_hotkey_error(err: &str) -> SlotStatus {
    let lower = err.to_ascii_lowercase();
    if lower.contains("already")
        || lower.contains("registered")
        || lower.contains("grab")
        || lower.contains("in use")
        || lower.contains("busy")
        || lower.contains("conflict")
    {
        SlotStatus::Conflict(err.to_owned())
    } else if lower.contains("wayland")
        || lower.contains("unavailable")
        || lower.contains("unsupported")
        || lower.contains("cannot connect")
    {
        SlotStatus::Unavailable(err.to_owned())
    } else {
        SlotStatus::Conflict(err.to_owned())
    }
}

/// Strictly allows ONLY the three supported shortcuts:
/// - `Alt+Shift+S` (direct capture)
/// - `PrtScr` (direct capture)
/// - `Ctrl+Alt+P` (capture mode picker popup)
fn parse_hotkey(spec: &str) -> Result<(HotKey, String), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Shortcut cannot be empty.".to_owned());
    }

    let mut mods = Modifiers::empty();
    let mut main_key: Option<&'static str> = None;

    for raw in trimmed.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "alt" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "s" => {
                if main_key.is_some() {
                    return Err(
                        "Only Alt + Shift + S, PrtScr, and Ctrl + Alt + P are supported."
                            .to_owned(),
                    );
                }
                main_key = Some("S");
            }
            "p" => {
                if main_key.is_some() {
                    return Err(
                        "Only Alt + Shift + S, PrtScr, and Ctrl + Alt + P are supported."
                            .to_owned(),
                    );
                }
                main_key = Some("P");
            }
            "prtscr" | "printscreen" | "prtsc" | "prtscn" | "print" | "snapshot" => {
                if main_key.is_some() {
                    return Err(
                        "Only Alt + Shift + S, PrtScr, and Ctrl + Alt + P are supported."
                            .to_owned(),
                    );
                }
                main_key = Some("PrtScr");
            }
            other => {
                return Err(format!(
                    "Unsupported key '{other}'. Only Alt + Shift + S, PrtScr, and Ctrl + Alt + P are supported."
                ));
            }
        }
    }

    match (mods, main_key) {
        (m, Some("S")) if m == (Modifiers::ALT | Modifiers::SHIFT) => Ok((
            HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyS),
            DEFAULT_SLOT_1.to_owned(),
        )),
        (m, Some("PrtScr")) if m.is_empty() => Ok((
            HotKey::new(None, Code::PrintScreen),
            DEFAULT_SLOT_2.to_owned(),
        )),
        (m, Some("P")) if m == (Modifiers::CONTROL | Modifiers::ALT) => Ok((
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyP),
            DEFAULT_SLOT_3.to_owned(),
        )),
        _ => Err("Only Alt + Shift + S, PrtScr, and Ctrl + Alt + P are supported.".to_owned()),
    }
}

/// Formats a canonical shortcut spec for friendly UI display.
fn display_shortcut(spec: &str) -> String {
    match spec.trim() {
        "" => "Disabled".to_owned(),
        DEFAULT_SLOT_1 => "Alt + Shift + S".to_owned(),
        DEFAULT_SLOT_2 => "PrtScr".to_owned(),
        DEFAULT_SLOT_3 => "Ctrl + Alt + P".to_owned(),
        _ => "Disabled".to_owned(),
    }
}

struct ShortcutSlot {
    default_spec: &'static str,
    spec: String,
    hotkey: Option<HotKey>,
    status: SlotStatus,
}

impl ShortcutSlot {
    fn new(default_spec: &'static str, initial_spec: String) -> Self {
        Self {
            default_spec,
            spec: initial_spec,
            hotkey: None,
            status: SlotStatus::Disabled,
        }
    }

    fn display_label(&self) -> String {
        display_shortcut(&self.spec)
    }
}

// ---------------------------------------------------------------------------
// Rolling Screenshot Cache / History (Separate from Config)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct CacheEntry {
    id: u64,
    timestamp_secs: u64,
    mode: String,
    width: u32,
    height: u32,
    byte_size: u64,
    filename: String,
}

#[derive(Debug, Default, Clone)]
struct CacheIndex {
    entries: Vec<CacheEntry>,
}

impl CacheIndex {
    fn total_bytes(&self) -> u64 {
        self.entries.iter().map(|e| e.byte_size).sum()
    }

    fn to_json_value(&self) -> Value {
        let items: Vec<Value> = self
            .entries
            .iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "timestamp_secs": e.timestamp_secs,
                    "mode": e.mode,
                    "width": e.width,
                    "height": e.height,
                    "byte_size": e.byte_size,
                    "filename": e.filename,
                })
            })
            .collect();
        json!({
            "version": APP_VERSION,
            "entries": items,
        })
    }

    fn from_json_value(value: &Value) -> Self {
        let mut entries = Vec::new();
        if let Some(arr) = value.get("entries").and_then(|v| v.as_array()) {
            for item in arr {
                let Some(obj) = item.as_object() else {
                    continue;
                };
                let (Some(id), Some(ts), Some(mode), Some(w), Some(h), Some(bytes), Some(fname)) = (
                    obj.get("id").and_then(|v| v.as_u64()),
                    obj.get("timestamp_secs").and_then(|v| v.as_u64()),
                    obj.get("mode").and_then(|v| v.as_str()),
                    obj.get("width").and_then(|v| v.as_u64()),
                    obj.get("height").and_then(|v| v.as_u64()),
                    obj.get("byte_size").and_then(|v| v.as_u64()),
                    obj.get("filename").and_then(|v| v.as_str()),
                ) else {
                    continue;
                };
                entries.push(CacheEntry {
                    id,
                    timestamp_secs: ts,
                    mode: mode.to_owned(),
                    width: w as u32,
                    height: h as u32,
                    byte_size: bytes,
                    filename: fname.to_owned(),
                });
            }
        }
        Self { entries }
    }
}

/// Pure pruning logic: removes entries older than `retention_secs`, then evicts oldest
/// entries until both `max_items` and `max_bytes` caps are satisfied.
/// Returns the filenames of evicted entries (so callers can unlink them from disk).
fn prune_cache_entries(
    entries: &mut Vec<CacheEntry>,
    now_secs: u64,
    retention_secs: u64,
    max_bytes: u64,
    max_items: usize,
) -> Vec<String> {
    let mut removed = Vec::new();

    // 1. TTL expiration
    let mut i = 0;
    while i < entries.len() {
        let age = now_secs.saturating_sub(entries[i].timestamp_secs);
        if age > retention_secs {
            removed.push(entries.remove(i).filename);
        } else {
            i += 1;
        }
    }

    // 2. Sort oldest-first for deterministic eviction
    entries.sort_by_key(|e| (e.timestamp_secs, e.id));

    // 3. Enforce max item count
    while entries.len() > max_items {
        removed.push(entries.remove(0).filename);
    }

    // 4. Enforce max total size
    let mut total: u64 = entries.iter().map(|e| e.byte_size).sum();
    while total > max_bytes && !entries.is_empty() {
        let oldest = entries.remove(0);
        total = total.saturating_sub(oldest.byte_size);
        removed.push(oldest.filename);
    }

    removed
}

fn cache_history_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        dirs::cache_dir().map(|d| d.join("rusty-shot").join("history"))
    }
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(|p| PathBuf::from(p).join("rusty-shot").join("history"))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

fn cache_index_path(dir: &Path) -> PathBuf {
    dir.join("index.json")
}

fn load_cache_index(dir: &Path) -> CacheIndex {
    let path = cache_index_path(dir);
    let Ok(content) = std::fs::read_to_string(path) else {
        return CacheIndex::default();
    };
    let Ok(value) = serde_json::from_str::<Value>(&content) else {
        return CacheIndex::default();
    };
    CacheIndex::from_json_value(&value)
}

fn save_cache_index(dir: &Path, index: &CacheIndex) -> Result<(), String> {
    let path = cache_index_path(dir);
    let text = serde_json::to_string_pretty(&index.to_json_value())
        .map_err(|e| format!("Failed to serialize cache index: {e}"))?;
    atomic_write(&path, &text)
}

fn prune_cache_on_disk(cfg: &CacheConfig) -> CacheIndex {
    let Some(dir) = cache_history_dir() else {
        return CacheIndex::default();
    };
    let mut index = load_cache_index(&dir);
    if index.entries.is_empty() {
        return index;
    }

    // Remove entries whose backing file vanished
    index.entries.retain(|e| dir.join(&e.filename).exists());

    let removed = prune_cache_entries(
        &mut index.entries,
        unix_now_secs(),
        cfg.clamped_retention_secs(),
        cfg.max_bytes(),
        cfg.max_items,
    );

    for filename in removed {
        let _ = std::fs::remove_file(dir.join(filename));
    }

    let _ = save_cache_index(&dir, &index);
    index
}

fn write_capture_to_cache(
    img: &CapturedImage,
    mode: CaptureMode,
    cfg: &CacheConfig,
) -> Result<CacheIndex, String> {
    let dir = cache_history_dir()
        .ok_or_else(|| "Could not determine OS cache directory".to_owned())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create cache dir: {e}"))?;

    let mut index = load_cache_index(&dir);
    let now = unix_now_secs();
    let next_id = index
        .entries
        .iter()
        .map(|e| e.id)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let filename = format!("shot-{now}-{next_id}.png");
    let full_path = dir.join(&filename);

    img.save_png(&full_path)?;
    let byte_size = std::fs::metadata(&full_path).map(|m| m.len()).unwrap_or(0);

    index.entries.push(CacheEntry {
        id: next_id,
        timestamp_secs: now,
        mode: mode.as_str().to_owned(),
        width: img.width,
        height: img.height,
        byte_size,
        filename,
    });

    let removed = prune_cache_entries(
        &mut index.entries,
        now,
        cfg.clamped_retention_secs(),
        cfg.max_bytes(),
        cfg.max_items,
    );
    for old_file in removed {
        let _ = std::fs::remove_file(dir.join(old_file));
    }

    save_cache_index(&dir, &index)?;
    Ok(index)
}

fn clear_cache_on_disk() -> Result<CacheIndex, String> {
    let Some(dir) = cache_history_dir() else {
        return Ok(CacheIndex::default());
    };
    let index = load_cache_index(&dir);
    for entry in &index.entries {
        let _ = std::fs::remove_file(dir.join(&entry.filename));
    }
    let empty = CacheIndex::default();
    save_cache_index(&dir, &empty)?;
    Ok(empty)
}

fn delete_cache_entry_on_disk(id: u64) -> Result<CacheIndex, String> {
    let Some(dir) = cache_history_dir() else {
        return Ok(CacheIndex::default());
    };
    let mut index = load_cache_index(&dir);
    if let Some(pos) = index.entries.iter().position(|e| e.id == id) {
        let entry = index.entries.remove(pos);
        let _ = std::fs::remove_file(dir.join(entry.filename));
        save_cache_index(&dir, &index)?;
    }
    Ok(index)
}

fn format_relative_age(ts_secs: u64, now_secs: u64) -> String {
    let delta = now_secs.saturating_sub(ts_secs);
    if delta < 60 {
        format!("{delta}s ago")
    } else if delta < 3600 {
        format!("{}m ago", delta / 60)
    } else if delta < 86400 {
        format!("{}h ago", delta / 3600)
    } else {
        format!("{}d ago", delta / 86400)
    }
}

fn format_mb(bytes: u64) -> String {
    format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn load_thumbnail_color_image(path: &Path) -> Option<ColorImage> {
    let bytes = std::fs::read(path).ok()?;
    let dyn_img = image::load_from_memory_with_format(&bytes, ImageFormat::Png).ok()?;
    let (w, h) = (dyn_img.width(), dyn_img.height());
    let thumb = if w > THUMBNAIL_MAX_WIDTH {
        let new_h = ((h as f64 * THUMBNAIL_MAX_WIDTH as f64) / w as f64)
            .round()
            .max(1.0) as u32;
        dyn_img.resize(THUMBNAIL_MAX_WIDTH, new_h, FilterType::Triangle)
    } else {
        dyn_img
    };
    let rgba = thumb.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

fn load_full_capture_from_disk(path: &Path) -> Result<CapturedImage, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Failed to read cached image: {e}"))?;
    let dyn_img = image::load_from_memory_with_format(&bytes, ImageFormat::Png)
        .map_err(|e| format!("Failed to decode cached PNG: {e}"))?;
    Ok(CapturedImage::from_rgba_image(dyn_img.to_rgba8()))
}

fn open_folder_in_file_manager(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

// ---------------------------------------------------------------------------
// Autostart
// ---------------------------------------------------------------------------

mod autostart {
    #[cfg(target_os = "linux")]
    use std::fs;
    #[cfg(target_os = "linux")]
    use std::path::PathBuf;

    #[cfg(windows)]
    const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    #[cfg(windows)]
    const VALUE_NAME: &str = "Rusty Shot";

    #[cfg(target_os = "linux")]
    fn desktop_file_path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("autostart").join("rusty-shot.desktop"))
    }

    pub fn is_enabled() -> bool {
        #[cfg(windows)]
        {
            use winreg::enums::HKEY_CURRENT_USER;
            use winreg::RegKey;
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            if let Ok(key) = hkcu.open_subkey(RUN_SUBKEY) {
                return key.get_value::<String, _>(VALUE_NAME).is_ok();
            }
            false
        }

        #[cfg(target_os = "linux")]
        {
            desktop_file_path().is_some_and(|p| p.exists())
        }

        #[cfg(not(any(windows, target_os = "linux")))]
        {
            false
        }
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        #[cfg(windows)]
        {
            use winreg::enums::HKEY_CURRENT_USER;
            use winreg::RegKey;
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let (key, _) = hkcu
                .create_subkey(RUN_SUBKEY)
                .map_err(|e| format!("Registry error: {e}"))?;
            if enabled {
                let exe =
                    std::env::current_exe().map_err(|e| format!("Cannot resolve exe path: {e}"))?;
                let quoted = format!("\"{}\"", exe.display());
                key.set_value(VALUE_NAME, &quoted)
                    .map_err(|e| format!("Failed to write Run key: {e}"))?;
            } else {
                match key.delete_value(VALUE_NAME) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("Failed to delete Run key: {e}")),
                }
            }
            Ok(())
        }

        #[cfg(target_os = "linux")]
        {
            let path = desktop_file_path()
                .ok_or_else(|| "Could not determine ~/.config/autostart directory".to_owned())?;
            if enabled {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create autostart dir: {e}"))?;
                }
                let exe =
                    std::env::current_exe().map_err(|e| format!("Cannot resolve exe path: {e}"))?;
                let exec_line = if exe.to_string_lossy().contains(' ') {
                    format!("\"{}\"", exe.display())
                } else {
                    exe.display().to_string()
                };
                let contents = format!(
                    "[Desktop Entry]\n\
                     Type=Application\n\
                     Name=Rusty Shot\n\
                     Comment=Lightweight Windows 10-styled screenshot tool\n\
                     Exec={exec_line}\n\
                     Icon=rusty-shot\n\
                     Terminal=false\n\
                     X-GNOME-Autostart-enabled=true\n\
                     Categories=Utility;Graphics;\n"
                );
                fs::write(&path, contents)
                    .map_err(|e| format!("Failed to write autostart entry: {e}"))?;
            } else if path.exists() {
                fs::remove_file(&path)
                    .map_err(|e| format!("Failed to remove autostart entry: {e}"))?;
            }
            Ok(())
        }

        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = enabled;
            Err("Auto-start is only supported on Windows and Linux".to_owned())
        }
    }
}

// ---------------------------------------------------------------------------
// Theme & UI Widgets
// ---------------------------------------------------------------------------

/// Linux system-level shortcut integration: binds enabled Rusty Shot shortcuts
/// directly in the desktop environment (Cinnamon/Linux Mint, GNOME, MATE) and
/// clears the conflicting OS screenshot binding for PrintScreen so Rusty Shot
/// overrides every other app unless disabled in Settings.
#[cfg(target_os = "linux")]
mod system_shortcuts {
    use std::process::Command;

    fn run_gsettings(args: &[&str]) -> bool {
        Command::new("gsettings")
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    fn current_desktop_lower() -> String {
        std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_ascii_lowercase()
    }

    fn gsettings_binding(spec: &str) -> Option<&'static str> {
        match spec {
            "Alt+Shift+S" => Some("<Alt><Shift>s"),
            "PrtScr" => Some("Print"),
            "Ctrl+Alt+P" => Some("<Primary><Alt>p"),
            _ => None,
        }
    }

    fn custom_key_path(slot_idx: usize) -> (&'static str, String, String) {
        let desktop = current_desktop_lower();
        if desktop.contains("cinnamon") || desktop.contains("mint") {
            let list_schema = "org.cinnamon.desktop.keybindings";
            let id = format!("rusty-shot-slot{}", slot_idx + 1);
            let rel_path = format!(
                "org.cinnamon.desktop.keybindings.custom-keybinding:/org/cinnamon/desktop/keybindings/custom-keybindings/{id}/"
            );
            (list_schema, id, rel_path)
        } else {
            let list_schema = "org.gnome.settings-daemon.plugins.media-keys";
            let id = format!("rusty-shot-slot{}", slot_idx + 1);
            let rel_path = format!(
                "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/{id}/"
            );
            (list_schema, id, rel_path)
        }
    }

    fn exe_command(slot_idx: usize) -> String {
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "rusty-shot".to_owned());
        let flag = if slot_idx == 2 {
            "--picker"
        } else {
            "--capture"
        };
        if exe.contains(' ') {
            format!("\"{exe}\" {flag}")
        } else {
            format!("{exe} {flag}")
        }
    }

    /// Reads the gsettings array output and returns a modified array string with `item` added or removed.
    fn update_custom_list(schema: &str, key: &str, item: &str, add: bool) -> bool {
        let Ok(out) = Command::new("gsettings").args(["get", schema, key]).output() else {
            return false;
        };
        if !out.status.success() {
            return false;
        }
        let raw = String::from_utf8_lossy(&out.stdout);
        let mut items: Vec<String> = raw
            .trim()
            .trim_start_matches("@as ")
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|s| s.trim().trim_matches('\'').to_owned())
            .filter(|s| !s.is_empty())
            .collect();

        if add {
            if !items.iter().any(|x| x == item) {
                items.push(item.to_owned());
            }
        } else {
            items.retain(|x| x != item);
        }

        let formatted = if items.is_empty() {
            "@as []".to_owned()
        } else {
            let inner = items
                .iter()
                .map(|s| format!("'{s}'"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("[{inner}]")
        };
        run_gsettings(&["set", schema, key, &formatted])
    }

    pub fn sync_slot(slot_idx: usize, spec: &str, enabled: bool) -> bool {
        let desktop = current_desktop_lower();
        let (list_schema, id, rel_path) = custom_key_path(slot_idx);
        let is_cinnamon = desktop.contains("cinnamon") || desktop.contains("mint");

        let list_entry = if is_cinnamon {
            id.clone()
        } else {
            format!("/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/{id}/")
        };
        let list_key = if is_cinnamon {
            "custom-list"
        } else {
            "custom-keybindings"
        };

        if enabled {
            let Some(binding) = gsettings_binding(spec) else {
                return false;
            };
            // Clear conflicting OS PrintScreen screenshot binding so Rusty Shot takes priority.
            if spec == "PrtScr" {
                if is_cinnamon {
                    let _ = run_gsettings(&[
                        "set",
                        "org.cinnamon.desktop.keybindings.media-keys",
                        "screenshot",
                        "[]",
                    ]);
                } else {
                    let _ = run_gsettings(&[
                        "set",
                        "org.gnome.shell.keybindings",
                        "show-screenshot-ui",
                        "[]",
                    ]);
                }
            }
            let cmd = exe_command(slot_idx);
            let name = format!("Rusty Shot (Slot {})", slot_idx + 1);
            let bind_val = format!("['{binding}']");
            let ok_list = update_custom_list(list_schema, list_key, &list_entry, true);
            let ok_name = run_gsettings(&["set", &rel_path, "name", &name]);
            let ok_cmd = run_gsettings(&["set", &rel_path, "command", &cmd]);
            let ok_bind = run_gsettings(&["set", &rel_path, "binding", &bind_val]);
            ok_list && ok_name && ok_cmd && ok_bind
        } else {
            let _ = update_custom_list(list_schema, list_key, &list_entry, false);
            let _ = run_gsettings(&["set", &rel_path, "binding", "[]"]);
            if slot_idx == 1 && is_cinnamon {
                let _ = run_gsettings(&[
                    "reset",
                    "org.cinnamon.desktop.keybindings.media-keys",
                    "screenshot",
                ]);
            }
            true
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod system_shortcuts {
    pub fn sync_slot(_slot_idx: usize, _spec: &str, _enabled: bool) -> bool {
        false
    }
}

fn send_desktop_notification(title: &str, body: &str) {
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("notify-send")
            .args(["-a", "Rusty Shot", "-t", "2500", title, body])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (title, body);
    }
}

fn load_app_icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory_with_format(ICON_PNG_BYTES, ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((rgba.into_raw(), w, h))
}

fn apply_win10_dark_theme(ctx: &Context) {
    let mut visuals = Visuals::dark();
    visuals.window_fill = BG_ELEVATED;
    visuals.panel_fill = BG_DARK;
    visuals.faint_bg_color = BG_CONTROL;
    visuals.extreme_bg_color = BG_CANVAS;
    visuals.window_stroke = Stroke::new(1.0, BORDER_COLOR);
    visuals.window_corner_radius = CornerRadius::same(2);
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.hyperlink_color = STATUS_INFO;

    visuals.widgets.noninteractive.bg_fill = BG_DARK;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_COLOR);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_SECONDARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(2);

    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.weak_bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_COLOR);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(2);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x3D, 0x3D, 0x3D);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x3D, 0x3D, 0x3D);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(2);

    visuals.widgets.active.bg_fill = ACCENT_ACTIVE;
    visuals.widgets.active.weak_bg_fill = ACCENT_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT_HOVER);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(2);

    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);

    ctx.set_visuals(visuals);
}

fn accent_button(ui: &mut Ui, label: &str) -> egui::Response {
    let desired = Vec2::new(
        ui.fonts_mut(|f| {
            f.layout_no_wrap(label.to_owned(), FontId::proportional(13.5), Color32::WHITE)
                .size()
                .x
        }) + 22.0,
        30.0,
    );
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let bg = if response.is_pointer_button_down_on() {
        ACCENT_ACTIVE
    } else if response.hovered() {
        ACCENT_HOVER
    } else {
        ACCENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(2), bg);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.5),
        Color32::WHITE,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn toolbar_button(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    let desired = Vec2::new(
        ui.fonts_mut(|f| {
            f.layout_no_wrap(label.to_owned(), FontId::proportional(13.0), TEXT_PRIMARY)
                .size()
                .x
        }) + 18.0,
        30.0,
    );
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(desired, sense);
    let (bg, border, fg) = if !enabled {
        (BG_ELEVATED, Color32::from_rgb(0x2F, 0x2F, 0x2F), TEXT_MUTED)
    } else if response.is_pointer_button_down_on() {
        (Color32::from_rgb(0x45, 0x45, 0x45), ACCENT, Color32::WHITE)
    } else if response.hovered() {
        (
            Color32::from_rgb(0x3A, 0x3A, 0x3A),
            Color32::from_rgb(0x55, 0x55, 0x55),
            Color32::WHITE,
        )
    } else {
        (BG_CONTROL, BORDER_COLOR, TEXT_PRIMARY)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(2), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        fg,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Renders a crisp vector Palestine flag using egui Painter.
fn draw_palestine_flag(ui: &mut Ui, width: f32) {
    let height = width * 2.0 / 3.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let p = ui.painter();
    let stripe_h = height / 3.0;
    let black = Color32::from_rgb(0x11, 0x11, 0x11);
    let white = Color32::WHITE;
    let green = Color32::from_rgb(0x00, 0x7A, 0x3D);
    let red = Color32::from_rgb(0xCE, 0x11, 0x26);

    p.rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + stripe_h)),
        CornerRadius::ZERO,
        black,
    );
    p.rect_filled(
        Rect::from_min_max(
            Pos2::new(rect.min.x, rect.min.y + stripe_h),
            Pos2::new(rect.max.x, rect.min.y + stripe_h * 2.0),
        ),
        CornerRadius::ZERO,
        white,
    );
    p.rect_filled(
        Rect::from_min_max(Pos2::new(rect.min.x, rect.min.y + stripe_h * 2.0), rect.max),
        CornerRadius::ZERO,
        green,
    );
    p.add(egui::Shape::convex_polygon(
        vec![
            rect.left_top(),
            rect.left_bottom(),
            Pos2::new(rect.min.x + width * 0.42, rect.center().y),
        ],
        red,
        Stroke::NONE,
    ));
    p.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(0.5, BORDER_COLOR),
        StrokeKind::Outside,
    );
}

/// Renders a crisp vector Pakistan flag so it looks great everywhere without emoji font dependencies.
fn draw_pakistan_flag(ui: &mut Ui, width: f32) {
    let height = width * 2.0 / 3.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let p = ui.painter();
    let white_w = width * 0.25;
    let green = Color32::from_rgb(0x01, 0x41, 0x1C);
    let white = Color32::WHITE;

    // White hoist stripe + dark green field
    p.rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(rect.min.x + white_w, rect.max.y)),
        CornerRadius::ZERO,
        white,
    );
    p.rect_filled(
        Rect::from_min_max(Pos2::new(rect.min.x + white_w, rect.min.y), rect.max),
        CornerRadius::ZERO,
        green,
    );
    // Crescent (outer white circle + offset inner green circle)
    let cx = rect.min.x + white_w + (width - white_w) * 0.5;
    let cy = rect.center().y;
    let r = height * 0.28;
    p.circle_filled(Pos2::new(cx, cy), r, white);
    p.circle_filled(Pos2::new(cx + r * 0.28, cy - r * 0.16), r * 0.85, green);
    // Small star dot
    p.circle_filled(Pos2::new(cx + r * 0.58, cy - r * 0.42), r * 0.22, white);
    p.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(0.5, BORDER_COLOR),
        StrokeKind::Outside,
    );
}

// ---------------------------------------------------------------------------
// System Tray & Capture Helpers
// ---------------------------------------------------------------------------

struct TrayBundle {
    tray: TrayIcon,
    id_new_capture: MenuId,
    id_picker: MenuId,
    id_show: MenuId,
    id_history: MenuId,
    id_autostart: MenuId,
    id_exit: MenuId,
    autostart_item: CheckMenuItem,
}

fn setup_tray(autostart_checked: bool, tooltip: &str) -> Result<TrayBundle, String> {
    #[cfg(target_os = "linux")]
    {
        gtk::init().map_err(|e| format!("Failed to initialize GTK for tray icon: {e}"))?;
    }

    let (rgba, w, h) =
        load_app_icon_rgba().ok_or_else(|| "Failed to decode embedded icon.png".to_owned())?;
    let icon =
        tray_icon::Icon::from_rgba(rgba, w, h).map_err(|e| format!("Invalid tray icon: {e}"))?;

    let menu = Menu::new();
    let show_item = MenuItem::new("Show Rusty Shot", true, None);
    let new_capture = MenuItem::new("New Capture", true, None);
    let picker_item = MenuItem::new("Capture Mode Picker...", true, None);
    let history_item = MenuItem::new("Capture History", true, None);
    let autostart_item = CheckMenuItem::new("Start on Login", true, autostart_checked, None);
    let sep = PredefinedMenuItem::separator();
    let exit_item = MenuItem::new("Exit", true, None);

    menu.append(&show_item)
        .map_err(|e| format!("Tray menu error: {e}"))?;
    menu.append(&new_capture)
        .map_err(|e| format!("Tray menu error: {e}"))?;
    menu.append(&picker_item)
        .map_err(|e| format!("Tray menu error: {e}"))?;
    menu.append(&history_item)
        .map_err(|e| format!("Tray menu error: {e}"))?;
    menu.append(&autostart_item)
        .map_err(|e| format!("Tray menu error: {e}"))?;
    menu.append(&sep)
        .map_err(|e| format!("Tray menu error: {e}"))?;
    menu.append(&exit_item)
        .map_err(|e| format!("Tray menu error: {e}"))?;

    let id_new_capture = new_capture.id().clone();
    let id_picker = picker_item.id().clone();
    let id_show = show_item.id().clone();
    let id_history = history_item.id().clone();
    let id_autostart = autostart_item.id().clone();
    let id_exit = exit_item.id().clone();

    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip(tooltip)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| format!("Failed to create tray icon: {e}"))?;

    Ok(TrayBundle {
        tray,
        id_new_capture,
        id_picker,
        id_show,
        id_history,
        id_autostart,
        id_exit,
        autostart_item,
    })
}

fn capture_primary_screen() -> Result<CapturedImage, String> {
    let monitors = Monitor::all().map_err(|e| format!("Failed to enumerate monitors: {e}"))?;
    if monitors.is_empty() {
        return Err("No monitors detected.".to_owned());
    }
    let target = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .unwrap_or(&monitors[0]);
    let img = target
        .capture_image()
        .map_err(|e| format!("Screen capture failed: {e}"))?;
    Ok(CapturedImage::from_rgba_image(img))
}

#[cfg(target_os = "linux")]
fn copy_png_via_linux_cli(img: &CapturedImage) -> bool {
    use std::io::Cursor;
    use std::process::{Command, Stdio};

    let mut png_bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(Cursor::new(&mut png_bytes));
    if image::ImageEncoder::write_image(
        encoder,
        &img.rgba,
        img.width,
        img.height,
        ColorType::Rgba8.into(),
    )
    .is_err()
    {
        return false;
    }

    let candidates: &[(&str, &[&str])] = if is_wayland_session() {
        &[
            ("wl-copy", &["--type", "image/png"]),
            ("xclip", &["-selection", "clipboard", "-t", "image/png"]),
        ]
    } else {
        &[
            ("xclip", &["-selection", "clipboard", "-t", "image/png"]),
            ("wl-copy", &["--type", "image/png"]),
        ]
    };

    for (bin, args) in candidates {
        let Ok(mut child) = Command::new(bin)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            if stdin.write_all(&png_bytes).is_ok() {
                drop(stdin);
                if child.wait().map(|s| s.success()).unwrap_or(false) {
                    return true;
                }
            }
        }
    }
    false
}

/// Captures the currently focused window, falling back to Full Screen with a status note
/// if window metadata is unavailable on the current compositor.
fn capture_active_window_or_fallback() -> Result<(CapturedImage, Option<String>), String> {
    if let Ok(windows) = CaptureWindow::all() {
        if let Some(focused) = windows
            .into_iter()
            .find(|w| w.is_focused().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
        {
            if let Ok(img) = focused.capture_image() {
                return Ok((CapturedImage::from_rgba_image(img), None));
            }
        }
    }
    let fallback = capture_primary_screen()?;
    Ok((
        fallback,
        Some("Active window unavailable on this compositor — captured Full Screen instead.".to_owned()),
    ))
}

fn suggested_filename() -> String {
    format!("rusty-shot-{}.png", unix_now_secs())
}

fn parse_version_tuple(tag: &str) -> Vec<u64> {
    tag.trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .split('.')
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

fn is_newer_version(latest: &str, current: &str) -> bool {
    let a = parse_version_tuple(latest);
    let b = parse_version_tuple(current);
    let len = a.len().max(b.len());
    for i in 0..len {
        let av = *a.get(i).unwrap_or(&0);
        let bv = *b.get(i).unwrap_or(&0);
        if av != bv {
            return av > bv;
        }
    }
    false
}

fn spawn_update_check(ctx: Context) -> Receiver<UpdateMessage> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| -> Result<UpdateMessage, String> {
            let body = ureq::get(GITHUB_RELEASES_API)
                .header("Accept", "application/vnd.github+json")
                .header("User-Agent", &format!("Rusty-Shot/{APP_VERSION}"))
                .call()
                .map_err(|e| format!("Network error: {e}"))?
                .body_mut()
                .read_to_string()
                .map_err(|e| format!("Failed to read response: {e}"))?;

            let json: Value =
                serde_json::from_str(&body).map_err(|e| format!("Invalid JSON response: {e}"))?;
            let tag = json
                .get("tag_name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "No release tag found.".to_owned())?;
            let html_url = json
                .get("html_url")
                .and_then(|v| v.as_str())
                .unwrap_or("https://github.com/Ahmad-Ali-AK/Rusty-Shot/releases")
                .to_owned();

            if is_newer_version(tag, APP_VERSION) {
                Ok(UpdateMessage::Available {
                    latest: tag.to_owned(),
                    url: html_url,
                })
            } else {
                Ok(UpdateMessage::UpToDate {
                    version: tag.to_owned(),
                })
            }
        })();

        let _ = tx.send(result.unwrap_or_else(UpdateMessage::Error));
        ctx.request_repaint();
    });
    rx
}

// ---------------------------------------------------------------------------
// Application State & Background Events
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusLevel {
    Info,
    Success,
    Error,
}

struct PendingCapture {
    mode: CaptureMode,
    execute_at: Instant,
    restore_on_cancel: bool,
    silent: bool,
}

enum UpdateState {
    Idle,
    Checking,
    UpToDate { version: String },
    Available { latest: String, url: String },
    Error(String),
}

enum UpdateMessage {
    UpToDate { version: String },
    Available { latest: String, url: String },
    Error(String),
}

struct BackgroundResult {
    cache_index: Option<CacheIndex>,
    error: Option<String>,
}

struct Toast {
    text: String,
    level: StatusLevel,
    expires_at: Instant,
}

struct RustyShotApp {
    // Config & rolling cache
    config: AppConfig,
    cache_index: CacheIndex,
    last_cache_prune: Instant,
    history_thumbs: Vec<(u64, TextureHandle)>,
    cache_result_rx: Option<Receiver<BackgroundResult>>,

    // Kept alive so Linux X11 clipboard ownership persists across captures
    clipboard: Option<Clipboard>,

    // Capture & preview state (dropped on hide to tray to save RAM)
    current_capture: Option<CapturedImage>,
    preview_texture: Option<TextureHandle>,
    app_icon_texture: Option<TextureHandle>,

    // Region snip overlay state (dropped on close/cancel)
    overlay_active: bool,
    overlay_capture: Option<CapturedImage>,
    overlay_texture: Option<TextureHandle>,
    overlay_restore_on_cancel: bool,
    drag_start: Option<Pos2>,
    drag_current: Option<Pos2>,

    // Pending capture timer
    pending_capture: Option<PendingCapture>,

    // Window / tray / IPC state
    hidden_to_tray: bool,
    quitting: bool,
    tray: Option<TrayBundle>,
    ipc_rx: Receiver<IpcCommand>,

    // Strictly 3 global shortcut slots (Slots 1 & 2: direct capture, Slot 3: mode picker popup)
    hotkey_manager: Option<GlobalHotKeyManager>,
    slots: [ShortcutSlot; 3],

    // Synced auto-start setting
    autostart_enabled: bool,

    // Dialogs & transient toast
    show_picker: bool,
    picker_from_shortcut: bool,
    show_settings: bool,
    show_history: bool,
    show_about: bool,
    toast: Option<Toast>,

    // Update checker
    update_state: UpdateState,
    update_rx: Option<Receiver<UpdateMessage>>,

    // Status bar
    status_text: String,
    status_level: StatusLevel,
}

impl RustyShotApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        startup_capture: Option<CaptureMode>,
        startup_picker: bool,
    ) -> Self {
        apply_win10_dark_theme(&cc.egui_ctx);

        let (config, migrated) = AppConfig::load();
        let autostart_enabled = autostart::is_enabled();

        let slot_1 = ShortcutSlot::new(DEFAULT_SLOT_1, config.slot_1.clone());
        let slot_2 = ShortcutSlot::new(DEFAULT_SLOT_2, config.slot_2.clone());
        let slot_3 = ShortcutSlot::new(DEFAULT_SLOT_3, config.slot_3.clone());

        let initial_tooltip = format!(
            "{APP_NAME} v{APP_VERSION} ({} / {} / {})",
            display_shortcut(&config.slot_1),
            display_shortcut(&config.slot_2),
            display_shortcut(&config.slot_3)
        );

        let tray = match setup_tray(autostart_enabled, &initial_tooltip) {
            Ok(t) => Some(t),
            Err(e) => {
                eprintln!("[Rusty Shot] Tray icon unavailable: {e}");
                None
            }
        };

        let (ipc_tx, ipc_rx) = mpsc::channel();
        let wake_ctx = cc.egui_ctx.clone();
        ipc::start_listener(
            ipc_tx,
            Box::new(move || {
                wake_ctx.request_repaint();
            }),
        );

        // Blocking forwarder threads wake the UI immediately on tray/hotkey events
        // even when the main window is hidden (0% CPU while idle).
        let hk_wake_ctx = cc.egui_ctx.clone();
        let tray_wake_ctx = cc.egui_ctx.clone();
        let menu_wake_ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            let rx = GlobalHotKeyEvent::receiver();
            while rx.recv().is_ok() {
                hk_wake_ctx.request_repaint();
            }
        });
        std::thread::spawn(move || {
            let rx = TrayIconEvent::receiver();
            while rx.recv().is_ok() {
                tray_wake_ctx.request_repaint();
            }
        });
        std::thread::spawn(move || {
            let rx = MenuEvent::receiver();
            while rx.recv().is_ok() {
                menu_wake_ctx.request_repaint();
            }
        });

        // Lazy startup cache pruning
        let cache_index = prune_cache_on_disk(&config.cache);

        let app_icon_texture = load_app_icon_rgba().map(|(rgba, w, h)| {
            let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            cc.egui_ctx
                .load_texture("app_icon", color_img, TextureOptions::LINEAR)
        });

        let hotkey_manager = GlobalHotKeyManager::new().ok();

        let mut app = Self {
            config,
            cache_index,
            last_cache_prune: Instant::now(),
            history_thumbs: Vec::new(),
            cache_result_rx: None,
            clipboard: Clipboard::new().ok(),
            current_capture: None,
            preview_texture: None,
            app_icon_texture,
            overlay_active: false,
            overlay_capture: None,
            overlay_texture: None,
            overlay_restore_on_cancel: true,
            drag_start: None,
            drag_current: None,
            pending_capture: None,
            hidden_to_tray: false,
            quitting: false,
            tray,
            ipc_rx,
            hotkey_manager,
            slots: [slot_1, slot_2, slot_3],
            autostart_enabled,
            show_picker: false,
            picker_from_shortcut: false,
            show_settings: false,
            show_history: false,
            show_about: false,
            toast: None,
            update_state: UpdateState::Idle,
            update_rx: None,
            status_text: String::new(),
            status_level: StatusLevel::Info,
        };

        app.register_slot(0, false);
        app.register_slot(1, false);
        app.register_slot(2, false);
        app.update_tray_tooltip();

        if migrated {
            app.set_status(
                StatusLevel::Info,
                format!(
                    "Config migrated to v{APP_VERSION} — Alt + Shift + S, PrtScr, & Ctrl + Alt + P."
                ),
            );
        } else {
            app.refresh_idle_status();
        }

        if startup_picker {
            app.open_capture_picker(&cc.egui_ctx, true);
        } else if let Some(mode) = startup_capture {
            app.trigger_capture(&cc.egui_ctx, mode, true);
        }

        app
    }

    fn set_status(&mut self, level: StatusLevel, text: impl Into<String>) {
        self.status_level = level;
        self.status_text = text.into();
    }

    fn show_toast(&mut self, ctx: &Context, level: StatusLevel, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            level,
            expires_at: Instant::now() + Duration::from_secs(3),
        });
        ctx.request_repaint_after(Duration::from_secs(3));
    }

    fn open_capture_picker(&mut self, ctx: &Context, from_shortcut: bool) {
        if self.overlay_active || self.pending_capture.is_some() {
            return;
        }
        self.show_picker = true;
        self.picker_from_shortcut = from_shortcut;
        self.hidden_to_tray = false;

        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(420.0, 210.0)));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn close_capture_picker(&mut self, ctx: &Context) {
        let was_shortcut = self.picker_from_shortcut;
        self.show_picker = false;
        self.picker_from_shortcut = false;
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(MAIN_WIN_SIZE));
        if was_shortcut {
            self.hide_to_tray(ctx);
        }
    }

    fn refresh_idle_status(&mut self) {
        let active_count = self
            .slots
            .iter()
            .filter(|s| matches!(s.status, SlotStatus::Active))
            .count();
        if active_count == 3 {
            self.set_status(
                StatusLevel::Info,
                format!(
                    "Ready — {} / {} (capture) • {} (picker).",
                    self.slots[0].display_label(),
                    self.slots[1].display_label(),
                    self.slots[2].display_label()
                ),
            );
        } else if active_count > 0 {
            self.set_status(
                StatusLevel::Info,
                format!("Ready — {active_count}/3 shortcut slots active (see Settings)."),
            );
        } else if is_wayland_session() {
            self.set_status(
                StatusLevel::Error,
                "Wayland session blocks X11 grabs — bind 'rusty-shot --capture' / '--picker' in System Settings.",
            );
        } else {
            self.set_status(
                StatusLevel::Error,
                "Shortcut slots need attention — open Settings to re-register.",
            );
        }
    }

    fn update_tray_tooltip(&self) {
        if let Some(tray) = &self.tray {
            let tooltip = format!(
                "{APP_NAME} v{APP_VERSION} ({} / {} | Picker: {})",
                self.slots[0].display_label(),
                self.slots[1].display_label(),
                self.slots[2].display_label()
            );
            let _ = tray.tray.set_tooltip(Some(tooltip));
        }
    }

    fn persist_config(&mut self) {
        self.config.slot_1 = self.slots[0].spec.clone();
        self.config.slot_2 = self.slots[1].spec.clone();
        self.config.slot_3 = self.slots[2].spec.clone();
        if let Err(e) = self.config.save() {
            self.set_status(StatusLevel::Error, format!("Could not save settings: {e}"));
        }
    }

    fn unregister_slot(&mut self, idx: usize) {
        if let (Some(manager), Some(hk)) = (&self.hotkey_manager, self.slots[idx].hotkey.take()) {
            let _ = manager.unregister(hk);
        }
    }

    fn register_slot(&mut self, idx: usize, save_to_disk: bool) {
        self.unregister_slot(idx);

        let raw_spec = self.slots[idx].spec.trim().to_owned();
        if raw_spec.is_empty() {
            let prev_default = self.slots[idx].default_spec;
            system_shortcuts::sync_slot(idx, prev_default, false);
            self.slots[idx].spec.clear();
            self.slots[idx].status = SlotStatus::Disabled;
            if save_to_disk {
                self.persist_config();
                self.update_tray_tooltip();
            }
            return;
        }

        let (hotkey, canonical) = match parse_hotkey(&raw_spec) {
            Ok(pair) => pair,
            Err(err) => {
                self.slots[idx].status = SlotStatus::Invalid(err);
                return;
            }
        };

        self.slots[idx].spec = canonical.clone();

        // Embed shortcut at the OS/desktop-environment level so it overrides system screenshot tools.
        let sys_ok = system_shortcuts::sync_slot(idx, &canonical, true);

        let Some(manager) = self.hotkey_manager.as_ref() else {
            if sys_ok {
                self.slots[idx].status = SlotStatus::Active;
            } else {
                let reason = if is_wayland_session() {
                    "Wayland session does not expose global X11 hotkey grabs. Use 'rusty-shot --capture' in System Settings."
                } else {
                    "Global hotkey backend unavailable in this session."
                };
                self.slots[idx].status = SlotStatus::Unavailable(reason.to_owned());
            }
            if save_to_disk {
                self.persist_config();
                self.update_tray_tooltip();
            }
            return;
        };

        match manager.register(hotkey) {
            Ok(()) => {
                self.slots[idx].hotkey = Some(hotkey);
                self.slots[idx].status = SlotStatus::Active;
                if save_to_disk {
                    self.persist_config();
                    self.update_tray_tooltip();
                    self.set_status(
                        StatusLevel::Success,
                        format!(
                            "Slot {} bound to {}.",
                            idx + 1,
                            display_shortcut(&canonical)
                        ),
                    );
                }
            }
            Err(e) => {
                if sys_ok {
                    // System shortcut is embedded (e.g., Cinnamon/GNOME gsettings bound Print -> rusty-shot --capture).
                    self.slots[idx].status = SlotStatus::Active;
                } else {
                    let err_str = e.to_string();
                    self.slots[idx].status = classify_hotkey_error(&err_str);
                    if save_to_disk {
                        self.set_status(
                            StatusLevel::Error,
                            format!(
                                "Slot {} ({}) failed: {err_str}",
                                idx + 1,
                                display_shortcut(&canonical)
                            ),
                        );
                    }
                }
                if save_to_disk {
                    self.persist_config();
                    self.update_tray_tooltip();
                }
            }
        }
    }

    fn copy_to_clipboard(&mut self, img: &CapturedImage) -> Result<(), String> {
        // Primary path: arboard (keeps self.clipboard alive on X11 so selection ownership persists).
        if self.clipboard.is_none() {
            self.clipboard = Clipboard::new().ok();
        }
        let arboard_err = if let Some(clipboard) = self.clipboard.as_mut() {
            let data = ImageData {
                width: img.width as usize,
                height: img.height as usize,
                bytes: std::borrow::Cow::Borrowed(&img.rgba),
            };
            match clipboard.set_image(data) {
                Ok(()) => return Ok(()),
                Err(first_err) => {
                    self.clipboard = Clipboard::new().ok();
                    if let Some(cb) = self.clipboard.as_mut() {
                        let retry_data = ImageData {
                            width: img.width as usize,
                            height: img.height as usize,
                            bytes: std::borrow::Cow::Borrowed(&img.rgba),
                        };
                        if cb.set_image(retry_data).is_ok() {
                            return Ok(());
                        }
                    }
                    first_err.to_string()
                }
            }
        } else {
            "Clipboard unavailable".to_owned()
        };

        // Linux CLI fallback (wl-copy on Wayland, xclip on X11) so auto-copy always works.
        #[cfg(target_os = "linux")]
        {
            if copy_png_via_linux_cli(img) {
                return Ok(());
            }
        }

        Err(format!("Clipboard copy failed: {arboard_err}"))
    }

    fn set_autostart(&mut self, enabled: bool) {
        match autostart::set_enabled(enabled) {
            Ok(()) => {
                self.autostart_enabled = enabled;
                if let Some(tray) = &self.tray {
                    tray.autostart_item.set_checked(enabled);
                }
                let state = if enabled { "enabled" } else { "disabled" };
                self.set_status(StatusLevel::Success, format!("Start on Login {state}."));
            }
            Err(e) => {
                if let Some(tray) = &self.tray {
                    tray.autostart_item.set_checked(self.autostart_enabled);
                }
                self.set_status(StatusLevel::Error, format!("Auto-start error: {e}"));
            }
        }
    }

    /// Releases heavy GPU/CPU buffers immediately when hiding to tray.
    fn release_transient_memory(&mut self) {
        self.preview_texture = None;
        self.current_capture = None;
        self.overlay_texture = None;
        self.overlay_capture = None;
        self.drag_start = None;
        self.drag_current = None;
        self.history_thumbs.clear();
    }

    fn hide_to_tray(&mut self, ctx: &Context) {
        if self.tray.is_some() {
            self.hidden_to_tray = true;
            self.release_transient_memory();
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }

    fn show_main_window(&mut self, ctx: &Context) {
        self.hidden_to_tray = false;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(MAIN_WIN_SIZE));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn trigger_capture(&mut self, ctx: &Context, mode: CaptureMode, from_hotkey: bool) {
        if self.overlay_active || self.pending_capture.is_some() {
            return;
        }
        let silent = from_hotkey;
        let restore_on_cancel = !from_hotkey || !self.hidden_to_tray;
        if !self.hidden_to_tray {
            self.hidden_to_tray = true;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        }
        let delay = if from_hotkey && !restore_on_cancel {
            Duration::from_millis(20)
        } else {
            Duration::from_millis(160)
        };
        self.pending_capture = Some(PendingCapture {
            mode,
            execute_at: Instant::now() + delay,
            restore_on_cancel,
            silent,
        });
        ctx.request_repaint_after(delay);
    }

    fn execute_pending_capture(&mut self, ctx: &Context, pending: PendingCapture) {
        match pending.mode {
            CaptureMode::FullScreen => match capture_primary_screen() {
                Ok(captured) => {
                    self.finalize_capture(ctx, captured, CaptureMode::FullScreen, None, pending.silent)
                }
                Err(e) => {
                    self.set_status(StatusLevel::Error, &e);
                    if pending.silent {
                        send_desktop_notification(APP_NAME, &format!("Capture failed: {e}"));
                    } else {
                        self.show_main_window(ctx);
                    }
                }
            },
            CaptureMode::ActiveWindow => match capture_active_window_or_fallback() {
                Ok((captured, note)) => self.finalize_capture(
                    ctx,
                    captured,
                    CaptureMode::ActiveWindow,
                    note,
                    pending.silent,
                ),
                Err(e) => {
                    self.set_status(StatusLevel::Error, &e);
                    if pending.silent {
                        send_desktop_notification(APP_NAME, &format!("Capture failed: {e}"));
                    } else {
                        self.show_main_window(ctx);
                    }
                }
            },
            CaptureMode::Region => match capture_primary_screen() {
                Ok(captured) => {
                    let tex = ctx.load_texture(
                        "overlay_bg",
                        captured.to_color_image(),
                        TextureOptions::LINEAR,
                    );
                    self.overlay_capture = Some(captured);
                    self.overlay_texture = Some(tex);
                    self.overlay_active = true;
                    self.overlay_restore_on_cancel = pending.restore_on_cancel;
                    self.drag_start = None;
                    self.drag_current = None;
                    self.hidden_to_tray = false;

                    ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
                    ctx.send_viewport_cmd(ViewportCommand::WindowLevel(
                        egui::WindowLevel::AlwaysOnTop,
                    ));
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                Err(e) => {
                    self.set_status(StatusLevel::Error, &e);
                    if pending.silent {
                        send_desktop_notification(APP_NAME, &format!("Capture failed: {e}"));
                    } else {
                        self.show_main_window(ctx);
                    }
                }
            },
        }
    }

    fn finalize_capture(
        &mut self,
        ctx: &Context,
        img: CapturedImage,
        mode: CaptureMode,
        fallback_note: Option<String>,
        silent: bool,
    ) {
        let w = img.width;
        let h = img.height;

        match self.copy_to_clipboard(&img) {
            Ok(()) => {
                let msg = if let Some(note) = &fallback_note {
                    format!("Screenshot taken & copied to clipboard ({w} × {h} px). {note}")
                } else {
                    format!("Screenshot taken & copied to clipboard ({w} × {h} px)")
                };
                self.set_status(StatusLevel::Success, &msg);
                send_desktop_notification(APP_NAME, "Screenshot taken — copied to clipboard");
                if !silent {
                    self.show_toast(ctx, StatusLevel::Success, "Screenshot taken — copied to clipboard");
                }
            }
            Err(e) => {
                let msg = format!("Captured {w} × {h} px, clipboard failed: {e}");
                self.set_status(StatusLevel::Error, &msg);
                send_desktop_notification(APP_NAME, &msg);
                if !silent {
                    self.show_toast(ctx, StatusLevel::Error, "Clipboard copy failed");
                }
            }
        }

        // Write to rolling disk cache asynchronously on a short-lived worker thread
        if self.config.cache.enabled {
            let img_clone = img.clone();
            let cache_cfg = self.config.cache.clone();
            let (tx, rx) = mpsc::channel();
            let wake_ctx = ctx.clone();
            self.cache_result_rx = Some(rx);
            std::thread::spawn(move || {
                let res = match write_capture_to_cache(&img_clone, mode, &cache_cfg) {
                    Ok(updated) => BackgroundResult {
                        cache_index: Some(updated),
                        error: None,
                    },
                    Err(err) => BackgroundResult {
                        cache_index: None,
                        error: Some(err),
                    },
                };
                let _ = tx.send(res);
                wake_ctx.request_repaint();
            });
        }

        if silent {
            // Do NOT pop up the main window when triggered via shortcut; keep hidden in tray.
            self.hide_to_tray(ctx);
        } else {
            let tex = ctx.load_texture("preview", img.to_color_image(), TextureOptions::LINEAR);
            self.current_capture = Some(img);
            self.preview_texture = Some(tex);
            self.show_main_window(ctx);
        }
    }

    fn cancel_overlay(&mut self, ctx: &Context) {
        let should_restore = self.overlay_restore_on_cancel;
        self.overlay_active = false;
        self.overlay_capture = None;
        self.overlay_texture = None;
        self.drag_start = None;
        self.drag_current = None;

        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(MAIN_WIN_SIZE));

        self.set_status(StatusLevel::Info, "Capture cancelled.");
        if should_restore {
            self.show_main_window(ctx);
        } else {
            self.hide_to_tray(ctx);
        }
    }

    fn save_image_png(&mut self, img: &CapturedImage) {
        let default_name = suggested_filename();
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save Screenshot As PNG")
            .add_filter("PNG Image", &["png"])
            .set_file_name(&default_name);
        if let Some(path) = default_pictures_dir() {
            dialog = dialog.set_directory(path);
        }
        if let Some(mut path) = dialog.save_file() {
            if path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("png"))
                != Some(true)
            {
                path.set_extension("png");
            }
            match img.save_png(&path) {
                Ok(()) => self.set_status(
                    StatusLevel::Success,
                    format!("Saved PNG to {}", path.display()),
                ),
                Err(e) => self.set_status(StatusLevel::Error, e),
            }
        }
    }

    fn poll_background_events(&mut self, ctx: &Context) {
        #[cfg(target_os = "linux")]
        {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        }

        // Single-instance IPC triggers
        let mut ipc_show = false;
        let mut ipc_picker = false;
        let mut ipc_capture: Option<Option<CaptureMode>> = None;
        while let Ok(cmd) = self.ipc_rx.try_recv() {
            match cmd {
                IpcCommand::Show => ipc_show = true,
                IpcCommand::Picker => ipc_picker = true,
                IpcCommand::Capture(mode_opt) => ipc_capture = Some(mode_opt),
            }
        }
        if ipc_picker {
            self.open_capture_picker(ctx, true);
        } else if let Some(mode_opt) = ipc_capture {
            let mode = mode_opt.unwrap_or(self.config.default_capture_mode);
            self.trigger_capture(ctx, mode, true);
        } else if ipc_show {
            self.show_picker = false;
            self.picker_from_shortcut = false;
            self.show_main_window(ctx);
        }

        // Tray icon left-click or double-click opens the main window
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            let open_requested = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if open_requested && !self.overlay_active {
                self.show_main_window(ctx);
            }
        }

        // Tray context menu
        let mut clicked_new_capture = false;
        let mut clicked_picker = false;
        let mut clicked_show = false;
        let mut clicked_history = false;
        let mut toggled_autostart: Option<bool> = None;
        let mut clicked_exit = false;

        if let Some(tray) = &self.tray {
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if event.id == tray.id_new_capture {
                    clicked_new_capture = true;
                } else if event.id == tray.id_picker {
                    clicked_picker = true;
                } else if event.id == tray.id_show {
                    clicked_show = true;
                } else if event.id == tray.id_history {
                    clicked_history = true;
                } else if event.id == tray.id_autostart {
                    toggled_autostart = Some(tray.autostart_item.is_checked());
                } else if event.id == tray.id_exit {
                    clicked_exit = true;
                }
            }
        }

        if clicked_exit {
            self.quitting = true;
            ipc::cleanup();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if clicked_show {
            self.show_picker = false;
            self.picker_from_shortcut = false;
            self.show_main_window(ctx);
        }
        if clicked_history {
            self.show_history = true;
            self.show_main_window(ctx);
        }
        if let Some(new_state) = toggled_autostart {
            self.set_autostart(new_state);
        }
        if clicked_picker {
            self.open_capture_picker(ctx, true);
        } else if clicked_new_capture {
            self.trigger_capture(ctx, self.config.default_capture_mode, false);
        }

        // Global hotkey events (Slots 1 & 2: direct capture, Slot 3: capture mode picker popup)
        let s1_id = self.slots[0].hotkey.map(|h| h.id());
        let s2_id = self.slots[1].hotkey.map(|h| h.id());
        let s3_id = self.slots[2].hotkey.map(|h| h.id());
        let mut direct_hotkey_fired = false;
        let mut picker_hotkey_fired = false;
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if event.state == HotKeyState::Pressed {
                if s3_id == Some(event.id) {
                    picker_hotkey_fired = true;
                } else if s1_id == Some(event.id) || s2_id == Some(event.id) {
                    direct_hotkey_fired = true;
                }
            }
        }
        if picker_hotkey_fired {
            self.open_capture_picker(ctx, true);
        } else if direct_hotkey_fired {
            self.trigger_capture(ctx, self.config.default_capture_mode, true);
        }

        // Async cache write result
        if let Some(rx) = &self.cache_result_rx {
            if let Ok(res) = rx.try_recv() {
                if let Some(idx) = res.cache_index {
                    self.cache_index = idx;
                }
                if let Some(err) = res.error {
                    self.set_status(StatusLevel::Error, format!("Cache write error: {err}"));
                }
                self.cache_result_rx = None;
            }
        }

        // Async update checker result
        if let Some(rx) = &self.update_rx {
            if let Ok(msg) = rx.try_recv() {
                self.update_state = match msg {
                    UpdateMessage::UpToDate { version } => UpdateState::UpToDate { version },
                    UpdateMessage::Available { latest, url } => {
                        UpdateState::Available { latest, url }
                    }
                    UpdateMessage::Error(err) => UpdateState::Error(err),
                };
                self.update_rx = None;
            }
        }

        // Low-frequency cache prune (every 10 minutes, skipped if empty)
        if !self.cache_index.entries.is_empty()
            && self.last_cache_prune.elapsed() >= CACHE_PRUNE_INTERVAL
        {
            self.cache_index = prune_cache_on_disk(&self.config.cache);
            self.last_cache_prune = Instant::now();
        }

        // Expire transient toast
        if let Some(toast) = &self.toast {
            if Instant::now() >= toast.expires_at {
                self.toast = None;
            }
        }
    }

    fn ensure_history_thumbnail(&mut self, ctx: &Context, entry: &CacheEntry) -> Option<TextureHandle> {
        if let Some((_, tex)) = self.history_thumbs.iter().find(|(id, _)| *id == entry.id) {
            return Some(tex.clone());
        }
        let dir = cache_history_dir()?;
        let path = dir.join(&entry.filename);
        let color_img = load_thumbnail_color_image(&path)?;
        let tex = ctx.load_texture(
            format!("hist_thumb_{}", entry.id),
            color_img,
            TextureOptions::LINEAR,
        );
        self.history_thumbs.push((entry.id, tex.clone()));
        Some(tex)
    }

    // -----------------------------------------------------------------------
    // UI Drawing
    // -----------------------------------------------------------------------

    fn draw_overlay(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let screen_rect = ui.max_rect();

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.cancel_overlay(&ctx);
            return;
        }

        let Some(tex_id) = self.overlay_texture.as_ref().map(|t| t.id()) else {
            self.cancel_overlay(&ctx);
            return;
        };
        let Some((cap_w, cap_h)) = self.overlay_capture.as_ref().map(|c| (c.width, c.height))
        else {
            self.cancel_overlay(&ctx);
            return;
        };

        let response = ui.allocate_rect(screen_rect, Sense::click_and_drag());
        ctx.set_cursor_icon(CursorIcon::Crosshair);

        if response.secondary_clicked() {
            self.cancel_overlay(&ctx);
            return;
        }

        if response.drag_started_by(egui::PointerButton::Primary) {
            self.drag_start = response.interact_pointer_pos();
            self.drag_current = self.drag_start;
        }
        if response.dragged_by(egui::PointerButton::Primary) {
            self.drag_current = ctx.input(|i| i.pointer.latest_pos()).or(self.drag_current);
        }

        let painter = ui.painter();
        let full_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(tex_id, screen_rect, full_uv, Color32::WHITE);

        let dim = Color32::from_rgba_unmultiplied(0, 0, 0, 130);

        if let (Some(p0), Some(p1)) = (self.drag_start, self.drag_current) {
            let sel = Rect::from_two_pos(p0, p1).intersect(screen_rect);

            let top = Rect::from_min_max(screen_rect.min, Pos2::new(screen_rect.max.x, sel.min.y));
            let bottom =
                Rect::from_min_max(Pos2::new(screen_rect.min.x, sel.max.y), screen_rect.max);
            let left = Rect::from_min_max(
                Pos2::new(screen_rect.min.x, sel.min.y),
                Pos2::new(sel.min.x, sel.max.y),
            );
            let right = Rect::from_min_max(
                Pos2::new(sel.max.x, sel.min.y),
                Pos2::new(screen_rect.max.x, sel.max.y),
            );
            for r in [top, bottom, left, right] {
                if r.width() > 0.0 && r.height() > 0.0 {
                    painter.rect_filled(r, CornerRadius::ZERO, dim);
                }
            }

            painter.rect_stroke(
                sel,
                CornerRadius::ZERO,
                Stroke::new(2.0, ACCENT),
                StrokeKind::Outside,
            );

            for corner in [
                sel.left_top(),
                sel.right_top(),
                sel.left_bottom(),
                sel.right_bottom(),
            ] {
                let handle = Rect::from_center_size(corner, Vec2::splat(8.0));
                painter.rect_filled(handle, CornerRadius::same(1), Color32::WHITE);
                painter.rect_stroke(
                    handle,
                    CornerRadius::same(1),
                    Stroke::new(1.5, ACCENT),
                    StrokeKind::Inside,
                );
            }

            let sx = cap_w as f32 / screen_rect.width().max(1.0);
            let sy = cap_h as f32 / screen_rect.height().max(1.0);
            let px_x = ((sel.min.x - screen_rect.min.x) * sx).round().max(0.0) as u32;
            let px_y = ((sel.min.y - screen_rect.min.y) * sy).round().max(0.0) as u32;
            let px_w = (sel.width() * sx).round().max(0.0) as u32;
            let px_h = (sel.height() * sy).round().max(0.0) as u32;

            let badge_text = format!("{px_w} × {px_h} px");
            let galley =
                painter.layout_no_wrap(badge_text, FontId::proportional(13.0), Color32::WHITE);
            let pad = Vec2::new(10.0, 5.0);
            let badge_size = galley.size() + pad * 2.0;
            let mut badge_pos = Pos2::new(sel.max.x - badge_size.x, sel.min.y - badge_size.y - 8.0);
            if badge_pos.y < screen_rect.min.y + 8.0 {
                badge_pos.y = sel.max.y + 8.0;
            }
            if badge_pos.x < screen_rect.min.x + 8.0 {
                badge_pos.x = screen_rect.min.x + 8.0;
            }
            if badge_pos.x + badge_size.x > screen_rect.max.x - 8.0 {
                badge_pos.x = screen_rect.max.x - badge_size.x - 8.0;
            }
            let badge_rect = Rect::from_min_size(badge_pos, badge_size);
            painter.rect_filled(
                badge_rect,
                CornerRadius::same(3),
                Color32::from_rgba_unmultiplied(0x1F, 0x1F, 0x1F, 235),
            );
            painter.rect_stroke(
                badge_rect,
                CornerRadius::same(3),
                Stroke::new(1.0, ACCENT),
                StrokeKind::Inside,
            );
            painter.galley(badge_rect.min + pad, galley, Color32::WHITE);

            if response.drag_stopped_by(egui::PointerButton::Primary) {
                if px_w >= 4 && px_h >= 4 {
                    if let Some(cropped) = self
                        .overlay_capture
                        .as_ref()
                        .and_then(|c| c.crop(px_x, px_y, px_w, px_h))
                    {
                        let silent = !self.overlay_restore_on_cancel;
                        self.overlay_active = false;
                        self.overlay_capture = None;
                        self.overlay_texture = None;
                        self.drag_start = None;
                        self.drag_current = None;
                        self.finalize_capture(&ctx, cropped, CaptureMode::Region, None, silent);
                        return;
                    }
                }
                self.cancel_overlay(&ctx);
                return;
            }
        } else {
            painter.rect_filled(screen_rect, CornerRadius::ZERO, dim);

            let hint = "Drag to select a region  •  Esc or Right-click to cancel";
            let galley = painter.layout_no_wrap(
                hint.to_owned(),
                FontId::proportional(14.0),
                Color32::WHITE,
            );
            let pad = Vec2::new(18.0, 10.0);
            let pill_size = galley.size() + pad * 2.0;
            let pill_rect = Rect::from_center_size(
                Pos2::new(screen_rect.center().x, screen_rect.min.y + 42.0),
                pill_size,
            );
            painter.rect_filled(
                pill_rect,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(0x1F, 0x1F, 0x1F, 235),
            );
            painter.rect_stroke(
                pill_rect,
                CornerRadius::same(4),
                Stroke::new(1.0, BORDER_COLOR),
                StrokeKind::Inside,
            );
            painter.galley(pill_rect.min + pad, galley, Color32::WHITE);
        }
    }

    fn draw_toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("toolbar")
            .frame(
                EguiFrame::NONE
                    .fill(BG_DARK)
                    .inner_margin(Margin::symmetric(12, 8))
                    .stroke(Stroke::new(1.0, BORDER_COLOR)),
            )
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;

                    if let Some(icon) = &self.app_icon_texture {
                        ui.image((icon.id(), Vec2::splat(22.0)));
                    }
                    ui.label(
                        RichText::new(APP_NAME)
                            .size(15.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(4.0);

                    if accent_button(ui, "Region Snip").clicked() {
                        self.trigger_capture(&ctx, CaptureMode::Region, false);
                    }
                    if accent_button(ui, "Full Screen").clicked() {
                        self.trigger_capture(&ctx, CaptureMode::FullScreen, false);
                    }
                    if toolbar_button(ui, "Active Window", true).clicked() {
                        self.trigger_capture(&ctx, CaptureMode::ActiveWindow, false);
                    }

                    ui.add_space(4.0);
                    let has_capture = self.current_capture.is_some();
                    if toolbar_button(ui, "Save As (PNG)", has_capture).clicked() {
                        if let Some(img) = self.current_capture.clone() {
                            self.save_image_png(&img);
                        }
                    }
                    if toolbar_button(ui, "Copy", has_capture).clicked() {
                        if let Some(img) = self.current_capture.clone() {
                            match self.copy_to_clipboard(&img) {
                                Ok(()) => {
                                    self.set_status(StatusLevel::Success, "Copied to clipboard.");
                                    self.show_toast(&ctx, StatusLevel::Success, "Copied to clipboard");
                                }
                                Err(e) => self.set_status(StatusLevel::Error, e),
                            }
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if toolbar_button(ui, "About", true).clicked() {
                            self.show_about = true;
                        }
                        if toolbar_button(ui, "Settings & Help", true).clicked() {
                            self.show_settings = true;
                        }
                        let hist_label = format!("History ({})", self.cache_index.entries.len());
                        if toolbar_button(ui, &hist_label, true).clicked() {
                            self.show_history = !self.show_history;
                            if !self.show_history {
                                self.history_thumbs.clear();
                            }
                        }
                    });
                });
            });
    }

    fn draw_status_bar(&mut self, ui: &mut Ui) {
        egui::Panel::bottom("status_bar")
            .frame(
                EguiFrame::NONE
                    .fill(BG_DARK)
                    .inner_margin(Margin::symmetric(12, 6))
                    .stroke(Stroke::new(1.0, BORDER_COLOR)),
            )
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    let dot_color = match self.status_level {
                        StatusLevel::Info => STATUS_INFO,
                        StatusLevel::Success => STATUS_OK,
                        StatusLevel::Error => STATUS_ERR,
                    };
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 4.0, dot_color);
                    ui.label(
                        RichText::new(&self.status_text)
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        for idx in (0..3).rev() {
                            let label = format!(
                                "S{}: {} [{}]",
                                idx + 1,
                                self.slots[idx].display_label(),
                                self.slots[idx].status.badge_label()
                            );
                            let color = self.slots[idx].status.color();
                            let resp = ui.add(
                                egui::Label::new(RichText::new(label).size(11.5).color(color))
                                    .sense(Sense::click()),
                            );
                            if resp
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text("Click to configure shortcuts")
                                .clicked()
                            {
                                self.show_settings = true;
                            }
                        }
                        if let Some(cap) = &self.current_capture {
                            ui.label(
                                RichText::new(format!("{} × {} px", cap.width, cap.height))
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                            );
                        }
                    });
                });
            });
    }

    fn draw_toast(&self, ctx: &Context) {
        let Some(toast) = &self.toast else {
            return;
        };
        let remaining = toast.expires_at.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return;
        }
        let accent = match toast.level {
            StatusLevel::Success => STATUS_OK,
            StatusLevel::Error => STATUS_ERR,
            StatusLevel::Info => STATUS_INFO,
        };
        egui::Area::new(Id::new("toast_overlay"))
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -48.0))
            .interactable(false)
            .show(ctx, |ui| {
                EguiFrame::NONE
                    .fill(Color32::from_rgba_unmultiplied(0x22, 0x22, 0x22, 240))
                    .stroke(Stroke::new(1.0, accent))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(&toast.text).size(13.0).color(Color32::WHITE));
                    });
            });
        ctx.request_repaint_after(remaining.min(Duration::from_millis(250)));
    }

    fn draw_preview_area(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default()
            .frame(EguiFrame::NONE.fill(BG_CANVAS).inner_margin(Margin::same(16)))
            .show_inside(ui, |ui| {
                if let (Some(tex), Some(cap)) = (&self.preview_texture, &self.current_capture) {
                    let avail = ui.available_size();
                    let img_w = cap.width as f32;
                    let img_h = cap.height as f32;
                    let scale = (avail.x / img_w).min(avail.y / img_h).min(1.0);
                    let display_size =
                        Vec2::new((img_w * scale).max(1.0), (img_h * scale).max(1.0));

                    ui.centered_and_justified(|ui| {
                        let (rect, _) = ui.allocate_exact_size(display_size, Sense::hover());
                        let painter = ui.painter();
                        painter.rect_stroke(
                            rect.expand(1.0),
                            CornerRadius::ZERO,
                            Stroke::new(1.0, BORDER_COLOR),
                            StrokeKind::Outside,
                        );
                        painter.image(
                            tex.id(),
                            rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    });
                } else {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() * 0.22).max(16.0));
                        EguiFrame::NONE
                            .fill(BG_DARK)
                            .stroke(Stroke::new(1.0, BORDER_COLOR))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(36, 28))
                            .show(ui, |ui| {
                                ui.set_max_width(480.0);
                                ui.vertical_centered(|ui| {
                                    if let Some(icon) = &self.app_icon_texture {
                                        ui.image((icon.id(), Vec2::splat(64.0)));
                                        ui.add_space(10.0);
                                    }
                                    ui.label(
                                        RichText::new("Ready to capture")
                                            .size(18.0)
                                            .strong()
                                            .color(TEXT_PRIMARY),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "Press {} or {} for {}.\nEvery capture is copied to your clipboard automatically.",
                                            self.slots[0].display_label(),
                                            self.slots[1].display_label(),
                                            self.config.default_capture_mode.label()
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SECONDARY),
                                    );
                                    ui.add_space(18.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(56.0);
                                        if accent_button(ui, "Region Snip").clicked() {
                                            self.trigger_capture(&ctx, CaptureMode::Region, false);
                                        }
                                        ui.add_space(8.0);
                                        if toolbar_button(ui, "Full Screen", true).clicked() {
                                            self.trigger_capture(
                                                &ctx,
                                                CaptureMode::FullScreen,
                                                false,
                                            );
                                        }
                                        ui.add_space(8.0);
                                        if toolbar_button(ui, "Active Window", true).clicked() {
                                            self.trigger_capture(
                                                &ctx,
                                                CaptureMode::ActiveWindow,
                                                false,
                                            );
                                        }
                                    });
                                });
                            });
                    });
                }
            });
    }

    fn draw_history_window(&mut self, ctx: &Context) {
        if !self.show_history {
            if !self.history_thumbs.is_empty() {
                self.history_thumbs.clear();
            }
            return;
        }
        let mut open = self.show_history;
        let mut to_delete: Option<u64> = None;
        let mut to_copy: Option<PathBuf> = None;
        let mut to_save: Option<PathBuf> = None;
        let mut clear_all = false;

        let now = unix_now_secs();
        let entries_snapshot: Vec<CacheEntry> =
            self.cache_index.entries.iter().rev().cloned().collect();
        let total_bytes = self.cache_index.total_bytes();
        let cache_dir = cache_history_dir();

        egui::Window::new("Capture History")
            .id(Id::new("history_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(620.0, 440.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} item(s)  •  {}",
                            entries_snapshot.len(),
                            format_mb(total_bytes)
                        ))
                        .size(12.5)
                        .color(TEXT_SECONDARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if toolbar_button(ui, "Clear Cache Now", !entries_snapshot.is_empty())
                            .clicked()
                        {
                            clear_all = true;
                        }
                        if let Some(dir) = &cache_dir {
                            if toolbar_button(ui, "Open Folder", true).clicked() {
                                open_folder_in_file_manager(dir);
                            }
                        }
                    });
                });
                ui.separator();

                if entries_snapshot.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(60.0);
                        ui.label(
                            RichText::new("No cached screenshots yet.")
                                .size(13.5)
                                .color(TEXT_MUTED),
                        );
                    });
                } else {
                    ScrollArea::vertical().show(ui, |ui| {
                        for entry in &entries_snapshot {
                            let path = cache_dir
                                .as_ref()
                                .map(|d| d.join(&entry.filename));
                            EguiFrame::NONE
                                .fill(BG_DARK)
                                .stroke(Stroke::new(1.0, BORDER_COLOR))
                                .corner_radius(CornerRadius::same(3))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if let Some(tex) = self.ensure_history_thumbnail(ctx, entry)
                                        {
                                            let sz = tex.size_vec2();
                                            let scale = (110.0 / sz.x.max(1.0))
                                                .min(68.0 / sz.y.max(1.0))
                                                .min(1.0);
                                            ui.image((tex.id(), sz * scale));
                                        }
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} × {} px  •  {}",
                                                    entry.width,
                                                    entry.height,
                                                    CaptureMode::from_config_str(&entry.mode)
                                                        .label()
                                                ))
                                                .size(13.0)
                                                .color(TEXT_PRIMARY),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}  •  {} KB",
                                                    format_relative_age(entry.timestamp_secs, now),
                                                    (entry.byte_size + 1023) / 1024
                                                ))
                                                .size(11.5)
                                                .color(TEXT_MUTED),
                                            );
                                            ui.horizontal(|ui| {
                                                if let Some(p) = &path {
                                                    if ui.small_button("Copy").clicked() {
                                                        to_copy = Some(p.clone());
                                                    }
                                                    if ui.small_button("Save As").clicked() {
                                                        to_save = Some(p.clone());
                                                    }
                                                }
                                                if ui.small_button("Delete").clicked() {
                                                    to_delete = Some(entry.id);
                                                }
                                            });
                                        });
                                    });
                                });
                            ui.add_space(4.0);
                        }
                    });
                }
            });

        if clear_all {
            if let Ok(empty) = clear_cache_on_disk() {
                self.cache_index = empty;
                self.history_thumbs.clear();
                self.set_status(StatusLevel::Success, "Capture cache cleared.");
            }
        }
        if let Some(id) = to_delete {
            if let Ok(updated) = delete_cache_entry_on_disk(id) {
                self.cache_index = updated;
                self.history_thumbs.retain(|(tid, _)| *tid != id);
            }
        }
        if let Some(path) = to_copy {
            match load_full_capture_from_disk(&path) {
                Ok(img) => match self.copy_to_clipboard(&img) {
                    Ok(()) => {
                        self.set_status(StatusLevel::Success, "Copied cached image to clipboard.");
                        self.show_toast(ctx, StatusLevel::Success, "Copied to clipboard");
                    }
                    Err(e) => self.set_status(StatusLevel::Error, e),
                },
                Err(e) => self.set_status(StatusLevel::Error, e),
            }
        }
        if let Some(path) = to_save {
            match load_full_capture_from_disk(&path) {
                Ok(img) => self.save_image_png(&img),
                Err(e) => self.set_status(StatusLevel::Error, e),
            }
        }

        if !open {
            self.history_thumbs.clear();
        }
        self.show_history = open;
    }

    fn draw_about_dialog(&mut self, ctx: &Context) {
        if !self.show_about {
            return;
        }
        let mut open = self.show_about;
        egui::Window::new(format!("About {APP_NAME}"))
            .id(Id::new("about_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(400.0, 320.0))
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    if let Some(icon) = &self.app_icon_texture {
                        ui.image((icon.id(), Vec2::splat(56.0)));
                        ui.add_space(6.0);
                    }
                    ui.label(
                        RichText::new(APP_NAME)
                            .size(20.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new(format!("v{APP_VERSION}"))
                            .size(13.0)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(10.0);

                    ui.label(
                        RichText::new("Say No to Genocide")
                            .size(15.0)
                            .strong()
                            .color(STATUS_ERR),
                    );
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        let row_w = 136.0;
                        ui.add_space(((ui.available_width() - row_w) * 0.5).max(0.0));
                        ui.label(
                            RichText::new("Free Palestine")
                                .size(15.0)
                                .strong()
                                .color(STATUS_OK),
                        );
                        draw_palestine_flag(ui, 24.0);
                    });
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        let row_w = 240.0;
                        ui.add_space(((ui.available_width() - row_w) * 0.5).max(0.0));
                        ui.label(
                            RichText::new("Made with Love from Pakistan")
                                .size(14.0)
                                .color(TEXT_PRIMARY),
                        );
                        draw_pakistan_flag(ui, 24.0);
                    });
                    ui.add_space(6.0);

                    ui.label(RichText::new("Ahmed").size(15.0).color(TEXT_SECONDARY));
                    ui.add_space(12.0);

                    ui.hyperlink_to(
                        RichText::new(GITHUB_REPO_URL).size(12.5).color(STATUS_INFO),
                        GITHUB_REPO_URL,
                    );
                });
                ui.add_space(6.0);
            });
        self.show_about = open;
    }

    fn draw_shortcut_slot_ui(&mut self, ui: &mut Ui, _ctx: &Context, idx: usize) {
        let mut action_enable = false;
        let mut action_disable = false;
        let mut action_force_reregister = false;

        EguiFrame::NONE
            .fill(BG_DARK)
            .stroke(Stroke::new(1.0, BORDER_COLOR))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                let status = self.slots[idx].status.clone();
                let fixed_label = display_shortcut(self.slots[idx].default_spec);
                let role = if idx == 2 {
                    "Popup Mode Picker"
                } else {
                    "Direct Capture"
                };
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Slot {}  —  {fixed_label}  ({role})", idx + 1))
                            .size(13.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(status.badge_label())
                                .size(12.0)
                                .strong()
                                .color(status.color()),
                        );
                    });
                });

                match &status {
                    SlotStatus::Conflict(msg)
                    | SlotStatus::Unavailable(msg)
                    | SlotStatus::Invalid(msg) => {
                        ui.label(RichText::new(msg).size(11.0).color(status.color()));
                    }
                    _ => {}
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if self.slots[idx].spec.is_empty() {
                        if ui.button("Enable").clicked() {
                            action_enable = true;
                        }
                    } else if ui.button("Disable").clicked() {
                        action_disable = true;
                    }
                    if ui.button("Force Re-register").clicked() {
                        action_force_reregister = true;
                    }
                });
            });

        if action_enable {
            let def = self.slots[idx].default_spec.to_owned();
            self.slots[idx].spec = def;
            self.register_slot(idx, true);
        } else if action_disable {
            self.slots[idx].spec.clear();
            self.register_slot(idx, true);
        } else if action_force_reregister {
            if self.slots[idx].spec.is_empty() {
                let def = self.slots[idx].default_spec.to_owned();
                self.slots[idx].spec = def;
            }
            self.register_slot(idx, true);
        }
    }

    fn draw_settings_help_dialog(&mut self, ctx: &Context) {
        if !self.show_settings {
            return;
        }
        let mut open = self.show_settings;
        let mut config_dirty = false;
        let mut autostart_changed: Option<bool> = None;
        let mut clear_cache_now = false;

        egui::Window::new("Settings & Help")
            .id(Id::new("settings_help_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(560.0, 620.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 7.0;

                    // 1. Three Global Shortcut Slots
                    ui.label(
                        RichText::new("Global Shortcuts (3 Slots)")
                            .size(14.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    self.draw_shortcut_slot_ui(ui, ctx, 0);
                    self.draw_shortcut_slot_ui(ui, ctx, 1);
                    self.draw_shortcut_slot_ui(ui, ctx, 2);

                    ui.separator();

                    // 2. Default Capture Mode
                    ui.label(
                        RichText::new("Default Capture Mode (Shortcut Trigger)")
                            .size(14.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.horizontal(|ui| {
                        for mode in [
                            CaptureMode::Region,
                            CaptureMode::FullScreen,
                            CaptureMode::ActiveWindow,
                        ] {
                            if ui
                                .radio_value(&mut self.config.default_capture_mode, mode, mode.label())
                                .changed()
                            {
                                config_dirty = true;
                            }
                        }
                    });
                    ui.label(
                        RichText::new(
                            "Every capture is copied to the OS clipboard automatically with no extra click.",
                        )
                        .size(11.5)
                        .color(TEXT_MUTED),
                    );

                    ui.separator();

                    // 3. Cache / History Retention
                    ui.label(
                        RichText::new("Cache / History")
                            .size(14.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    if ui
                        .checkbox(&mut self.config.cache.enabled, "Enable rolling screenshot cache")
                        .changed()
                    {
                        config_dirty = true;
                    }
                    ui.horizontal(|ui| {
                        ui.label("Retention:");
                        if ui
                            .add(
                                egui::DragValue::new(&mut self.config.cache.retention_value)
                                    .range(1..=43_200),
                            )
                            .changed()
                        {
                            self.config.cache.clamp_in_place();
                            config_dirty = true;
                        }
                        egui::ComboBox::from_id_salt("retention_unit_combo")
                            .selected_text(self.config.cache.retention_unit.label())
                            .show_ui(ui, |ui| {
                                for unit in [
                                    RetentionUnit::Minutes,
                                    RetentionUnit::Hours,
                                    RetentionUnit::Days,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.config.cache.retention_unit,
                                            unit,
                                            unit.label(),
                                        )
                                        .changed()
                                    {
                                        self.config.cache.clamp_in_place();
                                        config_dirty = true;
                                    }
                                }
                            });
                    });

                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Presets:").size(11.5).color(TEXT_MUTED));
                        let presets = [
                            ("15 min", 15, RetentionUnit::Minutes),
                            ("1 hr", 1, RetentionUnit::Hours),
                            ("6 hr", 6, RetentionUnit::Hours),
                            ("1 day", 1, RetentionUnit::Days),
                            ("3 days", 3, RetentionUnit::Days),
                            ("7 days", 7, RetentionUnit::Days),
                            ("30 days", 30, RetentionUnit::Days),
                        ];
                        for (lbl, val, unit) in presets {
                            if ui.small_button(lbl).clicked() {
                                self.config.cache.retention_value = val;
                                self.config.cache.retention_unit = unit;
                                self.config.cache.clamp_in_place();
                                config_dirty = true;
                            }
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.label("Max size (MB):");
                        if ui
                            .add(egui::DragValue::new(&mut self.config.cache.max_size_mb).range(5..=2048))
                            .changed()
                        {
                            config_dirty = true;
                        }
                        ui.add_space(12.0);
                        ui.label("Max items:");
                        if ui
                            .add(egui::DragValue::new(&mut self.config.cache.max_items).range(1..=500))
                            .changed()
                        {
                            config_dirty = true;
                        }
                    });

                    ui.horizontal(|ui| {
                        let count = self.cache_index.entries.len();
                        let mb = format_mb(self.cache_index.total_bytes());
                        if ui.button("Clear Cache Now").clicked() {
                            clear_cache_now = true;
                        }
                        ui.label(
                            RichText::new(format!("{count} item(s) • {mb}"))
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                    });

                    ui.separator();

                    // 4. Startup
                    let mut checked = self.autostart_enabled;
                    if ui
                        .checkbox(&mut checked, "Start on Login (synced with tray menu)")
                        .changed()
                    {
                        autostart_changed = Some(checked);
                    }

                    ui.separator();

                    // 5. Help Documentation
                    ui.label(RichText::new("Help").size(14.0).strong().color(TEXT_PRIMARY));
                    ui.label(
                        RichText::new(
                            "• Supported shortcuts: ONLY Alt + Shift + S and PrtScr. Enabled shortcuts are embedded into the desktop environment to override system screenshot tools and other apps.\n\
                             • Wayland / unsupported compositors: Bind Alt + Shift + S or PrtScr in System Settings → Keyboard → Custom Shortcuts to run:\n\
                             \t  rusty-shot --capture\n\
                             \t(or rusty-shot --capture-mode region|fullscreen|window). It signals the running tray instance instantly with zero duplicate processes.\n\
                             • Cache Retention: Screenshots are stored in your OS cache folder (separate from config) and pruned automatically when older than your retention window or over the MB/item cap.",
                        )
                        .size(12.0)
                        .color(TEXT_SECONDARY),
                    );

                    ui.separator();

                    // 6. Non-blocking Update Check
                    ui.label(
                        RichText::new("Updates")
                            .size(14.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.horizontal(|ui| {
                        let checking = matches!(self.update_state, UpdateState::Checking);
                        if toolbar_button(
                            ui,
                            if checking {
                                "Checking..."
                            } else {
                                "Check for Updates"
                            },
                            !checking,
                        )
                        .clicked()
                        {
                            self.update_state = UpdateState::Checking;
                            self.update_rx = Some(spawn_update_check(ctx.clone()));
                        }

                        match &self.update_state {
                            UpdateState::Idle => {
                                ui.label(
                                    RichText::new(format!("Current: v{APP_VERSION}"))
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                            }
                            UpdateState::Checking => {
                                ui.spinner();
                                ui.label(
                                    RichText::new("Querying GitHub Releases...")
                                        .size(12.0)
                                        .color(TEXT_SECONDARY),
                                );
                            }
                            UpdateState::UpToDate { version } => {
                                ui.label(
                                    RichText::new(format!("Up to date ({version})"))
                                        .size(12.0)
                                        .color(STATUS_OK),
                                );
                            }
                            UpdateState::Available { latest, url } => {
                                ui.label(
                                    RichText::new(format!("Update available: {latest}"))
                                        .size(12.0)
                                        .color(STATUS_INFO),
                                );
                                ui.hyperlink_to("Download", url);
                            }
                            UpdateState::Error(err) => {
                                ui.label(RichText::new(err).size(12.0).color(STATUS_ERR));
                            }
                        }
                    });
                });
            });

        if config_dirty {
            self.persist_config();
            self.cache_index = prune_cache_on_disk(&self.config.cache);
        }
        if clear_cache_now {
            if let Ok(empty) = clear_cache_on_disk() {
                self.cache_index = empty;
                self.history_thumbs.clear();
                self.set_status(StatusLevel::Success, "Capture cache cleared.");
            }
        }
        if let Some(val) = autostart_changed {
            self.set_autostart(val);
        }
        self.show_settings = open;
    }

    fn draw_capture_picker(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close_capture_picker(&ctx);
            return;
        }

        let mut chosen: Option<CaptureMode> = None;
        let mut cancel = false;

        egui::CentralPanel::default()
            .frame(EguiFrame::NONE.fill(BG_DARK).inner_margin(Margin::same(18)))
            .show_inside(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Choose Screenshot Mode")
                            .size(17.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Copies automatically to clipboard • Esc to cancel")
                            .size(11.5)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if accent_button(ui, "Region Snip").clicked() {
                            chosen = Some(CaptureMode::Region);
                        }
                        if accent_button(ui, "Full Screen").clicked() {
                            chosen = Some(CaptureMode::FullScreen);
                        }
                        if accent_button(ui, "Active Window").clicked() {
                            chosen = Some(CaptureMode::ActiveWindow);
                        }
                    });
                    ui.add_space(16.0);
                    if toolbar_button(ui, "Cancel (Esc)", true).clicked() {
                        cancel = true;
                    }
                });
            });

        if let Some(mode) = chosen {
            let from_shortcut = self.picker_from_shortcut;
            self.show_picker = false;
            self.picker_from_shortcut = false;
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(MAIN_WIN_SIZE));
            self.trigger_capture(&ctx, mode, from_shortcut);
        } else if cancel {
            self.close_capture_picker(&ctx);
        }
    }
}

fn default_pictures_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        dirs::picture_dir().or_else(dirs::home_dir)
    }
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Pictures"))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

impl eframe::App for RustyShotApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll_background_events(ctx);

        if let Some(pending) = &self.pending_capture {
            if Instant::now() >= pending.execute_at {
                if let Some(pending) = self.pending_capture.take() {
                    self.execute_pending_capture(ctx, pending);
                }
            } else {
                let remaining = pending.execute_at.saturating_duration_since(Instant::now());
                ctx.request_repaint_after(remaining);
            }
        }

        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if close_requested && !self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide_to_tray(ctx);
        }

        let minimized = ctx.input(|i| i.viewport().minimized) == Some(true);
        if minimized && !self.hidden_to_tray && !self.overlay_active && !self.quitting {
            self.hide_to_tray(ctx);
        }

        // Keep GTK tray events, IPC wakes, and global hotkeys responsive while hidden in tray.
        // Uses a gentle 100ms timer only while hidden on Linux to pump GTK events safely.
        if self.overlay_active {
            // Overlay redraws on pointer/key events only.
        } else if self.hidden_to_tray {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if let Some(toast) = &self.toast {
            let rem = toast.expires_at.saturating_duration_since(Instant::now());
            if !rem.is_zero() {
                ctx.request_repaint_after(rem);
            }
        } else if !self.cache_index.entries.is_empty() {
            let next_prune = CACHE_PRUNE_INTERVAL.saturating_sub(self.last_cache_prune.elapsed());
            ctx.request_repaint_after(next_prune.max(Duration::from_secs(60)));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if self.overlay_active {
            self.draw_overlay(ui);
            return;
        }
        if self.show_picker {
            self.draw_capture_picker(ui);
            return;
        }

        self.draw_toolbar(ui);
        self.draw_status_bar(ui);
        self.draw_preview_area(ui);

        let ctx = ui.ctx().clone();
        self.draw_toast(&ctx);
        self.draw_history_window(&ctx);
        self.draw_about_dialog(&ctx);
        self.draw_settings_help_dialog(&ctx);
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let action = match parse_cli_args(&args) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };

    let (startup_capture, startup_picker) = match action {
        CliAction::ShowVersion => {
            println!("{APP_NAME} v{APP_VERSION}");
            return Ok(());
        }
        CliAction::ShowHelp => {
            print_cli_help();
            return Ok(());
        }
        CliAction::Picker => {
            if ipc::try_send(&IpcCommand::Picker) {
                return Ok(());
            }
            (None, true)
        }
        CliAction::Capture(mode) => {
            if ipc::try_send(&IpcCommand::Capture(mode)) {
                return Ok(());
            }
            (
                Some(mode.unwrap_or_else(|| AppConfig::load().0.default_capture_mode)),
                false,
            )
        }
        CliAction::RunGui => {
            if ipc::try_send(&IpcCommand::Show) {
                return Ok(());
            }
            (None, false)
        }
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(format!("{APP_NAME} v{APP_VERSION}"))
        .with_inner_size(MAIN_WIN_SIZE)
        .with_min_inner_size(MAIN_WIN_MIN_SIZE)
        .with_app_id("rusty-shot");

    if let Some((rgba, width, height)) = load_app_icon_rgba() {
        viewport = viewport.with_icon(egui::IconData {
            rgba,
            width,
            height,
        });
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let res = eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(RustyShotApp::new(cc, startup_capture, startup_picker)))),
    );
    ipc::cleanup();
    res
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_version_help_and_capture_modes() {
        assert_eq!(parse_cli_args(&[]).unwrap(), CliAction::RunGui);
        assert_eq!(
            parse_cli_args(&["--version".into()]).unwrap(),
            CliAction::ShowVersion
        );
        assert_eq!(
            parse_cli_args(&["-h".into()]).unwrap(),
            CliAction::ShowHelp
        );
        assert_eq!(
            parse_cli_args(&["--capture".into()]).unwrap(),
            CliAction::Capture(None)
        );
        assert_eq!(
            parse_cli_args(&["--capture-mode".into(), "region".into()]).unwrap(),
            CliAction::Capture(Some(CaptureMode::Region))
        );
        assert_eq!(
            parse_cli_args(&["--capture-mode=fullscreen".into()]).unwrap(),
            CliAction::Capture(Some(CaptureMode::FullScreen))
        );
        assert_eq!(
            parse_cli_args(&["--capture-mode".into(), "window".into()]).unwrap(),
            CliAction::Capture(Some(CaptureMode::ActiveWindow))
        );
        assert_eq!(
            parse_cli_args(&["--picker".into()]).unwrap(),
            CliAction::Picker
        );
        assert!(parse_cli_args(&["--capture-mode".into(), "invalid".into()]).is_err());
        assert!(parse_cli_args(&["--unknown".into()]).is_err());
    }

    #[test]
    fn config_migration_strips_legacy_keys_and_sets_defaults() {
        let legacy = json!({
            "shortcut": "Ctrl+Alt+Z",
            "experimental_binding": "F12",
            "default_capture_mode": "fullscreen"
        });
        let (cfg, migrated) = migrate_config_value(&legacy);
        assert!(migrated);
        assert_eq!(cfg.slot_1, "Alt+Shift+S");
        assert_eq!(cfg.slot_2, "PrtScr");
        assert_eq!(cfg.slot_3, "Ctrl+Alt+P");
        assert_eq!(cfg.default_capture_mode, CaptureMode::FullScreen);
        assert!(cfg.cache.enabled);
    }

    #[test]
    fn config_migration_strips_other_shortcuts_and_preserves_allowed() {
        let legacy = json!({
            "version": "2.1.9",
            "shortcuts": {
                "slot_1": "F9",
                "slot_2": ""
            },
            "default_capture_mode": "window",
            "cache": {
                "enabled": false,
                "retention_value": 15,
                "retention_unit": "minutes",
                "max_size_mb": 50,
                "max_items": 20
            }
        });
        let (cfg, migrated) = migrate_config_value(&legacy);
        assert!(migrated);
        // Any shortcut other than Alt+Shift+S / PrtScr is stripped back to default.
        assert_eq!(cfg.slot_1, "Alt+Shift+S");
        assert_eq!(cfg.slot_2, "");
        assert_eq!(cfg.default_capture_mode, CaptureMode::ActiveWindow);
        assert!(!cfg.cache.enabled);
        assert_eq!(cfg.cache.retention_value, 15);
        assert_eq!(cfg.cache.retention_unit, RetentionUnit::Minutes);
        assert_eq!(cfg.cache.max_size_mb, 50);
        assert_eq!(cfg.cache.max_items, 20);
    }

    #[test]
    fn cache_ttl_expiration_minutes_hours_days() {
        let now = 1_700_000_000u64;
        let mut entries = vec![
            CacheEntry {
                id: 1,
                timestamp_secs: now - 10 * 60, // 10 min ago
                mode: "region".into(),
                width: 100,
                height: 100,
                byte_size: 1000,
                filename: "a.png".into(),
            },
            CacheEntry {
                id: 2,
                timestamp_secs: now - 2 * 3600, // 2 hr ago
                mode: "fullscreen".into(),
                width: 100,
                height: 100,
                byte_size: 1000,
                filename: "b.png".into(),
            },
            CacheEntry {
                id: 3,
                timestamp_secs: now - 2 * 86400, // 2 days ago
                mode: "window".into(),
                width: 100,
                height: 100,
                byte_size: 1000,
                filename: "c.png".into(),
            },
        ];

        // 1 hour retention should drop 2h and 2d entries, keep 10m entry.
        let removed = prune_cache_entries(&mut entries, now, 3600, u64::MAX, 100);
        assert_eq!(removed.len(), 2);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, 1);

        // Bounds check: retention < 5 min clamps up to 5 min; > 30 days clamps down to 30 days.
        let mut cfg = CacheConfig {
            retention_value: 1,
            retention_unit: RetentionUnit::Minutes,
            ..Default::default()
        };
        assert_eq!(cfg.clamped_retention_secs(), MIN_RETENTION_SECS);
        cfg.retention_value = 90;
        cfg.retention_unit = RetentionUnit::Days;
        assert_eq!(cfg.clamped_retention_secs(), MAX_RETENTION_SECS);
    }

    #[test]
    fn cache_size_cap_and_item_cap_evict_oldest_first() {
        let now = 1_700_000_000u64;
        let mut entries = vec![
            CacheEntry {
                id: 1,
                timestamp_secs: now - 30,
                mode: "region".into(),
                width: 10,
                height: 10,
                byte_size: 400,
                filename: "old.png".into(),
            },
            CacheEntry {
                id: 2,
                timestamp_secs: now - 20,
                mode: "region".into(),
                width: 10,
                height: 10,
                byte_size: 400,
                filename: "mid.png".into(),
            },
            CacheEntry {
                id: 3,
                timestamp_secs: now - 10,
                mode: "region".into(),
                width: 10,
                height: 10,
                byte_size: 400,
                filename: "new.png".into(),
            },
        ];

        // Cap at 800 bytes => evicts "old.png", keeps "mid.png" and "new.png".
        let removed = prune_cache_entries(&mut entries, now, 3600, 800, 50);
        assert_eq!(removed, vec!["old.png"]);
        assert_eq!(entries.iter().map(|e| e.id).collect::<Vec<_>>(), vec![2, 3]);

        // Cap at 1 item => evicts "mid.png", keeps "new.png".
        let removed2 = prune_cache_entries(&mut entries, now, 3600, 800, 1);
        assert_eq!(removed2, vec!["mid.png"]);
        assert_eq!(entries.iter().map(|e| e.id).collect::<Vec<_>>(), vec![3]);
    }

    #[test]
    fn hotkey_parsing_and_display_formatting() {
        let (_, canon1) = parse_hotkey("alt+shift+s").unwrap();
        assert_eq!(canon1, "Alt+Shift+S");
        assert_eq!(display_shortcut(&canon1), "Alt + Shift + S");

        let (_, canon2) = parse_hotkey("PrintScreen").unwrap();
        assert_eq!(canon2, "PrtScr");
        assert_eq!(display_shortcut(&canon2), "PrtScr");

        let (_, canon3) = parse_hotkey("ctrl+alt+p").unwrap();
        assert_eq!(canon3, "Ctrl+Alt+P");
        assert_eq!(display_shortcut(&canon3), "Ctrl + Alt + P");

        // All other shortcuts (including Ctrl+Alt+A, Ctrl+Shift+S, Win+Shift+S) are rejected.
        assert!(parse_hotkey("Ctrl+Alt+A").is_err());
        assert!(parse_hotkey("Ctrl+Shift+S").is_err());
        assert!(parse_hotkey("Super+Shift+S").is_err());
        assert!(parse_hotkey("win+shift+s").is_err());
        assert!(parse_hotkey("F9").is_err());
        assert!(parse_hotkey("Alt+S").is_err());
        assert!(parse_hotkey("").is_err());
        assert!(parse_hotkey("Shift+").is_err());
    }
}
