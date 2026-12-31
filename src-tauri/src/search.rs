use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use walkdir::{DirEntry, WalkDir};

pub const MAX_RESULTS: usize = 80;
pub const MAX_CONTENT_BYTES: u64 = 512 * 1024;
pub const SEARCH_TIME_LIMIT: Duration = Duration::from_secs(12);

#[derive(Serialize, Clone, Debug)]
pub struct SearchHit {
    pub name: String,
    pub path: String,
    /// "app" | "folder" | "file"
    pub kind: String,
    /// Where the hit came from / why it matched.
    pub detail: String,
    /// "name" | "content" | "app"
    pub matched: String,
    /// A short snippet around a content match.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

#[derive(Default)]
pub struct SearchCtl {
    latest: AtomicU64,
}

impl SearchCtl {
    pub fn set_current(&self, id: u64) {
        self.latest.store(id, Ordering::SeqCst);
    }
    pub fn cancel_all(&self) -> u64 {
        self.latest.fetch_add(1, Ordering::SeqCst) + 1
    }
    fn is_current(&self, id: u64) -> bool {
        self.latest.load(Ordering::SeqCst) == id
    }
}

#[derive(Clone)]
struct IndexedApp {
    name_lower: String,
    name: String,
    path: String,
    /// Lower-case alternate names (shortcut target / executable stem) used to
    /// match localized shortcuts by their real executable name.
    aliases: Vec<String>,
}

static APP_INDEX: OnceLock<std::sync::Mutex<Vec<IndexedApp>>> = OnceLock::new();

fn index_lock() -> &'static std::sync::Mutex<Vec<IndexedApp>> {
    APP_INDEX.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).map(PathBuf::from)
}

fn start_menu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(p) = env_path("APPDATA") {
        roots.push(p.join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    if let Some(p) = env_path("PROGRAMDATA") {
        roots.push(p.join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    roots
}

/// Build the application index (Start Menu shortcuts, a few desktop launchers).
/// Runs on the caller's thread; call from a background thread at startup.
pub fn warm_app_index() {
    let mut apps: Vec<IndexedApp> = Vec::new();
    let mut seen = HashSet::new();
    let mut seen_names: HashMap<String, usize> = HashMap::new();
    // "Get-StartApps" covers Store/UWP apps and shell-registered Win32 apps that
    // have no .lnk under the Start Menu Programs folder on Windows 11. It runs
    // once on the background warm-up thread (about a second).
    for app in start_apps_via_powershell() {
        if seen_names.contains_key(&app.name_lower) {
            continue;
        }
        seen.insert(app.path.to_lowercase());
        seen_names.insert(app.name_lower.clone(), apps.len());
        apps.push(app);
    }
    let mut roots = start_menu_roots();
    if let Some(desktop) = env_path("USERPROFILE").map(|p| p.join("Desktop")) {
        roots.push(desktop);
    }
    if let Some(public_desktop) = env_path("PUBLIC").map(|p| p.join("Desktop")) {
        roots.push(public_desktop);
    }

    for root in roots {
        if !root.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&root)
            .max_depth(5)
            .into_iter()
            .filter_entry(keep_entry)
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "lnk" | "url" | "exe" | "appref-ms" | "bat" | "cmd") {
                continue;
            }
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.trim().is_empty() {
                continue;
            }
            let path_str = path.to_string_lossy().to_string();
            let name_lower = name.to_lowercase();
            if !seen.insert(path_str.to_lowercase()) {
                continue;
            }
            let mut aliases = Vec::new();
            if ext == "lnk" {
                if let Some(target) = crate::win32::resolve_shortcut(&path_str) {
                    if let Some(stem) = Path::new(&target).file_stem() {
                        let s = stem.to_string_lossy().to_lowercase();
                        if s.len() >= 2 && s != name_lower && !aliases.contains(&s) {
                            aliases.push(s);
                        }
                    }
                }
            } else if matches!(ext.as_str(), "exe" | "bat" | "cmd" | "appref-ms") {
                if let Some(stem) = path.file_stem() {
                    let s = stem.to_string_lossy().to_lowercase();
                    if s.len() >= 2 && s != name_lower && !aliases.contains(&s) {
                        aliases.push(s);
                    }
                }
            }
            if let Some(&idx) = seen_names.get(&name_lower) {
                for a in aliases {
                    if !apps[idx].aliases.contains(&a) {
                        apps[idx].aliases.push(a);
                    }
                }
                continue;
            }
            seen_names.insert(name_lower.clone(), apps.len());
            apps.push(IndexedApp {
                name_lower,
                name,
                path: path_str,
                aliases,
            });
        }
    }
    apps.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));
    apps.dedup_by(|a, b| a.path.eq_ignore_ascii_case(&b.path));
    if let Ok(mut guard) = index_lock().lock() {
        *guard = apps;
    }
}

