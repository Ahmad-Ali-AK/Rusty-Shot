#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use arboard::{Clipboard, ImageData};
use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, Context, CornerRadius, CursorIcon, FontData,
    FontDefinitions, FontFamily, FontId, Frame as EguiFrame, Id, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
    ViewportCommand, Visuals,
};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use image::{ColorType, ImageFormat};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use xcap::Monitor;

const APP_NAME: &str = "Rusty Shot";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const GITHUB_REPO_URL: &str = "https://github.com/Ahmad-Ali-AK/Rusty-Shot";
const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/Ahmad-Ali-AK/Rusty-Shot/releases/latest";
const DEFAULT_SHORTCUT: &str = "Ctrl+Shift+V";
const SHORTCUT_PRESETS: &[&str] = &[
    "Ctrl+Shift+S",
    "Ctrl+Alt+S",
    "Alt+Shift+V",
    "Ctrl+Shift+X",
    "F9",
];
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
const STATUS_ERR: Color32 = Color32::from_rgb(0xF4, 0x70, 0x67);
const STATUS_INFO: Color32 = Color32::from_rgb(0x4C, 0xC2, 0xFF);

const MAIN_WIN_SIZE: Vec2 = Vec2::new(920.0, 620.0);
const MAIN_WIN_MIN_SIZE: Vec2 = Vec2::new(620.0, 420.0);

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

    /// Saves the RGBA buffer directly to PNG without cloning the pixel buffer.
    fn save_png(&self, path: &std::path::Path) -> Result<(), String> {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureMode {
    Region,
    FullScreen,
}

impl CaptureMode {
    fn as_str(self) -> &'static str {
        match self {
            CaptureMode::Region => "region",
            CaptureMode::FullScreen => "fullscreen",
        }
    }

    fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "fullscreen" | "full" | "screen" => CaptureMode::FullScreen,
            _ => CaptureMode::Region,
        }
    }

    fn label(self) -> &'static str {
        match self {
            CaptureMode::Region => "Region Snip",
            CaptureMode::FullScreen => "Full Screen",
        }
    }
}

#[derive(Clone)]
struct AppConfig {
    shortcut: String,
    default_capture_mode: CaptureMode,
    auto_copy_clipboard: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            shortcut: DEFAULT_SHORTCUT.to_owned(),
            default_capture_mode: CaptureMode::Region,
            auto_copy_clipboard: true,
        }
    }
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

    fn load() -> Self {
        let mut cfg = Self::default();
        let Some(path) = Self::path() else {
            return cfg;
        };
        let Ok(content) = std::fs::read_to_string(path) else {
            return cfg;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) else {
            return cfg;
        };
        if let Some(s) = json.get("shortcut").and_then(|v| v.as_str()) {
            if !s.trim().is_empty() {
                cfg.shortcut = s.trim().to_owned();
            }
        }
        if let Some(m) = json.get("default_capture_mode").and_then(|v| v.as_str()) {
            cfg.default_capture_mode = CaptureMode::from_str(m);
        }
        if let Some(b) = json.get("auto_copy_clipboard").and_then(|v| v.as_bool()) {
            cfg.auto_copy_clipboard = b;
        }
        cfg
    }

    fn save(&self) -> Result<(), String> {
        let path = Self::path().ok_or_else(|| "Could not determine config directory".to_owned())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config dir: {e}"))?;
        }
        let json = serde_json::json!({
            "shortcut": self.shortcut,
            "default_capture_mode": self.default_capture_mode.as_str(),
            "auto_copy_clipboard": self.auto_copy_clipboard,
        });
        let text = serde_json::to_string_pretty(&json)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        std::fs::write(&path, text).map_err(|e| format!("Failed to write config: {e}"))
    }
}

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

#[derive(Clone)]
struct FontInfo {
    urdu_font: Option<String>,
    emoji_font: Option<String>,
}

struct TrayBundle {
    tray: TrayIcon,
    id_new_capture: MenuId,
    id_show: MenuId,
    id_autostart: MenuId,
    id_exit: MenuId,
    autostart_item: CheckMenuItem,
}

