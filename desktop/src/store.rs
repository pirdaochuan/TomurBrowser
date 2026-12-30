use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_BOOKMARKS: &[(&str, &str)] = &[
    ("示例站点", "https://example.com"),
    ("Obscura", "https://github.com/h4ckf0r0day/obscura"),
    ("GitHub", "https://github.com"),
    ("Wikipedia", "https://zh.wikipedia.org"),
    ("Hacker News", "https://news.ycombinator.com"),
    ("Bing", "https://www.bing.com"),
];

pub const MAX_HISTORY: usize = 500;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
    pub ts: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub title: String,
    pub url: String,
    pub ts: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    /// 主页地址，"about:home" 表示内置新标签页
    pub home_url: String,
    /// 启动时行为：home / newtab / restore
    pub startup: String,
    /// 搜索引擎：bing / baidu / google / duckduckgo
    pub search_engine: String,
    /// 新标签页：home（内置主页） / blank（空白页）
    pub new_tab_page: String,
    /// 主题：dark / aurora / sky
    pub theme: String,
    pub compact: bool,
    pub ui_scale: f32,
    pub page_zoom: f32,
    pub show_bookmarks_bar: bool,
    /// 收藏夹栏位置：top / bottom
    pub bookmarks_pos: String,
    pub show_status_bar: bool,
    pub show_nav_extra: bool,
    pub show_bookmark_star: bool,
    pub address_suggestions: bool,
    /// 增强型跟踪保护：standard / strict / off
    pub tracking_protection: String,
    pub record_history: bool,
    pub clear_history_on_exit: bool,
    /// 页面抓取输出目录，空表示默认数据目录
    pub extract_dir: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            home_url: "about:home".into(),
            startup: "newtab".into(),
            search_engine: "bing".into(),
            new_tab_page: "home".into(),
            theme: "dark".into(),
            compact: false,
            ui_scale: 1.0,
            page_zoom: 1.0,
            show_bookmarks_bar: true,
            bookmarks_pos: "top".into(),
            show_status_bar: true,
            show_nav_extra: true,
            show_bookmark_star: true,
            address_suggestions: true,
            tracking_protection: "standard".into(),
            record_history: true,
            clear_history_on_exit: false,
            extract_dir: String::new(),
        }
    }
}

impl Settings {
    pub fn search_url(&self, q: &str) -> String {
        let q: String = q.chars().map(|c| match c {
            ' ' => "+".to_string(),
            '+' => "%2B".into(), '&' => "%26".into(), '=' => "%3D".into(), '%' => "%25".into(),
            _ => c.to_string(),
        }).collect();
        match self.search_engine.as_str() {
            "baidu" => format!("https://www.baidu.com/s?wd={q}"),
            "google" => format!("https://www.google.com/search?q={q}"),
            "duckduckgo" => format!("https://duckduckgo.com/?q={q}"),
            _ => format!("https://www.bing.com/search?q={q}"),
        }
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let base = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".tomurbrowser"));
        base.join("TomurBrowser")
    }
    // Linux 遵循 XDG 基础目录规范，默认 ~/.local/share/TomurBrowser
    #[cfg(not(windows))]
    {
        let base = std::env::var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
                    .join(".local").join("share")
            });
        base.join("TomurBrowser")
    }
}

/// 给用户看的目录说明文案（设置界面 / 抓取面板用）。
pub fn data_dir_hint() -> String {
    #[cfg(windows)]
    { "%LOCALAPPDATA%\\TomurBrowser".to_string() }
    #[cfg(not(windows))]
    { "~/.local/share/TomurBrowser".to_string() }
}

fn path_of(name: &str) -> PathBuf { data_dir().join(name) }

fn write_json<T: Serialize + ?Sized>(name: &str, v: &T) {
    if let Ok(s) = serde_json::to_string_pretty(v) {
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(path_of(name), s);
    }
}
fn read_json<T: for<'de> Deserialize<'de>>(name: &str) -> Option<T> {
    std::fs::read_to_string(path_of(name)).ok().and_then(|s| serde_json::from_str(&s).ok())
}

pub fn load_bookmarks() -> Vec<Bookmark> { read_json("bookmarks.json").unwrap_or_else(default_bookmarks) }
pub fn save_bookmarks(items: &[Bookmark]) { write_json("bookmarks.json", items) }
fn default_bookmarks() -> Vec<Bookmark> {
    let ts = now();
    DEFAULT_BOOKMARKS.iter().map(|(title, url)| Bookmark {
        title: (*title).into(), url: (*url).into(), ts,
    }).collect()
}

pub fn load_history() -> Vec<HistoryEntry> { read_json("history.json").unwrap_or_default() }
pub fn save_history(items: &[HistoryEntry]) { write_json("history.json", items) }

pub fn load_settings() -> Settings { read_json("settings.json").unwrap_or_default() }
pub fn save_settings(s: &Settings) { write_json("settings.json", s) }

pub fn load_session() -> Vec<String> { read_json("session.json").unwrap_or_default() }
pub fn save_session(urls: &[String]) { write_json("session.json", urls) }

/// 相对时间显示，避免引入时区依赖；历史记录按新到旧排列。
pub fn fmt_ago(ts: u64) -> String {
    let diff = now().saturating_sub(ts);
    if diff < 60 { "刚刚".into() }
    else if diff < 3600 { format!("{} 分钟前", diff / 60) }
    else if diff < 86400 { format!("{} 小时前", diff / 3600) }
    else if diff < 172800 { "昨天".into() }
    else { format!("{} 天前", diff / 86400) }
}

pub fn pretty_title(title: &str, url: &str) -> String {
    let t = title.trim();
    if t.is_empty() || t == "加载中…" || t == "托木尔浏览器" || t == "about:home" {
        url.trim_start_matches("https://").trim_start_matches("http://").to_string()
    } else {
        t.to_string()
    }
}