/// Derive searchable aliases from a Start Apps AppID: executable stems for
/// path-based entries and the meaningful tail of AUMIDs (e.g. Feishu, WindowsCalculator).
fn alias_from_appid(appid: &str, is_file_path: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: &str| {
        let s = s.trim().trim_matches('"').to_lowercase();
        if s.len() >= 2 && !out.contains(&s) {
            out.push(s);
        }
    };
    if is_file_path {
        if let Some(stem) = Path::new(appid).file_stem() {
            push(&stem.to_string_lossy());
        }
        return out;
    }
    if let Some((_, tail)) = appid.rsplit_once('\\') {
        if let Some(stem) = Path::new(tail).file_stem() {
            push(&stem.to_string_lossy());
        }
        return out;
    }
    let base = appid.split('!').next().unwrap_or(appid);
    let base = base.split('_').next().unwrap_or(base);
    if let Some(seg) = base.rsplit('.').next() {
        push(seg);
    }
    out
}

fn start_apps_via_powershell() -> Vec<IndexedApp> {
    let script = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; \
                  $OutputEncoding=[System.Text.Encoding]::UTF8; \
                  Get-StartApps | ConvertTo-Json -Compress";
    let output = match Command::new("powershell.exe")
        .args(["-NoProfile", "-NoLogo", "-NonInteractive", "-Command", script])
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let text = text.trim().trim_start_matches('\u{feff}');
    let parsed: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let items: Vec<&serde_json::Value> = match parsed.as_array() {
        Some(arr) => arr.iter().collect(),
        None => vec![&parsed],
    };
    let mut apps = Vec::new();
    for item in items {
        let name = item.get("Name").and_then(|v| v.as_str()).unwrap_or("").trim();
        let appid = item.get("AppID").and_then(|v| v.as_str()).unwrap_or("").trim();
        if name.is_empty() || appid.is_empty() {
            continue;
        }
        // Some Win32 start entries expose the executable path itself as AppID;
        // others expose a shell AppID that only resolves through AppsFolder.
        let is_file_path = appid.as_bytes().get(1) == Some(&b':');
        let path = if is_file_path {
            appid.to_string()
        } else {
            format!("shell:AppsFolder\\{}", appid)
        };
        let name_lower = name.to_lowercase();
        let mut aliases = alias_from_appid(appid, is_file_path);
        aliases.retain(|a| a.len() >= 2 && *a != name_lower);
        apps.push(IndexedApp {
            name_lower,
            name: name.to_string(),
            path,
            aliases,
        });
    }
    apps
}

fn app_match_rank(app: &IndexedApp, tokens: &[String], joined: &str) -> Option<u8> {
    if tokens.iter().all(|t| app.name_lower.contains(t)) {
        return Some(if app.name_lower == joined {
            0
        } else if app.name_lower.starts_with(&tokens[0]) {
            1
        } else {
            2
        });
    }
    if app
        .aliases
        .iter()
        .any(|alias| tokens.iter().all(|t| alias.contains(t)))
    {
        return Some(3);
    }
    None
}

pub fn search_apps(query: &str, limit: usize) -> Vec<SearchHit> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return Vec::new();
    }
    let joined = tokens.join(" ");
    let guard = match index_lock().lock() {
        Ok(g) => g,
        Err(_) => return Vec::new(),
    };
    let mut scored: Vec<(u8, usize, &IndexedApp)> = Vec::new();
    for app in guard.iter() {
        let Some(rank) = app_match_rank(app, &tokens, &joined) else {
            continue;
        };
        scored.push((rank, app.name.len(), app));
    }
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, _, app)| SearchHit {
            name: app.name.clone(),
            path: app.path.clone(),
            kind: "app".into(),
            detail: "应用".into(),
            matched: "app".into(),
            snippet: None,
        })
        .collect()
}

/// WalkDir filter_entry: return true to descend / keep the entry.
fn keep_entry(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return true;
    }
    !entry.file_name().to_string_lossy().starts_with('.')
}

