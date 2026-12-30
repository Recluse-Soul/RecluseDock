use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const APP_DIR_NAME: &str = "RecluseDock";
pub const CONFIG_FILE: &str = "config.json";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// "a" = integrated bottom bar, "b" = top status bar + bottom search/dock
    pub mode: String,
    /// "full" = edge-to-edge bar, "capsule" = content-width pill
    pub bar_form: String,
    pub take_over_taskbar: bool,
    pub icon_size: f64,
    pub show_running_dot: bool,
    pub show_labels: bool,
    pub hover_preview: bool,
    pub hover_zoom: bool,
    pub auto_hide: bool,
    pub theme: String,
    pub search_files: bool,
    pub search_content: bool,
    pub clock_seconds: bool,
    /// When the app is opened through the tray, keep the dock visible.
    pub hide_in_fullscreen: bool,
    /// Show the built-in experimental tray mirror.
    pub tray_mirror: bool,
    /// Optional extra search roots (directories).
    #[serde(default)]
    pub search_roots: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: "a".into(),
            bar_form: "full".into(),
            take_over_taskbar: false,
            icon_size: 44.0,
            show_running_dot: true,
            show_labels: false,
            hover_preview: true,
            hover_zoom: true,
            auto_hide: false,
            theme: "light".into(),
            search_files: true,
            search_content: true,
            clock_seconds: false,
            hide_in_fullscreen: true,
            tray_mirror: true,
            search_roots: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub path: String,
    pub name: String,
    /// "app" | "folder" | "file"
    pub kind: String,
    /// Resolved executable path for .lnk / launcher shortcuts, used for window matching.
    #[serde(default)]
    pub exe: Option<String>,
    /// Optional custom icon image (not fully wired yet, reserved).
    #[serde(default)]
    pub icon_path: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub settings: Settings,
    pub pinned: Vec<Entry>,
    pub drawer: Vec<Entry>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            settings: Settings::default(),
            pinned: Vec::new(),
            drawer: Vec::new(),
        }
    }
}

pub fn appdata_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    // RecluseBoard (the previous .NET app) already owns %LOCALAPPDATA%\RecluseDock.
    // Keep this new Rust implementation in its own subfolder so the two never
    // read or overwrite each other's configuration and journals.
    let dir = base.join(APP_DIR_NAME).join("Harmony");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    appdata_dir().join(CONFIG_FILE)
}

pub fn load() -> Config {
    let path = config_path();
    let primary = fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Config>(&text).ok());
    let cfg = primary.or_else(|| {
        fs::read_to_string(path.with_extension("json.bak"))
            .ok()
            .and_then(|text| serde_json::from_str::<Config>(&text).ok())
    });
    let mut cfg = cfg.unwrap_or_default();
    normalize(&mut cfg);
    cfg
}

pub fn save(cfg: &Config) -> Result<(), String> {
    let dir = appdata_dir();
    let path = dir.join(CONFIG_FILE);
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let tmp = dir.join("config.json.tmp");
    fs::write(&tmp, json.as_bytes()).map_err(|e| format!("写入配置失败: {e}"))?;
    if path.exists() {
        let _ = fs::copy(&path, path.with_extension("json.bak"));
    }
    fs::rename(&tmp, &path).map_err(|e| format!("替换配置失败: {e}"))?;
    Ok(())
}

fn normalize_string_list(list: &mut Vec<Entry>) {
    let mut seen = std::collections::HashSet::new();
    list.retain(|e| {
        if e.path.trim().is_empty() {
            return false;
        }
        seen.insert(e.path.to_lowercase())
    });
    for e in list.iter_mut() {
        if e.name.trim().is_empty() {
            e.name = name_for_path(&e.path);
        }
        if e.kind.is_empty() {
            e.kind = kind_for_path(&e.path).to_string();
        }
        if e.id.is_empty() {
            e.id = make_id(&e.path, "item");
        }
    }
}

pub fn normalize(cfg: &mut Config) {
    cfg.version = 1;
    if cfg.settings.mode != "a" && cfg.settings.mode != "b" {
        cfg.settings.mode = "a".into();
    }
    if cfg.settings.bar_form != "full" && cfg.settings.bar_form != "capsule" {
        cfg.settings.bar_form = "full".into();
    }
    if !matches!(cfg.settings.theme.as_str(), "light" | "dark") {
        cfg.settings.theme = "light".into();
    }
    cfg.settings.icon_size = cfg.settings.icon_size.clamp(28.0, 72.0);
    normalize_string_list(&mut cfg.pinned);
    normalize_string_list(&mut cfg.drawer);
}

pub fn make_id(path: &str, salt: &str) -> String {
    let mut hasher = DefaultHasher::new();
    salt.hash(&mut hasher);
    path.hash(&mut hasher);
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
        .hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

pub fn name_for_path(path: &str) -> String {
    let p = Path::new(path);
    p.file_stem()
        .or_else(|| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string())
}

pub fn kind_for_path(path: &str) -> &'static str {
    if Path::new(path).is_dir() {
        return "folder";
    }
    let ext = Path::new(path)
        .extension()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "exe" | "lnk" | "url" | "appref-ms" | "bat" | "cmd" | "msc" => "app",
        _ => "file",
    }
}

pub fn make_entry(path: &str, exe: Option<String>) -> Entry {
    Entry {
        id: make_id(path, "entry"),
        path: path.to_string(),
        name: name_for_path(path),
        kind: kind_for_path(path).to_string(),
        exe,
        icon_path: None,
    }
}