fn parse_key_code(token: &str) -> Option<(Code, String)> {
    let upper = token.trim().to_ascii_uppercase();
    let code = match upper.as_str() {
        "A" => Code::KeyA,
        "B" => Code::KeyB,
        "C" => Code::KeyC,
        "D" => Code::KeyD,
        "E" => Code::KeyE,
        "F" => Code::KeyF,
        "G" => Code::KeyG,
        "H" => Code::KeyH,
        "I" => Code::KeyI,
        "J" => Code::KeyJ,
        "K" => Code::KeyK,
        "L" => Code::KeyL,
        "M" => Code::KeyM,
        "N" => Code::KeyN,
        "O" => Code::KeyO,
        "P" => Code::KeyP,
        "Q" => Code::KeyQ,
        "R" => Code::KeyR,
        "S" => Code::KeyS,
        "T" => Code::KeyT,
        "U" => Code::KeyU,
        "V" => Code::KeyV,
        "W" => Code::KeyW,
        "X" => Code::KeyX,
        "Y" => Code::KeyY,
        "Z" => Code::KeyZ,
        "0" => Code::Digit0,
        "1" => Code::Digit1,
        "2" => Code::Digit2,
        "3" => Code::Digit3,
        "4" => Code::Digit4,
        "5" => Code::Digit5,
        "6" => Code::Digit6,
        "7" => Code::Digit7,
        "8" => Code::Digit8,
        "9" => Code::Digit9,
        "F1" => Code::F1,
        "F2" => Code::F2,
        "F3" => Code::F3,
        "F4" => Code::F4,
        "F5" => Code::F5,
        "F6" => Code::F6,
        "F7" => Code::F7,
        "F8" => Code::F8,
        "F9" => Code::F9,
        "F10" => Code::F10,
        "F11" => Code::F11,
        "F12" => Code::F12,
        "PRINTSCREEN" | "PRTSC" | "PRTSCN" | "PRINT" | "SNAPSHOT" => {
            return Some((Code::PrintScreen, "PrintScreen".to_owned()));
        }
        "SPACE" => return Some((Code::Space, "Space".to_owned())),
        "INSERT" | "INS" => return Some((Code::Insert, "Insert".to_owned())),
        "DELETE" | "DEL" => return Some((Code::Delete, "Delete".to_owned())),
        "HOME" => return Some((Code::Home, "Home".to_owned())),
        "END" => return Some((Code::End, "End".to_owned())),
        "PAGEUP" | "PGUP" => return Some((Code::PageUp, "PageUp".to_owned())),
        "PAGEDOWN" | "PGDN" => return Some((Code::PageDown, "PageDown".to_owned())),
        "PAUSE" => return Some((Code::Pause, "Pause".to_owned())),
        "BACKQUOTE" | "`" | "GRAVE" => return Some((Code::Backquote, "`".to_owned())),
        _ => return None,
    };
    Some((code, upper))
}

/// Parses a human-readable hotkey like "Ctrl+Shift+S" or "F9" into a `HotKey` and canonical label.
fn parse_hotkey(spec: &str) -> Result<(HotKey, String), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Shortcut cannot be empty.".to_owned());
    }

    let mut mods = Modifiers::empty();
    let mut key_code: Option<(Code, String)> = None;

    for raw in trimmed.split('+') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "shift" => mods |= Modifiers::SHIFT,
            "alt" => mods |= Modifiers::ALT,
            "super" | "win" | "meta" | "cmd" => mods |= Modifiers::SUPER,
            _ => {
                if key_code.is_some() {
                    return Err(format!("Multiple main keys specified near '{token}'."));
                }
                let parsed = parse_key_code(token).ok_or_else(|| {
                    format!("Unsupported key '{token}'. Try A-Z, 0-9, F1-F12, or PrintScreen.")
                })?;
                key_code = Some(parsed);
            }
        }
    }

    let (code, key_label) = key_code
        .ok_or_else(|| "Include a main key (e.g., Ctrl+Shift+S, Alt+Shift+V, or F9).".to_owned())?;

    let mut parts = Vec::with_capacity(5);
    if mods.contains(Modifiers::CONTROL) {
        parts.push("Ctrl".to_owned());
    }
    if mods.contains(Modifiers::ALT) {
        parts.push("Alt".to_owned());
    }
    if mods.contains(Modifiers::SHIFT) {
        parts.push("Shift".to_owned());
    }
    if mods.contains(Modifiers::SUPER) {
        parts.push("Super".to_owned());
    }
    parts.push(key_label);

    let mod_opt = if mods.is_empty() { None } else { Some(mods) };
    Ok((HotKey::new(mod_opt, code), parts.join("+")))
}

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

fn load_app_icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory_with_format(ICON_PNG_BYTES, ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((rgba.into_raw(), w, h))
}