fn skip_dir(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "node_modules"
            | ".git"
            | "target"
            | "__pycache__"
            | "appdata"
            | "$recycle.bin"
            | "system volume information"
            | "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "windowsapps"
            | "recovery"
            | "venv"
            | ".venv"
            | ".cargo"
            | ".rustup"
            | ".cache"
            | ".npm"
            | "dist"
            | "build"
            | "users"
            | ".next"
            | ".nuxt"
            | ".svelte-kit"
            | ".parcel-cache"
            | ".turbo"
            | ".idea"
            | ".vscode"
            | ".trae"
            | ".trae-cn"
            | ".gradle"
            | ".m2"
            | ".nuget"
            | ".docker"
            | ".pnpm-store"
            | ".yarn"
            | ".bun"
            | ".deno"
            | ".terraform"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | "obj"
            | "vendor"
            | "site-packages"
            | "bower_components"
            | "miniconda3"
            | "anaconda3"
            | "miniforge3"
            | "$winreagent"
            | "config.msi"
            | "perflogs"
            | "msocache"
    )
}

fn should_skip_dir(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return false;
    }
    let raw = entry.file_name().to_string_lossy().to_string();
    let lower = raw.to_lowercase();
    if lower.starts_with('.') || lower.starts_with('$') || skip_dir(&lower) {
        return true;
    }
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    if let Ok(meta) = entry.metadata() {
        if meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
            return true;
        }
    }
    false
}

/// Binary/archival extensions that are not worth reading as text for content search.
fn skip_content_ext(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "bmp"
            | "webp"
            | "ico"
            | "tif"
            | "tiff"
            | "psd"
            | "mp3"
            | "wav"
            | "flac"
            | "aac"
            | "ogg"
            | "m4a"
            | "mp4"
            | "mkv"
            | "avi"
            | "mov"
            | "wmv"
            | "webm"
            | "zip"
            | "rar"
            | "7z"
            | "tar"
            | "gz"
            | "bz2"
            | "xz"
            | "iso"
            | "exe"
            | "dll"
            | "sys"
            | "msi"
            | "cab"
            | "bin"
            | "obj"
            | "o"
            | "a"
            | "lib"
            | "so"
            | "dylib"
            | "class"
            | "jar"
            | "war"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "eot"
            | "doc"
            | "xls"
            | "ppt"
            | "db"
            | "sqlite"
            | "sqlite3"
            | "lnk"
            | "url"
            | "appref-ms"
    )
}

fn should_skip_file(entry: &DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    name.starts_with('~')
        || name.starts_with('.')
        || name.to_lowercase().ends_with(".tmp")
        || name.to_lowercase().ends_with(".part")
}

fn file_roots(extra: &[String]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    // User-configured roots are scanned first so project folders produce results
    // immediately instead of waiting behind large profile/system trees.
    for e in extra {
        let p = PathBuf::from(e);
        if p.is_dir() {
            roots.push(p);
        }
    }
    if let Some(profile) = env_path("USERPROFILE") {
        for sub in ["Desktop", "Documents", "Downloads"] {
            let p = profile.join(sub);
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    // Deduplicate nested roots: if a later root is inside an earlier one, it is
    // already covered by the earlier (higher priority) root.
    let mut unique: Vec<PathBuf> = Vec::new();
    for r in roots {
        if unique.iter().any(|u| r.starts_with(u)) {
            continue;
        }
        unique.push(r);
    }
    unique
}

fn decode_text(bytes: &[u8]) -> Option<String> {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Some(String::from_utf16_lossy(&u16s));
    }
    if bytes.iter().take(8192).any(|&b| b == 0) {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).into_owned())
}

fn match_text(text: &str, tokens: &[String]) -> Option<Option<String>> {
    let lower = text.to_lowercase();
    if !tokens.iter().all(|t| lower.contains(t)) {
        return None;
    }
    let snippet = text
        .lines()
        .find(|line| {
            let l = line.to_lowercase();
            tokens.iter().all(|t| l.contains(t))
        })
        .map(|line| {
            let clean = line.trim();
            let chars: Vec<char> = clean.chars().collect();
            if chars.len() > 80 {
                chars[..80].iter().collect::<String>() + "…"
            } else {
                clean.to_string()
            }
        });
    Some(snippet)
}