fn configure_fonts(ctx: &Context) -> FontInfo {
    let mut fonts = FontDefinitions::default();

    #[cfg(windows)]
    let urdu_candidates: &[(&str, &str)] = &[
        (
            "NotoNastaliqUrdu",
            r"C:\Windows\Fonts\NotoNastaliqUrdu-Regular.ttf",
        ),
        ("Tahoma", r"C:\Windows\Fonts\tahoma.ttf"),
        ("SegoeUISymbol", r"C:\Windows\Fonts\seguisym.ttf"),
        ("Arial", r"C:\Windows\Fonts\arial.ttf"),
        ("Nirmala", r"C:\Windows\Fonts\Nirmala.ttf"),
    ];

    #[cfg(windows)]
    let emoji_candidates: &[(&str, &str)] = &[
        ("SegoeUIEmoji", r"C:\Windows\Fonts\seguiemj.ttf"),
        ("SegoeUISymbolEmoji", r"C:\Windows\Fonts\seguisym.ttf"),
    ];

    #[cfg(target_os = "linux")]
    let urdu_candidates: &[(&str, &str)] = &[
        (
            "NotoNastaliqUrdu",
            "/usr/share/fonts/truetype/noto/NotoNastaliqUrdu-Regular.ttf",
        ),
        (
            "NotoNaskhArabic",
            "/usr/share/fonts/truetype/noto/NotoNaskhArabic-Regular.ttf",
        ),
        (
            "NotoSansArabic",
            "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf",
        ),
        (
            "DejaVuSans",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ),
        (
            "FreeSans",
            "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
        ),
    ];

    #[cfg(target_os = "linux")]
    let emoji_candidates: &[(&str, &str)] = &[
        (
            "NotoColorEmoji",
            "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
        ),
        (
            "NotoEmoji",
            "/usr/share/fonts/truetype/noto/NotoEmoji-Regular.ttf",
        ),
        (
            "Symbola",
            "/usr/share/fonts/truetype/ancient-scripts/Symbola_hint.ttf",
        ),
    ];

    #[cfg(not(any(windows, target_os = "linux")))]
    let urdu_candidates: &[(&str, &str)] = &[];
    #[cfg(not(any(windows, target_os = "linux")))]
    let emoji_candidates: &[(&str, &str)] = &[];

    let mut loaded_urdu = None;
    for (name, path) in urdu_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert((*name).to_owned(), FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push((*name).to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push((*name).to_owned());
            loaded_urdu = Some((*name).to_owned());
            break;
        }
    }

    let mut loaded_emoji = None;
    for (name, path) in emoji_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert((*name).to_owned(), FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push((*name).to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push((*name).to_owned());
            loaded_emoji = Some((*name).to_owned());
            break;
        }
    }

    ctx.set_fonts(fonts);
    FontInfo {
        urdu_font: loaded_urdu,
        emoji_font: loaded_emoji,
    }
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
        }) + 24.0,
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
        }) + 20.0,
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