fn content_match(path: &Path, tokens: &[String]) -> Option<Option<String>> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "docx" | "xlsx" | "pptx") {
        let text = crate::office::extract_office_text(path)?;
        return match_text(&text, tokens);
    }
    if ext == "pdf" {
        let text = crate::pdf::extract_pdf_text(path)?;
        return match_text(&text, tokens);
    }
    let meta = fs::metadata(path).ok()?;
    if meta.len() == 0 {
        return None;
    }
    if meta.len() > MAX_CONTENT_BYTES * 4 {
        return None;
    }
    let mut bytes = Vec::with_capacity(MAX_CONTENT_BYTES as usize + 2);
    fs::File::open(path)
        .ok()?
        .take(MAX_CONTENT_BYTES + 2)
        .read_to_end(&mut bytes)
        .ok()?;
    let take = bytes.len().min(MAX_CONTENT_BYTES as usize);
    let text = decode_text(&bytes[..take])?;
    match_text(&text, tokens)
}

/// Start a cancellable background file search. Results stream through the
/// `search-progress` event with `{ request_id, hits, done }`.
pub fn spawn_file_search(
    app: AppHandle,
    ctl: Arc<SearchCtl>,
    request_id: u64,
    query: String,
    include_content: bool,
    extra_roots: Vec<String>,
) {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let started = Instant::now();
        let tokens = Arc::new(tokens);
        let emitted = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::channel::<SearchHit>();
        let roots = file_roots(&extra_roots);
        #[cfg(debug_assertions)]
        eprintln!(
            "[search] spawn id={request_id} tokens={:?} roots={roots:?} content={include_content}",
            tokens
        );
        let own_data_dir = crate::config::appdata_dir()
            .to_string_lossy()
            .to_lowercase();

        // Each root is scanned in parallel: waiting for the system drive before
        // touching a data drive made the first result take up to the full time
        // budget on machines with many files on C:.
        let mut workers = Vec::new();
        for root in roots {
            let tx = tx.clone();
            let ctl = Arc::clone(&ctl);
            let tokens = Arc::clone(&tokens);
            let emitted = Arc::clone(&emitted);
            let own_data_dir = own_data_dir.clone();
            workers.push(std::thread::spawn(move || {
                #[cfg(debug_assertions)]
                eprintln!("[search] worker start root={root:?} current={}", ctl.is_current(request_id));
                #[cfg(debug_assertions)]
                let mut visited: u64 = 0;
                let walker = WalkDir::new(&root)
                    .follow_links(false)
                    .into_iter()
                    .filter_entry(|e| !should_skip_dir(e))
                    .filter_map(Result::ok);
                for entry in walker {
                    if !ctl.is_current(request_id)
                        || emitted.load(Ordering::Relaxed) >= MAX_RESULTS
                        || started.elapsed() > SEARCH_TIME_LIMIT
                    {
                        break;
                    }
                    #[cfg(debug_assertions)]
                    {
                        visited += 1;
                    }
                    if !entry.file_type().is_file() || should_skip_file(&entry) {
                        continue;
                    }
                    let path = entry.path();
                    let path_string = path.to_string_lossy().to_string();
                    #[cfg(debug_assertions)]
                    if path_string.to_lowercase().contains("_smoke") {
                        eprintln!("[search] worker visits probe candidate {path_string}");
                    }
                    if path_string.to_lowercase().starts_with(&own_data_dir) {
                        continue;
                    }
                    let name = entry.file_name().to_string_lossy().to_string();
                    let name_lower = name.to_lowercase();
                    let parent = path
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let hit = if tokens.iter().all(|t| name_lower.contains(t)) {
                        Some(SearchHit {
                            name,
                            path: path_string,
                            kind: "file".into(),
                            detail: parent,
                            matched: "name".into(),
                            snippet: None,
                        })
                    } else if include_content && !skip_content_ext(&name) {
                        content_match(path, &tokens).map(|snippet| SearchHit {
                            name,
                            path: path_string,
                            kind: "file".into(),
                            detail: parent,
                            matched: "content".into(),
                            snippet,
                        })
                    } else {
                        None
                    };
                    if let Some(hit) = hit {
                        #[cfg(debug_assertions)]
                        eprintln!("[search] hit id={request_id} path={}", hit.path);
                        if emitted.fetch_add(1, Ordering::Relaxed) >= MAX_RESULTS {
                            break;
                        }
                        if tx.send(hit).is_err() {
                            break;
                        }
                    }
                }
                #[cfg(debug_assertions)]
                eprintln!("[search] worker end root={root:?} visited={visited} current={}", ctl.is_current(request_id));
            }));
        }
        drop(tx);

        let mut batch: Vec<SearchHit> = Vec::new();
        let mut last_flush = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(120)) {
                Ok(hit) => {
                    batch.push(hit);
                    if batch.len() >= 6 || last_flush.elapsed() > Duration::from_millis(180) {
                        let _ = app.emit(
                            "search-progress",
                            serde_json::json!({
                                "request_id": request_id,
                                "hits": std::mem::take(&mut batch),
                                "done": false
                            }),
                        );
                        last_flush = Instant::now();
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if !batch.is_empty() {
                        let _ = app.emit(
                            "search-progress",
                            serde_json::json!({
                                "request_id": request_id,
                                "hits": std::mem::take(&mut batch),
                                "done": false
                            }),
                        );
                        last_flush = Instant::now();
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if !ctl.is_current(request_id) {
                #[cfg(debug_assertions)]
                eprintln!("[search] coordinator cancelled id={request_id}");
                return;
            }
        }
        if ctl.is_current(request_id) {
            #[cfg(debug_assertions)]
            eprintln!("[search] done id={request_id} batch={} current={}", batch.len(), ctl.is_current(request_id));
            let _ = app.emit(
                "search-progress",
                serde_json::json!({
                    "request_id": request_id,
                    "hits": batch,
                    "done": true
                }),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_utf16le_bom() {
        let mut bytes = vec![0xFF, 0xFE];
        for u in "hello内容".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_text(&bytes).unwrap(), "hello内容");
    }

    #[test]
    fn skip_list_works() {
        assert!(skip_dir("node_modules"));
        assert!(skip_dir("Windows"));
        assert!(skip_dir(".git"));
        assert!(skip_dir("obj"));
        assert!(skip_dir("site-packages"));
        assert!(!skip_dir("Documents"));
        assert!(skip_content_ext("photo.png"));
        assert!(skip_content_ext("archive.zip"));
        assert!(skip_content_ext("legacy.doc"));
        assert!(skip_content_ext("legacy.xls"));
        assert!(skip_content_ext("legacy.ppt"));
        assert!(!skip_content_ext("report.pdf"));
        assert!(!skip_content_ext("notes.txt"));
        assert!(!skip_content_ext("README.md"));
        assert!(!skip_content_ext("report.docx"));
        assert!(!skip_content_ext("sheet.xlsx"));
        assert!(!skip_content_ext("deck.pptx"));
    }

    #[test]
    fn app_alias_matching() {
        let app = IndexedApp {
            name_lower: "记事本".into(),
            name: "记事本".into(),
            path: "shell:AppsFolder\\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".into(),
            aliases: vec!["notepad".into()],
        };
        let tokens = vec!["notepad".to_string()];
        assert_eq!(app_match_rank(&app, &tokens, "notepad"), Some(3));
        let tokens = vec!["记事".to_string()];
        assert_eq!(app_match_rank(&app, &tokens, "记事"), Some(1));
        let tokens = vec!["记事本".to_string()];
        assert_eq!(app_match_rank(&app, &tokens, "记事本"), Some(0));
        let tokens = vec!["不存在".to_string()];
        assert_eq!(app_match_rank(&app, &tokens, "不存在"), None);
    }

    #[test]
    fn appid_aliases() {
        let a = alias_from_appid("com.electron.Feishu", false);
        assert!(a.contains(&"feishu".to_string()));
        let b = alias_from_appid("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", false);
        assert!(b.iter().any(|s| s.contains("notepad")));
        let c = alias_from_appid("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\\Battle.net\\Battle.net Launcher.exe", false);
        assert!(c.contains(&"battle.net launcher".to_string()));
    }

    #[test]
    fn probe_file_is_reachable_and_searchable() {
        let roots = file_roots(&[r"D:\A-Zhao\Recluse\RecluseDock\_smoke".to_string()]);
        eprintln!("[search] roots={roots:?}");
        let probe = Path::new(r"D:\A-Zhao\Recluse\RecluseDock\_smoke\content-probe.txt");
        eprintln!("[search] probe exists={} ", probe.exists());
        let covering: Vec<_> = roots.iter().filter(|r| probe.starts_with(r)).collect();
        eprintln!("[search] covering roots={covering:?}");
        assert!(probe.exists());
        assert!(!covering.is_empty());
        let tokens = vec!["harmony-content-probe-9f3a".to_string()];
        let m = content_match(probe, &tokens);
        eprintln!("[search] content_match={m:?}");
        assert!(m.is_some());
        // Verify the walker actually visits it under the covering root.
        let root = covering[0];
        let mut visited = false;
        for entry in WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| !should_skip_dir(e))
            .filter_map(Result::ok)
        {
            if entry.path() == probe {
                visited = true;
                break;
            }
        }
        eprintln!("[search] visited={visited}");
        assert!(visited);
    }
}