fn setup_tray(autostart_checked: bool, shortcut_label: &str) -> Result<TrayBundle, String> {
    #[cfg(target_os = "linux")]
    {
        gtk::init().map_err(|e| format!("Failed to initialize GTK for tray icon: {e}"))?;
    }

    let (rgba, w, h) =
        load_app_icon_rgba().ok_or_else(|| "Failed to decode embedded icon.png".to_owned())?;
    let icon =
        tray_icon::Icon::from_rgba(rgba, w, h).map_err(|e| format!("Invalid tray icon: {e}"))?;

    let menu = Menu::new();
    let new_capture = MenuItem::new("New Capture", true, None);
    let show_item = MenuItem::new("Show Rusty Shot", true, None);
    let autostart_item = CheckMenuItem::new("Start on Login", true, autostart_checked, None);
    let sep = PredefinedMenuItem::separator();
    let exit_item = MenuItem::new("Exit", true, None);

    menu.append(&new_capture)
        .map_err(|e| format!("Tray menu error: {e}"))?;
    menu.append(&show_item)
        .map_err(|e| format!("Tray menu error: {e}"))?;
    menu.append(&autostart_item)
        .map_err(|e| format!("Tray menu error: {e}"))?;
    menu.append(&sep)
        .map_err(|e| format!("Tray menu error: {e}"))?;
    menu.append(&exit_item)
        .map_err(|e| format!("Tray menu error: {e}"))?;

    let id_new_capture = new_capture.id().clone();
    let id_show = show_item.id().clone();
    let id_autostart = autostart_item.id().clone();
    let id_exit = exit_item.id().clone();

    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip(format!("{APP_NAME} ({shortcut_label})"))
        .with_menu(Box::new(menu))
        .build()
        .map_err(|e| format!("Failed to create tray icon: {e}"))?;

    Ok(TrayBundle {
        tray,
        id_new_capture,
        id_show,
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

fn suggested_filename() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("rusty-shot-{secs}.png")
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

fn spawn_update_check() -> Receiver<UpdateMessage> {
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

            let json: serde_json::Value =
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

        let msg = result.unwrap_or_else(UpdateMessage::Error);
        let _ = tx.send(msg);
    });
    rx
}

struct RustyShotApp {
    // Persistent configuration
    config: AppConfig,

    // Kept alive so Linux X11 clipboard ownership persists across captures
    clipboard: Option<Clipboard>,

    // Capture & preview state
    current_capture: Option<CapturedImage>,
    preview_texture: Option<TextureHandle>,
    app_icon_texture: Option<TextureHandle>,

    // Region snip overlay state
    overlay_active: bool,
    overlay_capture: Option<CapturedImage>,
    overlay_texture: Option<TextureHandle>,
    overlay_restore_on_cancel: bool,
    drag_start: Option<Pos2>,
    drag_current: Option<Pos2>,

    // Delayed capture trigger (lets window hide before screenshot)
    pending_capture: Option<PendingCapture>,

    // Window / tray / hotkey state
    hidden_to_tray: bool,
    quitting: bool,
    tray: Option<TrayBundle>,
    hotkey_manager: Option<GlobalHotKeyManager>,
    active_hotkey: Option<HotKey>,
    hotkey_label: String,
    hotkey_active: bool,
    hotkey_error: Option<String>,
    shortcut_input: String,

    // Synced auto-start setting
    autostart_enabled: bool,

    // Dialogs & update check
    show_about: bool,
    show_help: bool,
    update_state: UpdateState,
    update_rx: Option<Receiver<UpdateMessage>>,

    // Status bar & diagnostics
    status_text: String,
    status_level: StatusLevel,
    font_info: FontInfo,
}

impl RustyShotApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_win10_dark_theme(&cc.egui_ctx);
        let font_info = configure_fonts(&cc.egui_ctx);

        let config = AppConfig::load();
        let autostart_enabled = autostart::is_enabled();

        let tray = match setup_tray(autostart_enabled, &config.shortcut) {
            Ok(t) => Some(t),
            Err(e) => {
                eprintln!("[Rusty Shot] Tray icon unavailable: {e}");
                None
            }
        };

        let clipboard = Clipboard::new().ok();

        let app_icon_texture = load_app_icon_rgba().map(|(rgba, w, h)| {
            let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            cc.egui_ctx
                .load_texture("app_icon", color_img, TextureOptions::LINEAR)
        });

        let shortcut_input = config.shortcut.clone();
        let hotkey_manager = GlobalHotKeyManager::new().ok();

        let mut app = Self {
            config,
            clipboard,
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
            hotkey_manager,
            active_hotkey: None,
            hotkey_label: shortcut_input.clone(),
            hotkey_active: false,
            hotkey_error: None,
            shortcut_input,
            autostart_enabled,
            show_about: false,
            show_help: false,
            update_state: UpdateState::Idle,
            update_rx: None,
            status_text: String::new(),
            status_level: StatusLevel::Info,
            font_info,
        };

        let initial_shortcut = app.config.shortcut.clone();
        app.register_shortcut(&initial_shortcut, false);
        app
    }

    fn set_status(&mut self, level: StatusLevel, text: impl Into<String>) {
        self.status_level = level;
        self.status_text = text.into();
    }

    fn persist_config(&mut self) {
        if let Err(e) = self.config.save() {
            self.set_status(StatusLevel::Error, format!("Could not save settings: {e}"));
        }
    }

    fn update_tray_tooltip(&self) {
        if let Some(tray) = &self.tray {
            let _ = tray
                .tray
                .set_tooltip(Some(format!("{APP_NAME} ({})", self.hotkey_label)));
        }
    }

    /// Registers or overwrites the active global shortcut and optionally persists it.
    fn register_shortcut(&mut self, spec: &str, save_to_disk: bool) {
        let parsed = parse_hotkey(spec);
        let (new_hotkey, canonical) = match parsed {
            Ok(pair) => pair,
            Err(err) => {
                self.hotkey_error = Some(err.clone());
                if !self.hotkey_active {
                    self.set_status(StatusLevel::Error, format!("Invalid shortcut: {err}"));
                } else {
                    self.set_status(StatusLevel::Error, err);
                }
                return;
            }
        };

        let Some(manager) = self.hotkey_manager.as_ref() else {
            let msg = "Global hotkey manager unavailable on this session.".to_owned();
            self.hotkey_active = false;
            self.hotkey_error = Some(msg.clone());
            self.hotkey_label = canonical.clone();
            self.shortcut_input = canonical;
            self.set_status(
                StatusLevel::Error,
                format!("{msg} Try a shortcut override in Help & Settings."),
            );
            return;
        };

        // Try registering the new hotkey first; unregister old only if different.
        if let Some(old) = self.active_hotkey {
            let _ = manager.unregister(old);
        }

        match manager.register(new_hotkey) {
            Ok(()) => {
                self.active_hotkey = Some(new_hotkey);
                self.hotkey_active = true;
                self.hotkey_error = None;
                self.hotkey_label = canonical.clone();
                self.shortcut_input = canonical.clone();
                self.config.shortcut = canonical.clone();
                self.update_tray_tooltip();
                if save_to_disk {
                    self.persist_config();
                }
                self.set_status(
                    if save_to_disk {
                        StatusLevel::Success
                    } else {
                        StatusLevel::Info
                    },
                    format!(
                        "Shortcut {canonical} active — captures {} & copies to clipboard.",
                        self.config.default_capture_mode.label()
                    ),
                );
            }
            Err(e) => {
                // Attempt to restore previous hotkey if user tried overwriting with an occupied key.
                let err_msg = format!("Cannot register {canonical}: {e}");
                self.hotkey_active = false;
                self.active_hotkey = None;
                self.hotkey_error = Some(err_msg.clone());
                self.hotkey_label = canonical.clone();
                self.shortcut_input = canonical;
                self.update_tray_tooltip();
                self.set_status(
                    StatusLevel::Error,
                    format!(
                        "{err_msg} — open Help & Settings to override it."
                    ),
                );
            }
        }
    }

    fn copy_to_clipboard(&mut self, img: &CapturedImage) -> Result<(), String> {
        if self.clipboard.is_none() {
            self.clipboard = Some(
                Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?,
            );
        }
        let clipboard = self.clipboard.as_mut().unwrap();
        let data = ImageData {
            width: img.width as usize,
            height: img.height as usize,
            bytes: std::borrow::Cow::Borrowed(&img.rgba),
        };
        if let Err(first_err) = clipboard.set_image(data) {
            // Retry once with a fresh clipboard handle in case the display server reconnected.
            self.clipboard = Clipboard::new().ok();
            if let Some(cb) = self.clipboard.as_mut() {
                let retry_data = ImageData {
                    width: img.width as usize,
                    height: img.height as usize,
                    bytes: std::borrow::Cow::Borrowed(&img.rgba),
                };
                return cb
                    .set_image(retry_data)
                    .map_err(|e| format!("Clipboard copy failed: {e}"));
            }
            return Err(format!("Clipboard copy failed: {first_err}"));
        }
        Ok(())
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

    fn hide_to_tray(&mut self, ctx: &Context) {
        if self.tray.is_some() {
            self.hidden_to_tray = true;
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
        });
        ctx.request_repaint_after(delay);
    }

    fn execute_pending_capture(&mut self, ctx: &Context, pending: PendingCapture) {
        match capture_primary_screen() {
            Ok(captured) => match pending.mode {
                CaptureMode::FullScreen => {
                    self.finalize_capture(ctx, captured);
                }
                CaptureMode::Region => {
                    let color_img = captured.to_color_image();
                    let tex = ctx.load_texture("overlay_bg", color_img, TextureOptions::LINEAR);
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
            },
            Err(e) => {
                self.set_status(StatusLevel::Error, e);
                self.show_main_window(ctx);
            }
        }
    }

    fn finalize_capture(&mut self, ctx: &Context, img: CapturedImage) {
        let w = img.width;
        let h = img.height;
        let tex = ctx.load_texture("preview", img.to_color_image(), TextureOptions::LINEAR);

        let status = if self.config.auto_copy_clipboard {
            match self.copy_to_clipboard(&img) {
                Ok(()) => (
                    StatusLevel::Success,
                    format!("Captured {w} × {h} px — auto-saved to clipboard."),
                ),
                Err(e) => (
                    StatusLevel::Error,
                    format!("Captured {w} × {h} px, clipboard failed: {e}"),
                ),
            }
        } else {
            (
                StatusLevel::Info,
                format!("Captured {w} × {h} px (auto-copy disabled)."),
            )
        };

        self.current_capture = Some(img);
        self.preview_texture = Some(tex);
        self.set_status(status.0, status.1);
        self.show_main_window(ctx);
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

    fn save_current_png(&mut self) {
        let Some(img) = &self.current_capture else {
            return;
        };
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

    fn copy_current_to_clipboard(&mut self) {
        let Some(img) = self.current_capture.clone() else {
            return;
        };
        match self.copy_to_clipboard(&img) {
            Ok(()) => self.set_status(
                StatusLevel::Success,
                format!("Copied {} × {} px to clipboard.", img.width, img.height),
            ),
            Err(e) => self.set_status(StatusLevel::Error, e),
        }
    }

    fn poll_background_events(&mut self, ctx: &Context) {
        #[cfg(target_os = "linux")]
        {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        }

        // Poll tray icon left-clicks
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if !self.overlay_active {
                    self.show_main_window(ctx);
                }
            }
        }

        // Poll tray context menu events
        let mut clicked_new_capture = false;
        let mut clicked_show = false;
        let mut toggled_autostart: Option<bool> = None;
        let mut clicked_exit = false;

        if let Some(tray) = &self.tray {
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if event.id == tray.id_new_capture {
                    clicked_new_capture = true;
                } else if event.id == tray.id_show {
                    clicked_show = true;
                } else if event.id == tray.id_autostart {
                    toggled_autostart = Some(tray.autostart_item.is_checked());
                } else if event.id == tray.id_exit {
                    clicked_exit = true;
                }
            }
        }

        if clicked_exit {
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if clicked_show {
            self.show_main_window(ctx);
        }
        if let Some(new_state) = toggled_autostart {
            self.set_autostart(new_state);
        }
        if clicked_new_capture {
            self.trigger_capture(ctx, self.config.default_capture_mode, false);
        }

        // Poll global shortcut (triggers configured default capture mode)
        let active_id = self.active_hotkey.map(|hk| hk.id());
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if active_id == Some(event.id) && event.state == HotKeyState::Pressed {
                self.trigger_capture(ctx, self.config.default_capture_mode, true);
            }
        }

        // Poll non-blocking GitHub update check
        if let Some(rx) = &self.update_rx {
            if let Ok(msg) = rx.try_recv() {
                match msg {
                    UpdateMessage::UpToDate { version } => {
                        self.update_state = UpdateState::UpToDate { version };
                    }
                    UpdateMessage::Available { latest, url } => {
                        self.update_state = UpdateState::Available { latest, url };
                    }
                    UpdateMessage::Error(err) => {
                        self.update_state = UpdateState::Error(err);
                    }
                }
                self.update_rx = None;
            }
        }
    }

    fn draw_overlay(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let screen_rect = ui.max_rect();

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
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
                        self.overlay_active = false;
                        self.overlay_capture = None;
                        self.overlay_texture = None;
                        self.drag_start = None;
                        self.drag_current = None;
                        self.finalize_capture(&ctx, cropped);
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
                    ui.spacing_mut().item_spacing.x = 8.0;

                    if let Some(icon) = &self.app_icon_texture {
                        ui.image((icon.id(), Vec2::splat(22.0)));
                    }
                    ui.label(
                        RichText::new(APP_NAME)
                            .size(15.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(4.0);

                    if accent_button(ui, "Region Snip").clicked() {
                        self.trigger_capture(&ctx, CaptureMode::Region, false);
                    }
                    if accent_button(ui, "Full Screen").clicked() {
                        self.trigger_capture(&ctx, CaptureMode::FullScreen, false);
                    }

                    ui.add_space(4.0);
                    let has_capture = self.current_capture.is_some();
                    if toolbar_button(ui, "Save As (PNG)", has_capture).clicked() {
                        self.save_current_png();
                    }
                    if toolbar_button(ui, "Copy", has_capture).clicked() {
                        self.copy_current_to_clipboard();
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if toolbar_button(ui, "About", true).clicked() {
                            self.show_about = true;
                        }
                        if toolbar_button(ui, "Settings / Help", true).clicked() {
                            self.show_help = true;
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
                        let mode_short = self.config.default_capture_mode.label();
                        let shortcut_badge = if self.hotkey_active {
                            format!("Shortcut: {} ({mode_short})", self.hotkey_label)
                        } else {
                            format!("Shortcut: {} (inactive — click to fix)", self.hotkey_label)
                        };
                        let badge_color = if self.hotkey_active {
                            STATUS_INFO
                        } else {
                            STATUS_ERR
                        };
                        let resp = ui.add(
                            egui::Label::new(
                                RichText::new(shortcut_badge).size(12.0).color(badge_color),
                            )
                            .sense(Sense::click()),
                        );
                        if resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("Click to customize shortcut & capture mode")
                            .clicked()
                        {
                            self.show_help = true;
                        }
                        if let Some(cap) = &self.current_capture {
                            ui.label(
                                RichText::new(format!("{} × {} px  |", cap.width, cap.height))
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                        }
                    });
                });
            });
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
                        ui.add_space((ui.available_height() * 0.24).max(16.0));
                        EguiFrame::NONE
                            .fill(BG_DARK)
                            .stroke(Stroke::new(1.0, BORDER_COLOR))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(36, 28))
                            .show(ui, |ui| {
                                ui.set_max_width(440.0);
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
                                            "Press {} anywhere for {} (auto-copied to clipboard),\nor choose a capture mode below.",
                                            self.hotkey_label,
                                            self.config.default_capture_mode.label()
                                        ))
                                        .size(13.0)
                                        .color(TEXT_SECONDARY),
                                    );
                                    ui.add_space(18.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(64.0);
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
                                    });
                                    ui.add_space(12.0);
                                    if !self.hotkey_active {
                                        ui.label(
                                            RichText::new(format!(
                                                "Shortcut {} is inactive — open Settings / Help to overwrite it.",
                                                self.hotkey_label
                                            ))
                                            .size(11.5)
                                            .color(STATUS_ERR),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(
                                                "Captures are copied to your clipboard automatically.",
                                            )
                                            .size(11.5)
                                            .color(TEXT_MUTED),
                                        );
                                    }
                                });
                            });
                    });
                }
            });
    }

    fn draw_about_dialog(&mut self, ctx: &Context) {
        if !self.show_about {
            return;
        }
        let mut open = self.show_about;
        egui::Window::new("About Rusty Shot")
            .id(Id::new("about_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(380.0, 300.0))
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
                        RichText::new(format!("Version {APP_VERSION}"))
                            .size(13.0)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(10.0);

                    ui.label(
                        RichText::new("Free Palestine")
                            .size(15.0)
                            .strong()
                            .color(STATUS_OK),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Made with Love \u{1F1F5}\u{1F1F0}")
                            .size(14.0)
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("احمد / Ahmed")
                            .size(16.0)
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(12.0);

                    ui.hyperlink_to(
                        RichText::new(GITHUB_REPO_URL).size(12.5).color(STATUS_INFO),
                        GITHUB_REPO_URL,
                    );

                    ui.add_space(12.0);
                    let urdu_status = self
                        .font_info
                        .urdu_font
                        .as_deref()
                        .unwrap_or("system default");
                    let emoji_status = self
                        .font_info
                        .emoji_font
                        .as_deref()
                        .unwrap_or("system default");
                    ui.label(
                        RichText::new(format!("Fonts: Urdu={urdu_status} • Emoji={emoji_status}"))
                            .size(10.5)
                            .color(TEXT_MUTED),
                    );
                });
                ui.add_space(6.0);
            });
        self.show_about = open;
    }

    fn draw_help_dialog(&mut self, ctx: &Context) {
        if !self.show_help {
            return;
        }
        let mut open = self.show_help;
        let mut toggle_changed: Option<bool> = None;
        let mut apply_shortcut_spec: Option<String> = None;
        let mut config_dirty = false;

        egui::Window::new("Help & Settings")
            .id(Id::new("help_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(510.0)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;

                // --- Shortcut Override ---
                ui.label(
                    RichText::new("Global Shortcut (Manual Override)")
                        .size(13.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                let state_text = if self.hotkey_active {
                    format!("Active: {}", self.hotkey_label)
                } else {
                    format!("Inactive: {}", self.hotkey_label)
                };
                let state_color = if self.hotkey_active {
                    STATUS_OK
                } else {
                    STATUS_ERR
                };
                ui.label(RichText::new(state_text).size(12.0).color(state_color));
                if let Some(err) = &self.hotkey_error {
                    ui.label(RichText::new(err).size(11.5).color(STATUS_ERR));
                }

                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.shortcut_input)
                            .hint_text("e.g. Ctrl+Shift+S, Ctrl+Alt+S, F9")
                            .desired_width(240.0),
                    );
                    if accent_button(ui, "Apply Shortcut").clicked() {
                        apply_shortcut_spec = Some(self.shortcut_input.clone());
                    }
                    if toolbar_button(ui, "Retry", true).clicked() {
                        apply_shortcut_spec = Some(self.shortcut_input.clone());
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Presets:").size(11.5).color(TEXT_MUTED));
                    for preset in SHORTCUT_PRESETS {
                        if ui.small_button(*preset).clicked() {
                            self.shortcut_input = (*preset).to_owned();
                            apply_shortcut_spec = Some((*preset).to_owned());
                        }
                    }
                });

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                // --- Default Capture Mode for Shortcut ---
                ui.label(
                    RichText::new("Default Shortcut Capture Mode")
                        .size(13.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.horizontal(|ui| {
                    if ui
                        .radio_value(
                            &mut self.config.default_capture_mode,
                            CaptureMode::Region,
                            "Region Snip (click-and-drag overlay)",
                        )
                        .changed()
                    {
                        config_dirty = true;
                    }
                    if ui
                        .radio_value(
                            &mut self.config.default_capture_mode,
                            CaptureMode::FullScreen,
                            "Full Screen",
                        )
                        .changed()
                    {
                        config_dirty = true;
                    }
                });
                if ui
                    .checkbox(
                        &mut self.config.auto_copy_clipboard,
                        "Automatically copy screenshots to clipboard (no manual save click needed)",
                    )
                    .changed()
                {
                    config_dirty = true;
                }

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                // --- Startup ---
                ui.label(
                    RichText::new("Startup")
                        .size(13.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                let mut checked = self.autostart_enabled;
                if ui
                    .checkbox(&mut checked, "Start on Login (synced with tray menu)")
                    .changed()
                {
                    toggle_changed = Some(checked);
                }

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                // --- Quick Help ---
                help_section(
                    ui,
                    "How It Works",
                    "Closing or minimizing hides Rusty Shot to the system tray. Trigger captures anytime using your active shortcut or tray menu. Every capture is previewed and automatically copied to your clipboard when enabled; use Save As (PNG) to export a file.",
                );

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                // --- Updates ---
                ui.label(
                    RichText::new("Updates")
                        .size(13.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.horizontal(|ui| {
                    let is_checking = matches!(self.update_state, UpdateState::Checking);
                    if toolbar_button(
                        ui,
                        if is_checking {
                            "Checking..."
                        } else {
                            "Check for Updates"
                        },
                        !is_checking,
                    )
                    .clicked()
                    {
                        self.update_state = UpdateState::Checking;
                        self.update_rx = Some(spawn_update_check());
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

        if let Some(spec) = apply_shortcut_spec {
            self.register_shortcut(&spec, true);
        }
        if config_dirty {
            self.persist_config();
            self.set_status(
                StatusLevel::Success,
                format!(
                    "Settings saved — shortcut mode: {}, auto-copy: {}.",
                    self.config.default_capture_mode.label(),
                    if self.config.auto_copy_clipboard {
                        "on"
                    } else {
                        "off"
                    }
                ),
            );
        }
        if let Some(new_val) = toggle_changed {
            self.set_autostart(new_val);
        }
        self.show_help = open;
    }
}

fn help_section(ui: &mut Ui, title: &str, body: &str) {
    ui.label(RichText::new(title).size(13.5).strong().color(TEXT_PRIMARY));
    ui.label(RichText::new(body).size(12.5).color(TEXT_SECONDARY));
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

        // Adaptive polling interval to minimize idle CPU/battery usage.
        let interval = if self.update_rx.is_some() {
            Duration::from_millis(50)
        } else if self.hidden_to_tray {
            Duration::from_millis(200)
        } else {
            Duration::from_millis(120)
        };
        ctx.request_repaint_after(interval);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if self.overlay_active {
            self.draw_overlay(ui);
            return;
        }

        self.draw_toolbar(ui);
        self.draw_status_bar(ui);
        self.draw_preview_area(ui);

        let ctx = ui.ctx().clone();
        self.draw_about_dialog(&ctx);
        self.draw_help_dialog(&ctx);
    }
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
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

    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(RustyShotApp::new(cc)))),
    )
}
