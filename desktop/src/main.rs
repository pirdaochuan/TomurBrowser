#![windows_subsystem = "windows"]

mod cdp;
mod engine;
mod store;

use cdp::{EngineCommand, EngineEvent, TabId};
use eframe::egui;
use egui::{Color32, RichText, Stroke, TextureHandle, Vec2, ViewportCommand};
use std::sync::{mpsc::Receiver, Arc, Mutex};

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_title("托木尔浏览器")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([900.0, 600.0]);
    // Linux 下 app_id 决定 X11 WM_CLASS / Wayland app_id，必须与 .desktop 文件名一致，
    // 否则任务栏与 Dock 无法把窗口和安装好的图标/启动器对应起来。
    viewport = viewport.with_app_id("tomurbrowser");
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native("托木尔浏览器", options, Box::new(|cc| Ok(Box::new(TomurApp::new(cc)))))
}

/// 窗口/任务栏图标，随可执行文件内嵌，不依赖系统图标主题。
fn app_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../icon.png")).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width, height })
}

struct Tab {
    id: TabId,
    title: String,
    url: String,
    is_home: bool,
    busy: bool,
    texture: Option<TextureHandle>,
    css_size: Vec2,
    display_size: Vec2,
    scroll_y: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsSection {
    General,
    Home,
    Search,
    Privacy,
    Appearance,
    Tabs,
    Data,
    About,
}

struct TomurApp {
    cmd_holder: Arc<Mutex<Option<std::sync::mpsc::Sender<EngineCommand>>>>,
    events_rx: Receiver<EngineEvent>,
    tabs: Vec<Tab>,
    active: usize,
    next_id: TabId,
    address: String,
    address_focused: bool,
    page_focused: bool,
    status: String,
    show_menu: bool,
    show_about: bool,
    show_extract: bool,
    show_bookmarks: bool,
    show_history: bool,
    show_settings: bool,
    settings_section: SettingsSection,
    bookmark_filter: String,
    history_filter: String,
    settings_home_edit: String,
    settings_import_path: String,
    extract_mode: String,
    extract_result: String,
    settings: store::Settings,
    bookmarks: Vec<store::Bookmark>,
    history: Vec<store::HistoryEntry>,
    private_mode: bool,
    private_tabs: Vec<Tab>,
    private_active: usize,
    normal_active: usize,
    maximized: bool,
    viewport_w: u32,
    viewport_h: u32,
    initialized: bool,
}

impl TomurApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Embed a Noto Sans CJK SC subset so Chinese UI text renders on any Windows/macOS/Linux system.
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "tomurbrowser-cjk".into(),
            egui::FontData::from_static(include_bytes!("../cjk.otf")),
        );
        fonts.font_data.insert(
            "tomurbrowser-symbols".into(),
            egui::FontData::from_static(include_bytes!("../symbols.ttf")),
        );
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            if let Some(list) = fonts.families.get_mut(&family) {
                list.insert(0, "tomurbrowser-symbols".into());
                list.insert(0, "tomurbrowser-cjk".into());
            }
        }
        cc.egui_ctx.set_fonts(fonts);

        let settings = store::load_settings();
        // 命令行/桌面启动器传入的网址优先（.desktop 的 Exec=tomurbrowser %u，
        // 以及「用托木尔浏览器打开」这类文件/链接关联都走这里）。
        let cli_urls: Vec<String> = std::env::args().skip(1)
            .filter(|a| !a.starts_with('-'))
            .filter(|a| {
                a.starts_with("http://") || a.starts_with("https://")
                    || a.starts_with("file://") || a.starts_with("about:")
            })
            .collect();
        let initial_urls: Vec<String> = if !cli_urls.is_empty() {
            cli_urls
        } else {
            match settings.startup.as_str() {
                "restore" => store::load_session(),
                "home" if settings.home_url != "about:home" => vec![settings.home_url.clone()],
                _ => Vec::new(),
            }
        };

        let (tx, rx) = std::sync::mpsc::channel();
        let cmd_holder: Arc<Mutex<Option<std::sync::mpsc::Sender<EngineCommand>>>> = Arc::new(Mutex::new(None));
        let holder_clone = cmd_holder.clone();
        let external = std::env::var("TOMURBROWSER_CDP").ok();

        std::thread::Builder::new().name("obscura-boot".into()).spawn(move || {
            let port = match external {
                Some(addr) => {
                    let _ = tx.send(EngineEvent::Status(format!("连接外部 Obscura 内核 {addr}…")));
                    match addr.rsplit(':').next().and_then(|s| s.parse::<u16>().ok()) {
                        Some(p) => p,
                        None => { let _ = tx.send(EngineEvent::Error("TOMURBROWSER_CDP 格式应为 host:port".into())); return; }
                    }
                }
                None => match engine::launch_engine() {
                    Ok((child, port, dir)) => {
                        std::mem::forget(child); // keep bundled CDP server alive for process lifetime
                        let _ = tx.send(EngineEvent::Status(format!("Obscura 内核就绪 · {}", dir.display())));
                        port
                    }
                    Err(e) => { let _ = tx.send(EngineEvent::Error(e)); return; }
                }
            };
            match cdp::spawn(port, tx.clone()) {
                Ok(cmd_tx) => {
                    if let Ok(mut g) = holder_clone.lock() { *g = Some(cmd_tx); }
                    let _ = tx.send(EngineEvent::Status(format!("Obscura 0.3.0 · CDP :{port} 已连接")));
                }
                Err(e) => { let _ = tx.send(EngineEvent::Error(e)); }
            }
        }).ok();

        let mut tabs = Vec::new();
        let mut next_id = 1;
        if initial_urls.is_empty() {
            tabs.push(Self::blank_tab(next_id));
            next_id += 1;
        } else {
            for url in initial_urls {
                let mut t = Self::blank_tab(next_id);
                next_id += 1;
                t.is_home = false;
                t.url = url.clone();
                t.title = "加载中…".into();
                t.busy = true;
                tabs.push(t);
            }
        }
        let initial_address = if tabs[0].is_home { String::new() } else { tabs[0].url.clone() };

        let app = Self {
            cmd_holder,
            events_rx: rx,
            tabs,
            active: 0,
            next_id,
            address: initial_address,
            address_focused: false,
            page_focused: false,
            status: "正在启动 Obscura Rust/V8 内核…".into(),
            show_menu: false,
            show_about: false,
            show_extract: false,
            show_bookmarks: false,
            show_history: false,
            show_settings: false,
            settings_section: SettingsSection::General,
            bookmark_filter: String::new(),
            history_filter: String::new(),
            settings_home_edit: settings.home_url.clone(),
            settings_import_path: String::new(),
            extract_mode: "text".into(),
            extract_result: String::new(),
            settings,
            bookmarks: store::load_bookmarks(),
            history: store::load_history(),
            private_mode: false,
            private_tabs: Vec::new(),
            private_active: 0,
            normal_active: 0,
            maximized: false,
            viewport_w: 1200,
            viewport_h: 780,
            initialized: false,
        };
        app.apply_visuals(&cc.egui_ctx);
        app
    }

    fn blank_tab(id: TabId) -> Tab {
        Tab {
            id, title: "托木尔浏览器 新标签页".into(), url: "about:home".into(),
            is_home: true, busy: false, texture: None,
            css_size: Vec2::new(1200.0, 780.0), display_size: Vec2::new(1200.0, 780.0),
            scroll_y: 0.0,
        }
    }

    fn tabs_vec(&self) -> &Vec<Tab> { if self.private_mode { &self.private_tabs } else { &self.tabs } }
    fn tabs_vec_mut(&mut self) -> &mut Vec<Tab> { if self.private_mode { &mut self.private_tabs } else { &mut self.tabs } }
    fn active_idx(&self) -> usize { if self.private_mode { self.private_active } else { self.active } }
    fn set_active_idx(&mut self, idx: usize) {
        if self.private_mode { self.private_active = idx; } else { self.active = idx; }
    }
    fn active_tab(&self) -> &Tab { &self.tabs_vec()[self.active_idx()] }
    fn active_tab_mut(&mut self) -> &mut Tab { let i = self.active_idx(); &mut self.tabs_vec_mut()[i] }
    fn sync_address(&mut self) {
        let t = self.active_tab();
        self.address = if t.is_home { String::new() } else { t.url.clone() };
    }

    fn accent(&self) -> Color32 {
        if self.private_mode { hex("#B388FF") }
        else if self.settings.theme == "aurora" { hex("#A78BFA") }
        else if self.settings.theme == "sky" { hex("#38BDF8") }
        else { hex("#FF713A") }
    }
    fn panel_bg(&self) -> Color32 {
        if self.private_mode { hex("#31284A") }
        else if self.settings.theme == "aurora" { hex("#302A4D") }
        else if self.settings.theme == "sky" { hex("#1F3345") }
        else { hex("#2B2A33") }
    }
    fn bar_bg(&self) -> Color32 {
        if self.private_mode { hex("#231C38") }
        else if self.settings.theme == "aurora" { hex("#1C1930") }
        else if self.settings.theme == "sky" { hex("#132230") }
        else { hex("#1C1B22") }
    }
    fn content_bg(&self) -> Color32 {
        if self.private_mode { hex("#19132B") }
        else if self.settings.theme == "aurora" { hex("#151225") }
        else if self.settings.theme == "sky" { hex("#0F1B25") }
        else { hex("#141318") }
    }
    fn apply_visuals(&self, ctx: &egui::Context) {
        ctx.set_pixels_per_point(self.settings.ui_scale.clamp(0.75, 1.5));
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = self.bar_bg();
        visuals.extreme_bg_color = self.content_bg();
        visuals.faint_bg_color = self.panel_bg();
        visuals.window_fill = self.panel_bg();
        visuals.widgets.noninteractive.bg_fill = self.panel_bg();
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, hex("#B3B1AD"));
        visuals.widgets.inactive.bg_fill = self.panel_bg();
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, hex("#FBF9F8"));
        visuals.widgets.hovered.bg_fill = hex("#4A4956");
        visuals.widgets.active.bg_fill = hex("#585766");
        visuals.selection.bg_fill = self.accent().linear_multiply(0.55);
        visuals.override_text_color = Some(hex("#FBF9F8"));
        visuals.window_stroke = Stroke::NONE;
        ctx.set_visuals(visuals);
    }
    fn push_engine_settings(&self) {
        self.send(EngineCommand::Configure {
            tracking: self.settings.tracking_protection.clone(),
            zoom: self.settings.page_zoom as f64,
            extract_dir: self.settings.extract_dir.clone(),
        });
    }

    fn record_history(&mut self, title: &str, url: &str) {
        if self.private_mode || !self.settings.record_history || url.starts_with("about:") || url.is_empty() { return; }
        let ts = store::now();
        let pretty = store::pretty_title(title, url);
        if let Some(pos) = self.history.iter().position(|e| e.url == url) {
            let e = self.history.remove(pos);
            self.history.insert(0, store::HistoryEntry { title: if title == "加载中…" { e.title } else { pretty }, url: url.into(), ts });
        } else {
            self.history.insert(0, store::HistoryEntry { title: pretty, url: url.into(), ts });
        }
        self.history.truncate(store::MAX_HISTORY);
        store::save_history(&self.history);
    }

    fn update_history_title(&mut self, url: &str, title: &str) {
        if self.private_mode || title.is_empty() || title == "加载中…" { return; }
        if let Some(e) = self.history.iter_mut().find(|e| e.url == url) {
            let pretty = store::pretty_title(title, url);
            if e.title != pretty {
                e.title = pretty;
                store::save_history(&self.history);
            }
        }
    }

    fn is_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|b| b.url == url)
    }

    fn address_suggestions(&self) -> Vec<(String, String)> {
        if !self.settings.address_suggestions || self.address.trim().is_empty() { return Vec::new(); }
        let q = self.address.trim().to_lowercase();
        let mut out: Vec<(String, String)> = Vec::new();
        for b in &self.bookmarks {
            if out.len() >= 5 { break; }
            if b.title.to_lowercase().contains(&q) || b.url.to_lowercase().contains(&q) {
                out.push((format!("★ {}", b.title), b.url.clone()));
            }
        }
        for h in &self.history {
            if out.len() >= 8 { break; }
            let ht = store::pretty_title(&h.title, &h.url);
            if (ht.to_lowercase().contains(&q) || h.url.to_lowercase().contains(&q))
                && !out.iter().any(|(_, u)| u == &h.url) {
                out.push((format!("◷ {ht}"), h.url.clone()));
            }
        }
        out
    }

    fn toggle_bookmark(&mut self) {
        let (url, title) = {
            let t = self.active_tab();
            (t.url.clone(), t.title.clone())
        };
        if url.starts_with("about:") || url.is_empty() {
            self.status = "当前页面无法收藏".into();
            return;
        }
        if let Some(pos) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(pos);
            self.status = format!("已取消收藏 · {url}");
        } else {
            self.bookmarks.insert(0, store::Bookmark {
                title: store::pretty_title(&title, &url), url: url.clone(), ts: store::now(),
            });
            self.status = format!("已加入收藏夹 · {url}");
        }
        store::save_bookmarks(&self.bookmarks);
    }

    fn toggle_private(&mut self) {
        if self.private_mode {
            for t in &self.private_tabs {
                self.send(EngineCommand::CloseTab { tab: t.id });
            }
            self.private_tabs.clear();
            self.private_active = 0;
            self.private_mode = false;
            self.active = self.normal_active.min(self.tabs.len().saturating_sub(1));
            let t = self.active_tab();
            self.address = if t.is_home { String::new() } else { t.url.clone() };
            self.show_bookmarks = false;
            self.show_history = false;
            self.status = "已退出无痕浏览 · 已清除本次无痕会话".into();
        } else {
            self.normal_active = self.active;
            if self.private_tabs.is_empty() {
                let id = self.next_id;
                self.next_id += 1;
                self.private_tabs.push(Self::blank_tab(id));
            }
            self.private_active = self.private_tabs.len().saturating_sub(1);
            self.private_mode = true;
            self.address.clear();
            self.status = "无痕浏览已开启 · 不保存浏览历史与搜索记录".into();
        }
        self.show_menu = false;
        self.page_focused = false;
    }

    fn send(&self, cmd: EngineCommand) {
        if let Ok(guard) = self.cmd_holder.lock() {
            if let Some(tx) = guard.as_ref() { let _ = tx.send(cmd); }
        }
    }

    fn ready(&self) -> bool {
        self.cmd_holder.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    fn normalize_url(&self, input: &str) -> String {
        let s = input.trim();
        if s.is_empty() { return "about:home".into(); }
        if s.starts_with("http://") || s.starts_with("https://") || s.starts_with("about:") {
            return s.to_string();
        }
        if s.contains('.') && !s.contains(' ') {
            format!("https://{s}")
        } else {
            self.settings.search_url(s)
        }
    }

    fn go_home(&mut self) {
        if self.settings.home_url == "about:home" {
            self.navigate_active("about:home");
        } else {
            let url = self.settings.home_url.clone();
            self.navigate_active(&url);
        }
    }

    fn save_session(&self) {
        if self.settings.startup != "restore" { return; }
        let urls: Vec<String> = self.tabs.iter()
            .filter(|t| !t.is_home && t.url != "about:home")
            .map(|t| t.url.clone()).collect();
        store::save_session(&urls);
    }

    fn navigate_active(&mut self, raw: &str) {
        let url = self.normalize_url(raw);
        if url == "about:home" {
            let t = self.active_tab_mut();
            t.is_home = true; t.url = "about:home".into(); t.title = "托木尔浏览器 新标签页".into();
            t.texture = None; t.busy = false;
            self.address.clear();
            self.save_session();
            return;
        }
        {
            let tab = self.active_tab_mut();
            tab.is_home = false; tab.url = url.clone();
            tab.title = if url == "about:blank" { "空白页".into() } else { "加载中…".into() };
            tab.busy = url != "about:blank"; tab.texture = None;
        }
        self.address = if url == "about:blank" { String::new() } else { url.clone() };
        self.record_history("加载中…", &url);
        self.status = format!("正在通过 Obscura 加载 {url} …");
        let (w, h) = (self.viewport_w, self.viewport_h);
        if self.ready() {
            let id = self.active_tab().id;
            self.send(EngineCommand::Navigate { tab: id, url, width: w, height: h });
        } else {
            // The engine will open pending tabs once its CDP session is ready.
            self.status = "内核启动中，页面将在就绪后自动加载…".into();
        }
        self.save_session();
    }

    fn new_tab(&mut self, url: &str) {
        let id = self.next_id;
        self.next_id += 1;
        let mut tab = Self::blank_tab(id);
        let target = if url == "about:home" && self.settings.new_tab_page == "blank" {
            tab.is_home = false; tab.url = "about:blank".into(); tab.title = "空白页".into();
            "about:blank".to_string()
        } else { url.to_string() };
        self.tabs_vec_mut().push(tab);
        let last = self.tabs_vec().len() - 1;
        self.set_active_idx(last);
        self.address.clear();
        self.page_focused = false;
        if target != "about:home" && self.ready() {
            let (w, h) = (self.viewport_w, self.viewport_h);
            self.send(EngineCommand::NewTab { tab: id, url: target, width: w, height: h });
        }
        self.save_session();
    }

    fn close_tab(&mut self, idx: usize) {
        if self.tabs_vec().len() <= 1 {
            if self.private_mode { self.toggle_private(); } else { self.new_tab("about:home"); }
            return;
        }
        let id = self.tabs_vec()[idx].id;
        self.send(EngineCommand::CloseTab { tab: id });
        self.tabs_vec_mut().remove(idx);
        let last = self.tabs_vec().len() - 1;
        if self.active_idx() > last { self.set_active_idx(last); }
        let t = self.active_tab();
        self.address = if t.is_home { String::new() } else { t.url.clone() };
        self.save_session();
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.events_rx.try_recv() {
            match ev {
                EngineEvent::Status(s) => {
                    if let Some(idx) = s.find("→ ") {
                        let path = s[idx + 2..].trim();
                        if path.contains("extract-") {
                            if let Ok(content) = std::fs::read_to_string(path) {
                                self.extract_result = content.chars().take(20000).collect();
                            }
                        }
                    }
                    self.status = s.clone();
                    if s.contains("已连接") && !self.initialized {
                        self.initialized = true;
                        self.push_engine_settings();
                        let pending: Vec<(TabId, String)> = self.tabs_vec().iter()
                            .filter(|t| !t.is_home && t.url != "about:home")
                            .map(|t| (t.id, t.url.clone())).collect();
                        for (id, url) in pending {
                            let (w, h) = (self.viewport_w, self.viewport_h);
                            self.send(EngineCommand::NewTab { tab: id, url, width: w, height: h });
                        }
                    }
                }
                EngineEvent::Error(e) => self.status = format!("错误: {e}"),
                EngineEvent::TabUpdated { tab, title, url, png } => {
                    let active_id = self.active_tab().id;
                    if let Some(t) = self.tabs_vec_mut().iter_mut().find(|t| t.id == tab) {
                        t.title = title.clone();
                        t.url = url.clone();
                        t.busy = false;
                        if let Some(bytes) = png {
                            if let Ok(img) = image::load_from_memory(&bytes) {
                                let size = Vec2::new(img.width() as f32, img.height() as f32);
                                let rgba = img.to_rgba8();
                                let color = egui::ColorImage::from_rgba_unmultiplied(
                                    [img.width() as usize, img.height() as usize], rgba.as_raw());
                                let tex = ctx.load_texture(format!("page-{tab}"), color, egui::TextureOptions::LINEAR);
                                t.texture = Some(tex);
                                t.css_size = size;
                            }
                        }
                        if tab == active_id { self.address = url.clone(); }
                        self.update_history_title(&url, &title);
                    }
                }
            }
        }
    }

    fn paint_titlebar(&mut self, ctx: &egui::Context) {
        let private = self.private_mode;
        let accent = self.accent();
        let bg = self.bar_bg();
        let h = if self.settings.compact { 34.0 } else { 40.0 };
        let tab_h = h - 8.0;
        egui::TopBottomPanel::top("fx_titlebar").exact_height(h).frame(
            egui::Frame::none().fill(bg)
        ).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                tomur_emblem(ui, 15.0);
                ui.label(RichText::new("托木尔浏览器").size(13.0).strong().color(hex("#FBF9F8")));
                if private {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(52.0, 20.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 10.0, hex("#6B46C1"));
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "无痕",
                        egui::FontId::proportional(11.0), hex("#FFFFFF"));
                }
                ui.add_space(8.0);

                let available = ui.available_width();
                let tab_area = (available - 132.0).max(140.0);
                ui.allocate_ui_with_layout(Vec2::new(tab_area, tab_h + 4.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    egui::ScrollArea::horizontal().id_source(if private { "tabs-private" } else { "tabs" }).show(ui, |ui| {
                        let mut close_id: Option<usize> = None;
                        let active_idx = self.active_idx();
                        let tabs_snapshot: Vec<(TabId, String)> = self.tabs_vec().iter().map(|t| (t.id, t.title.clone())).collect();
                        for (i, (id, title)) in tabs_snapshot.iter().enumerate() {
                            let active = i == active_idx;
                            let width = 158.0_f32;
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, tab_h), egui::Sense::click());
                            let fill = if active { self.panel_bg() } else { if private { hex("#2A2240") } else { hex("#232229") } };
                            ui.painter().rect_filled(rect, 8.0, fill);
                            if active {
                                ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.5, accent));
                            }
                            let label = if title.chars().count() > 18 {
                                format!("{}…", title.chars().take(17).collect::<String>())
                            } else { title.clone() };
                            ui.put(egui::Rect::from_min_size(rect.min + Vec2::new(10.0, 0.0), Vec2::new(width - 34.0, tab_h)),
                                egui::Label::new(RichText::new(label).size(12.0).color(if active { hex("#FBF9F8") } else { hex("#B3B1AD") })));
                            let close_rect = egui::Rect::from_min_size(rect.max - Vec2::new(26.0, tab_h), Vec2::new(24.0, tab_h));
                            let close_resp = ui.interact(close_rect, egui::Id::new(("tab-close", *id)), egui::Sense::click());
                            ui.painter().text(close_rect.center(), egui::Align2::CENTER_CENTER, "×",
                                egui::FontId::proportional(15.0), hex("#B3B1AD"));
                            if close_resp.hovered() {
                                ui.painter().rect_filled(close_rect.shrink(4.0), 5.0, hex("#4A4956"));
                            }
                            if resp.clicked() { self.set_active_idx(i); self.sync_address(); }
                            if close_resp.clicked() { close_id = Some(i); }
                        }
                        if ui.add(egui::Button::new(RichText::new("+").size(17.0)).frame(false).min_size(Vec2::new(30.0, 30.0))).clicked() {
                            self.new_tab("about:home");
                        }
                        if let Some(i) = close_id { self.close_tab(i); }
                    });
                });

                let drag = ui.allocate_space(Vec2::new((ui.available_width() - 112.0).max(0.0), 32.0)).1;
                let pointer_in_drag = ctx.input(|i| i.pointer.hover_pos().map_or(false, |p| drag.contains(p)));
                if pointer_in_drag && ctx.input(|i| i.pointer.primary_pressed()) {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }

                if ui.add(egui::Button::new(RichText::new("─").size(14.0)).frame(false)).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                let max_icon = if self.maximized { "❐" } else { "□" };
                if ui.add(egui::Button::new(RichText::new(max_icon).size(13.0)).frame(false)).clicked() {
                    self.maximized = !self.maximized;
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(self.maximized));
                }
                if ui.add(egui::Button::new(RichText::new("×").size(17.0)).frame(false).fill(hex("#E81123"))).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            });
        });
    }

    fn paint_navbar(&mut self, ctx: &egui::Context) {
        let panel = self.panel_bg();
        let private = self.private_mode;
        let accent = self.accent();
        let compact = self.settings.compact;
        let starred = self.is_bookmarked(&self.active_tab().url);
        let nav_h = if compact { 42.0 } else { 48.0 };
        let btn_h = nav_h - 14.0;
        let extra = self.settings.show_nav_extra;
        let right_n = 1 + if extra { 4 } else { 0 }; // 菜单 + 附加按钮
        let left_n = 4;
        let reserved = (left_n + right_n + if self.settings.show_bookmark_star { 1 } else { 0 }) as f32 * 33.0;

        egui::TopBottomPanel::top("fx_navbar").exact_height(nav_h).frame(
            egui::Frame::none().fill(panel).inner_margin(egui::Margin::symmetric(8.0, if compact { 3.0 } else { 5.0 }))
        ).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(3.0, 0.0);
                let btn = |ui: &mut egui::Ui, s: &str, hint: &str| -> bool {
                    ui.add(egui::Button::new(RichText::new(s).size(16.0))
                        .frame(false).min_size(Vec2::new(30.0, btn_h)))
                        .on_hover_text(hint).clicked()
                };
                if btn(ui, "←", "后退") {
                    let id = self.active_tab().id;
                    self.send(EngineCommand::GoBack { tab: id, width: self.viewport_w, height: self.viewport_h });
                }
                if btn(ui, "→", "前进") {
                    let id = self.active_tab().id;
                    self.send(EngineCommand::GoForward { tab: id, width: self.viewport_w, height: self.viewport_h });
                }
                if btn(ui, "↻", "重新加载") {
                    let id = self.active_tab().id;
                    self.send(EngineCommand::Reload { tab: id, width: self.viewport_w, height: self.viewport_h });
                }
                if btn(ui, "⌂", "主页") { self.go_home(); }

                ui.add_space(4.0);
                let bar_width = ui.available_width() - reserved;
                ui.allocate_ui_with_layout(Vec2::new(bar_width.max(200.0), btn_h),
                    egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let fill = if private { hex("#1E1830") } else if self.address_focused { hex("#383743") } else { hex("#202028") };
                    let start = ui.cursor().min;
                    let w = ui.available_width();
                    let addr_rect = egui::Rect::from_min_size(start, Vec2::new(w, btn_h));
                    ui.painter().rect_filled(addr_rect, btn_h * 0.5, fill);
                    if private {
                        ui.painter().rect_stroke(addr_rect, btn_h * 0.5, egui::Stroke::new(1.0, hex("#6B46C1")));
                    }
                    ui.allocate_ui_at_rect(addr_rect, |ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            let sec = if self.active_tab().url.starts_with("https://") { "●" } else { "○" };
                            ui.label(RichText::new(sec).size(12.0).color(if private { accent } else { hex("#81D4A0") }));
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.address)
                                    .id(egui::Id::new("tomur-address"))
                                    .hint_text(if private { "无痕浏览 · 搜索或输入网址" } else { "搜索或输入网址" })
                                    .frame(false)
                                    .desired_width(ui.available_width() - 20.0)
                                    .font(egui::FontId::proportional(13.5))
                            );
                            self.address_focused = resp.has_focus();
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                let q = self.address.clone();
                                self.navigate_active(&q);
                            }
                        });
                    });
                });

                if self.settings.show_bookmark_star {
                    let star_color = if starred { hex("#FFD24A") } else { hex("#FBF9F8") };
                    if ui.add(egui::Button::new(RichText::new(if starred { "★" } else { "☆" }).size(17.0).color(star_color))
                        .frame(false).min_size(Vec2::new(30.0, btn_h)))
                        .on_hover_text(if starred { "取消收藏 (Ctrl+D)" } else { "收藏当前页 (Ctrl+D)" }).clicked() {
                        self.toggle_bookmark();
                    }
                }
                if extra {
                    if btn(ui, "◷", "历史记录 (Ctrl+H)") { self.show_history = !self.show_history; self.show_bookmarks = false; }
                    if ui.add(egui::Button::new(RichText::new(if private { "◉" } else { "◌" }).size(15.0).color(if private { accent } else { hex("#FBF9F8") }))
                        .frame(false).min_size(Vec2::new(30.0, btn_h)))
                        .on_hover_text(if private { "退出无痕浏览 (Ctrl+Shift+P)" } else { "开启无痕浏览 (Ctrl+Shift+P)" }).clicked() {
                        self.toggle_private();
                    }
                    if btn(ui, "↓", "Obscura 抓取当前页面") {
                        self.show_extract = true;
                        let id = self.active_tab().id;
                        self.send(EngineCommand::Extract { tab: id, mode: self.extract_mode.clone() });
                    }
                }
                if btn(ui, "☰", "菜单") { self.show_menu = !self.show_menu; }
            });
        });
    }

    fn paint_bookmarks(&mut self, ctx: &egui::Context, top: bool) {
        let bar_bg = if self.private_mode { hex("#292142") } else { hex("#232229") };
        let items: Vec<(String, String)> = self.bookmarks.iter().map(|b| (b.title.clone(), b.url.clone())).collect();
        let h = if self.settings.compact { 26.0 } else { 30.0 };
        let panel = if top {
            egui::TopBottomPanel::top("fx_bookmarks")
        } else {
            egui::TopBottomPanel::bottom("fx_bookmarks")
        };
        panel.exact_height(h).frame(
            egui::Frame::none().fill(bar_bg)
        ).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.label(RichText::new("收藏夹").size(11.0).color(hex("#B3B1AD")));
                ui.separator();
                egui::ScrollArea::horizontal().id_source("bmbar").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
                        for (name, url) in &items {
                            if ui.add(egui::Button::new(RichText::new(name).size(11.5)).frame(false))
                                .on_hover_text(url).clicked() {
                                self.navigate_active(url);
                            }
                        }
                        if ui.add(egui::Button::new(RichText::new("+ 收藏当前页").size(11.0).color(hex("#FFD24A"))).frame(false)).clicked() {
                            self.toggle_bookmark();
                        }
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("管理").size(11.0).color(hex("#A9C8FF"))).frame(false)).clicked() {
                        self.show_bookmarks = !self.show_bookmarks;
                        self.show_history = false;
                    }
                    ui.label(RichText::new("Rust · V8 · 原生渲染").size(11.0).color(hex("#81D4A0")));
                });
            });
        });
    }

    fn paint_content(&mut self, ctx: &egui::Context) {
        let bg = self.content_bg();
        egui::CentralPanel::default().frame(egui::Frame::none().fill(bg))
            .show(ctx, |ui| {
                self.viewport_w = ui.available_width().max(400.0) as u32;
                self.viewport_h = ui.available_height().max(300.0) as u32;
                if self.active_tab().is_home {
                    self.paint_home(ui);
                    return;
                }
                self.forward_keyboard(ctx);
                let scroll = egui::ScrollArea::vertical()
                    .id_source(("scroll", self.active_tab().id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let avail_w = ui.available_width();
                        let snapshot = {
                            let tab = self.active_tab_mut();
                            tab.texture.as_ref().map(|tex| {
                                let scale = avail_w / tab.css_size.x;
                                let disp = Vec2::new(avail_w, tab.css_size.y * scale);
                                tab.display_size = disp;
                                (tex.id(), tab.css_size, tab.scroll_y, tab.id, disp)
                            })
                        };
                        if let Some((tex_id, css_size, scroll_y, id, disp)) = snapshot {
                            let img = egui::Image::new((tex_id, disp)).sense(egui::Sense::click_and_drag());
                            let resp = ui.add(img);
                            if resp.clicked() || resp.drag_started() || resp.dragged() {
                                self.page_focused = true;
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    let css_scale = css_size.x / disp.x;
                                    let x = (pos.x - resp.rect.left()) * css_scale;
                                    let y = (pos.y - resp.rect.top() + scroll_y) * css_scale;
                                    let kind = if resp.drag_started() { "mousePressed" }
                                        else if resp.dragged() { "mouseMoved" }
                                        else { "mouseReleased" };
                                    self.send(EngineCommand::Mouse {
                                        tab: id, kind, x: x as f64, y: y as f64,
                                        button: "left", click_count: 1, delta_x: 0.0, delta_y: 0.0,
                                    });
                                    if kind == "mouseReleased" {
                                        let (w, h) = (self.viewport_w, self.viewport_h);
                                        std::thread::sleep(std::time::Duration::from_millis(600));
                                        self.send(EngineCommand::Capture { tab: id, width: w, height: h });
                                    }
                                }
                            }
                        } else {
                            ui.centered_and_justified(|ui| {
                                ui.spinner();
                                ui.label(RichText::new("Obscura 正在渲染页面…").size(15.0).color(hex("#B3B1AD")));
                            });
                        }
                    });
                self.active_tab_mut().scroll_y = scroll.state.offset.y;
                let scroll_delta = ctx.input(|i| i.smooth_scroll_delta.y);
                if scroll_delta.abs() > 1.0 && self.page_focused {
                    let tab = self.active_tab();
                    if tab.texture.is_some() {
                        let id = tab.id;
                        let scale = tab.css_size.x / tab.display_size.x.max(1.0);
                        let cx = (self.viewport_w as f32 * 0.5 * scale) as f64;
                        let cy = ((scroll.state.offset.y + self.viewport_h as f32 * 0.5) * scale) as f64;
                        self.send(EngineCommand::Mouse {
                            tab: id, kind: "mouseWheel", x: cx, y: cy,
                            button: "none", click_count: 0, delta_x: 0.0, delta_y: -(scroll_delta * scale) as f64,
                        });
                    }
                }
            });
    }

    fn forward_keyboard(&mut self, ctx: &egui::Context) {
        if !self.page_focused || self.address_focused || self.active_tab().is_home { return; }
        let events = ctx.input(|i| i.events.clone());
        let tab = self.active_tab().id;
        let modifiers = ctx.input(|i| {
            let mut m = 0;
            if i.modifiers.shift { m |= 8; }
            if i.modifiers.ctrl { m |= 2; }
            if i.modifiers.alt { m |= 1; }
            if i.modifiers.command { m |= 4; }
            m
        });
        for ev in events {
            // 浏览器级快捷键由 update 统一处理，不转发给网页
            if matches!(ev, egui::Event::Key { modifiers, .. } if modifiers.ctrl || modifiers.command) {
                continue;
            }
            match ev {
                egui::Event::Text(t) => {
                    for ch in t.chars() {
                        if ch.is_control() { continue; }
                        let s = ch.to_string();
                        let (key, code, vk) = char_key(ch);
                        self.send(EngineCommand::Key { tab, kind: "char", text: Some(s.clone()), key: key.clone(), code: code.clone(), vk, modifiers });
                        self.send(EngineCommand::Key { tab, kind: "keyDown", text: Some(s), key: key.clone(), code: code.clone(), vk, modifiers });
                        self.send(EngineCommand::Key { tab, kind: "keyUp", text: None, key, code, vk, modifiers });
                    }
                }
                egui::Event::Key { key, pressed, .. } => {
                    let kind = if pressed { "keyDown" } else { "keyUp" };
                    let (k, code, vk) = egui_key(key);
                    let text = if pressed && k.len() == 1 { Some(k.clone()) } else { None };
                    self.send(EngineCommand::Key { tab, kind, text, key: k, code, vk, modifiers });
                }
                _ => {}
            }
        }
    }

    fn paint_home(&mut self, ui: &mut egui::Ui) {
        let recent: Vec<(String, String)> = if self.private_mode { Vec::new() } else {
            self.history.iter().take(6).map(|h| (store::pretty_title(&h.title, &h.url), h.url.clone())).collect()
        };
        let bookmarks: Vec<(String, String)> = self.bookmarks.iter().take(12)
            .map(|b| (b.title.clone(), b.url.clone())).collect();
        ui.vertical_centered(|ui| {
            ui.add_space(38.0);
            tomur_emblem(ui, 46.0);
            ui.add_space(12.0);
            ui.label(RichText::new("托木尔浏览器").size(38.0).strong().color(hex("#FFF1E6")));
            ui.add_space(4.0);
            ui.label(RichText::new("天山最高峰 · Firefox 风格界面 · Obscura Rust/V8 内核")
                .size(14.0).color(hex("#B3B1AD")));
            if self.private_mode {
                ui.add_space(8.0);
                let (r, _) = ui.allocate_exact_size(Vec2::new(300.0, 26.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 13.0, hex("#4C3280"));
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "无痕浏览 · 不保存历史与表单数据",
                    egui::FontId::proportional(11.5), hex("#FFFFFF"));
            }
            ui.add_space(22.0);

            ui.allocate_ui_with_layout(Vec2::new(620.0, 52.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let start = ui.cursor().min;
                ui.painter().rect_filled(egui::Rect::from_min_size(start, Vec2::new(620.0, 48.0)), 24.0, hex("#2B2A33"));
                ui.allocate_ui_at_rect(egui::Rect::from_min_size(start, Vec2::new(620.0, 48.0)), |ui| {
                    ui.add_space(18.0);
                    ui.label("S");
                    let resp = ui.add(egui::TextEdit::singleline(&mut self.address)
                        .frame(false).hint_text("搜索或输入网址，回车访问")
                        .desired_width(540.0).font(egui::FontId::proportional(15.0)));
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let q = self.address.clone();
                        self.navigate_active(&q);
                    }
                });
            });
            ui.add_space(26.0);

            let badges = [
                ("Rust 引擎", "30MB 级内存占用"),
                ("V8 执行 JS", "动态网页真实渲染"),
                ("原生渲染", "截图 / PDF / 屏幕流"),
                ("Apache-2.0", "完全免费开源"),
            ];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 0.0);
                for (title, desc) in badges {
                    egui::Frame::none().fill(hex("#24232B")).stroke(egui::Stroke::new(1.0_f32, hex("#3E3D48")))
                        .rounding(egui::Rounding::same(10.0)).inner_margin(egui::Margin::same(12.0)).show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(title).size(13.0).strong().color(hex("#D6F0A0")));
                            ui.label(RichText::new(desc).size(11.0).color(hex("#B3B1AD")));
                        });
                    });
                }
            });

            ui.add_space(26.0);
            ui.label(RichText::new("收藏夹快捷方式").size(14.0).strong().color(hex("#FBF9F8")));
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                for (name, url) in &bookmarks {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(150.0, 62.0), egui::Sense::click());
                    let bg = if resp.hovered() { hex("#3A3944") } else { hex("#24232B") };
                    ui.painter().rect_filled(rect, 10.0, bg);
                    let short = if name.chars().count() > 14 { format!("{}…", name.chars().take(13).collect::<String>()) } else { name.clone() };
                    ui.painter().text(rect.center() + Vec2::new(0.0, -8.0), egui::Align2::CENTER_CENTER,
                        short, egui::FontId::proportional(13.0), hex("#FBF9F8"));
                    ui.painter().text(rect.center() + Vec2::new(0.0, 11.0), egui::Align2::CENTER_CENTER,
                        url.trim_start_matches("https://").trim_start_matches("http://"), egui::FontId::proportional(9.5), hex("#B3B1AD"));
                    if resp.clicked() { self.navigate_active(url); }
                }
            });
            if !recent.is_empty() {
                ui.add_space(24.0);
                ui.label(RichText::new("最近访问").size(14.0).strong().color(hex("#FBF9F8")));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);
                    for (name, url) in &recent {
                        let short = if name.chars().count() > 16 { format!("{}…", name.chars().take(15).collect::<String>()) } else { name.clone() };
                        if ui.add(egui::Button::new(RichText::new(format!("◷ {short}")).size(11.5)).frame(true))
                            .on_hover_text(url).clicked() {
                            self.navigate_active(url);
                        }
                    }
                });
            }
            ui.add_space(20.0);
            ui.label(RichText::new(&self.status).size(11.0).color(hex("#81D4A0")));
        });
    }

    fn paint_statusbar(&mut self, ctx: &egui::Context) {
        if !self.settings.show_status_bar { return; }
        let bg = self.bar_bg();
        egui::TopBottomPanel::bottom("fx_status").exact_height(24.0).frame(
            egui::Frame::none().fill(bg)
        ).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("●").size(10.0).color(if self.ready() { hex("#81D4A0") } else { hex("#FFB86C") }));
                ui.label(RichText::new(&self.status).size(10.5).color(hex("#B3B1AD")));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(if self.private_mode { "无痕浏览 · Obscura 0.3.0" } else { "Obscura 0.3.0 · Firefox UI" })
                        .size(10.5).color(if self.private_mode { self.accent() } else { hex("#B3B1AD") }));
                    ui.separator();
                    if self.active_tab().busy { ui.spinner(); }
                });
            });
        });
    }

    fn paint_overlays(&mut self, ctx: &egui::Context) {
        if self.show_menu {
            let mut open = true;
            egui::Window::new("菜单").collapsible(false).resizable(false)
                .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-10.0, 128.0))
                .open(&mut open).show(ctx, |ui| {
                ui.set_min_width(210.0);
                let item = |ui: &mut egui::Ui, s: &str| ui.add(egui::Button::new(s).frame(false)).clicked();
                if item(ui, "+ 新建标签页 (Ctrl+T)") { self.new_tab("about:home"); }
                if item(ui, "H 返回主页") { self.go_home(); }
                if item(ui, "↻ 重新加载 (Ctrl+R)") {
                    let id = self.active_tab().id;
                    self.send(EngineCommand::Reload { tab: id, width: self.viewport_w, height: self.viewport_h });
                }
                ui.separator();
                if item(ui, "★ 收藏当前页 (Ctrl+D)") { self.toggle_bookmark(); }
                if item(ui, "★ 收藏夹管理 (Ctrl+Shift+O)") { self.show_bookmarks = true; self.show_history = false; self.show_settings = false; }
                if item(ui, "◷ 历史记录 (Ctrl+H)") { self.show_history = true; self.show_bookmarks = false; self.show_settings = false; }
                if item(ui, if self.private_mode { "◉ 退出无痕浏览 (Ctrl+Shift+P)" } else { "◌ 新建无痕浏览 (Ctrl+Shift+P)" }) {
                    self.toggle_private();
                }
                ui.separator();
                if item(ui, "↓ 抓取纯文本 (text)") {
                    self.extract_mode = "text".into(); self.show_extract = true;
                    let id = self.active_tab().id; self.send(EngineCommand::Extract { tab: id, mode: "text".into() });
                }
                if item(ui, "抓取链接 (links)") {
                    self.extract_mode = "links".into(); self.show_extract = true;
                    let id = self.active_tab().id; self.send(EngineCommand::Extract { tab: id, mode: "links".into() });
                }
                if item(ui, "<> 抓取 HTML") {
                    self.extract_mode = "html".into(); self.show_extract = true;
                    let id = self.active_tab().id; self.send(EngineCommand::Extract { tab: id, mode: "html".into() });
                }
                ui.separator();
                if item(ui, "⚙ 设置") { self.show_settings = true; self.show_menu = false; }
                if item(ui, "关于 托木尔浏览器") { self.show_about = true; }
            });
            if !open { self.show_menu = false; }
        }
        self.paint_bookmarks_window(ctx);
        self.paint_history_window(ctx);
        self.paint_settings_window(ctx);
        if self.show_extract {
            let mut open = true;
            egui::Window::new("Obscura 页面抓取").collapsible(false).resizable(true)
                .default_size(Vec2::new(520.0, 320.0))
                .open(&mut open).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("输出格式:");
                    for (k, label) in [("text", "纯文本"), ("links", "链接"), ("html", "HTML")] {
                        if ui.selectable_label(self.extract_mode == k, label).clicked() {
                            self.extract_mode = k.into();
                            let id = self.active_tab().id;
                            self.send(EngineCommand::Extract { tab: id, mode: k.into() });
                        }
                    }
                    if ui.button("立即抓取").clicked() {
                        let id = self.active_tab().id;
                        self.send(EngineCommand::Extract { tab: id, mode: self.extract_mode.clone() });
                    }
                });
                ui.label(RichText::new(format!("结果自动保存到 {}{}extract-*.txt",
                    store::data_dir_hint(), std::path::MAIN_SEPARATOR)).size(11.0).color(hex("#B3B1AD")));
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.label(RichText::new(&self.extract_result).size(11.0));
                });
            });
            if !open { self.show_extract = false; }
        }
        if self.show_about {
            let mut open = true;
            egui::Window::new("关于 托木尔浏览器").collapsible(false).resizable(false)
                .min_width(560.0)
                .open(&mut open).show(ctx, |ui| {
                em_wave_badge(ui);
                ui.add_space(8.0);
                ui.label("托木尔浏览器 v1.0.0 · 取名自新疆天山最高峰托木尔峰");
                ui.label("用户界面：仿 Firefox（Firefox-style UI）");
                ui.label("浏览器内核：Obscura v0.3.0（Apache-2.0，Rust + V8，无 Chromium 依赖）");
                ui.label("交互通道：Chrome DevTools Protocol (CDP)");
                ui.label(format!("运行平台：{} · 渲染内核随安装包内置，安装即用", platform_label()));
                ui.label("内置功能：多标签页、收藏夹、历史记录、无痕浏览、Firefox 风格设置中心、前进/后退、刷新、点击/输入/滚动、页面抓取");
                ui.add_space(8.0);
                ui.label(RichText::new("内核来源：github.com/h4ckf0r0day/obscura").color(hex("#A9C8FF")));
            });
            if !open { self.show_about = false; }
        }
    }

    fn commit_settings(&self, ctx: &egui::Context) {
        store::save_settings(&self.settings);
        self.apply_visuals(ctx);
        self.push_engine_settings();
    }

    fn paint_bookmarks_window(&mut self, ctx: &egui::Context) {
        if !self.show_bookmarks { return; }
        let mut open = true;
        let mut del: Option<usize> = None;
        let mut open_url: Option<String> = None;
        let items: Vec<(String, String)> = self.bookmarks.iter().map(|b| (b.title.clone(), b.url.clone())).collect();
        let filter = self.bookmark_filter.clone();
        egui::Window::new("收藏夹管理").collapsible(false).resizable(false)
            .fixed_size(Vec2::new(580.0, 380.0))
            .open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("搜索:");
                ui.text_edit_singleline(&mut self.bookmark_filter);
                if ui.button("+ 收藏当前页").clicked() { self.toggle_bookmark(); }
                if ui.button("导出 HTML").clicked() {
                    let mut html = String::from("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<DL><p>\n");
                    for b in &self.bookmarks {
                        html.push_str(&format!("    <DT><A HREF=\"{}\">{}</A>\n", b.url, b.title));
                    }
                    html.push_str("</DL><p>\n");
                    let out = store::data_dir().join("bookmarks-export.html");
                    let _ = std::fs::write(&out, &html);
                    self.status = format!("收藏夹已导出 → {}", out.display());
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, (title, url)) in items.iter().enumerate() {
                    if !filter.is_empty() && !title.to_lowercase().contains(&filter.to_lowercase())
                        && !url.to_lowercase().contains(&filter.to_lowercase()) { continue; }
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(RichText::new(title).size(12.5)).frame(false)).clicked() {
                            open_url = Some(url.clone());
                        }
                        ui.label(RichText::new(url).size(10.5).color(hex("#9B9AA5")));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new("删除").size(11.0).color(hex("#FF9B9B"))).frame(false)).clicked() {
                                del = Some(i);
                            }
                        });
                    });
                }
            });
        });
        if !open { self.show_bookmarks = false; }
        if let Some(i) = del {
            if i < self.bookmarks.len() {
                let b = self.bookmarks.remove(i);
                store::save_bookmarks(&self.bookmarks);
                self.status = format!("已删除收藏 · {}", b.title);
            }
        }
        if let Some(u) = open_url { self.navigate_active(&u); }
    }

    fn paint_history_window(&mut self, ctx: &egui::Context) {
        if !self.show_history { return; }
        let mut open = true;
        let mut del: Option<usize> = None;
        let mut open_url: Option<String> = None;
        let mut clear_all = false;
        let filter = self.history_filter.clone();
        let items: Vec<(String, String, String)> = self.history.iter().map(|h| (
            store::pretty_title(&h.title, &h.url), h.url.clone(), store::fmt_ago(h.ts)
        )).collect();
        egui::Window::new("历史记录").collapsible(false).resizable(false)
            .fixed_size(Vec2::new(620.0, 400.0))
            .open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("搜索:");
                ui.text_edit_singleline(&mut self.history_filter);
                if ui.button("清空历史").clicked() { clear_all = true; }
            });
            ui.separator();
            if self.private_mode {
                ui.label(RichText::new("无痕浏览中 · 当前会话不记录历史").color(self.accent()));
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (i, (title, url, ago)) in items.iter().enumerate() {
                    if !filter.is_empty() && !title.to_lowercase().contains(&filter.to_lowercase())
                        && !url.to_lowercase().contains(&filter.to_lowercase()) { continue; }
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(RichText::new(title).size(12.5)).frame(false)).clicked() {
                            open_url = Some(url.clone());
                        }
                        ui.label(RichText::new(format!("{ago} · {url}")).size(10.5).color(hex("#9B9AA5")));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new("删除").size(11.0).color(hex("#FF9B9B"))).frame(false)).clicked() {
                                del = Some(i);
                            }
                        });
                    });
                }
            });
        });
        if !open { self.show_history = false; }
        if let Some(i) = del {
            if i < self.history.len() {
                self.history.remove(i);
                store::save_history(&self.history);
            }
        }
        if clear_all {
            self.history.clear();
            store::save_history(&self.history);
            self.status = "浏览历史已清空".into();
        }
        if let Some(u) = open_url { self.navigate_active(&u); }
    }

    fn paint_settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings { return; }
        let mut open = true;
        let mut changed = false;
        let mut action: Option<&'static str> = None;
        let sec = self.settings_section;
        let accent = self.accent();

        egui::Window::new("设置 · 托木尔浏览器")
            .fixed_size(Vec2::new(760.0, 500.0))
            .collapsible(false).resizable(false)
            .open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(Vec2::new(146.0, 440.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.add_space(4.0);
                    ui.label(RichText::new("设置").size(16.0).strong());
                    ui.add_space(8.0);
                    let sections = [
                        (SettingsSection::General, "常规"),
                        (SettingsSection::Home, "主页与启动"),
                        (SettingsSection::Search, "搜索"),
                        (SettingsSection::Privacy, "隐私与安全"),
                        (SettingsSection::Appearance, "外观"),
                        (SettingsSection::Tabs, "标签页与抓取"),
                        (SettingsSection::Data, "收藏夹与数据"),
                        (SettingsSection::About, "关于内核"),
                    ];
                    for (s, label) in sections {
                        let sel = sec == s;
                        let btn = egui::Button::new(
                            RichText::new(label).size(12.5).color(if sel { hex("#FFFFFF") } else { hex("#B3B1AD") }))
                            .frame(sel)
                            .fill(if sel { accent.linear_multiply(0.28) } else { Color32::TRANSPARENT })
                            .min_size(Vec2::new(138.0, 30.0));
                        if ui.add(btn).clicked() { self.settings_section = s; }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.allocate_ui_with_layout(Vec2::new(560.0, 100.0),
                        egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    match sec {
                        SettingsSection::General => {
                            let s = &mut self.settings;
                            ui.heading("常规");
                            ui.add_space(6.0);
                            ui.label(RichText::new("界面缩放").size(12.5));
                            if ui.add(egui::Slider::new(&mut s.ui_scale, 0.8..=1.3).text("x")).changed() { changed = true; }
                            ui.label(RichText::new("紧凑模式（减小标签栏与工具栏高度）").size(12.5));
                            if ui.checkbox(&mut s.compact, "启用紧凑模式").changed() { changed = true; }
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("默认浏览器").size(13.0).strong());
                            ui.label(RichText::new("将托木尔浏览器设为系统默认网页浏览器（打开系统设置）").size(11.5).color(hex("#B3B1AD")));
                            if ui.button("设为默认浏览器…").clicked() { action = Some("default_browser"); }
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("键盘快捷键").size(13.0).strong());
                            for line in [
                                "Ctrl+T 新建标签页 · Ctrl+W 关闭标签页 · Ctrl+L 聚焦地址栏",
                                "Ctrl+D 收藏当前页 · Ctrl+Shift+O 收藏夹管理",
                                "Ctrl+H 历史记录 · Ctrl+Shift+P 无痕浏览 · Ctrl+R 刷新",
                            ] {
                                ui.label(RichText::new(line).size(11.5).color(hex("#B3B1AD")));
                            }
                        }
                        SettingsSection::Home => {
                            let current_url = self.active_tab().url.clone();
                            ui.heading("主页与启动");
                            ui.add_space(6.0);
                            ui.label(RichText::new("主页").size(13.0).strong());
                            let is_default = self.settings.home_url == "about:home";
                            if ui.radio(is_default, "内置托木尔新标签页").clicked() {
                                self.settings.home_url = "about:home".into();
                                self.settings_home_edit = "about:home".into(); changed = true;
                            }
                            if ui.radio(!is_default, "自定义网址").clicked() {
                                if self.settings_home_edit.trim().is_empty() || self.settings_home_edit == "about:home" {
                                    self.settings_home_edit = "https://www.bing.com".into();
                                }
                                self.settings.home_url = self.settings_home_edit.clone(); changed = true;
                            }
                            ui.horizontal(|ui| {
                                ui.add_space(22.0);
                                if ui.text_edit_singleline(&mut self.settings_home_edit).changed() {
                                    self.settings.home_url = self.settings_home_edit.clone(); changed = true;
                                }
                                if ui.button("使用当前页").clicked() {
                                    if !current_url.starts_with("about:") {
                                        self.settings_home_edit = current_url.clone();
                                        self.settings.home_url = current_url.clone(); changed = true;
                                    }
                                }
                            });
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("启动时").size(13.0).strong());
                            for (k, label) in [("newtab", "打开新标签页"), ("home", "打开主页"), ("restore", "恢复上次会话")] {
                                if ui.radio(self.settings.startup == k, label).clicked() {
                                    self.settings.startup = k.into(); changed = true;
                                }
                            }
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("新标签页").size(13.0).strong());
                            if ui.radio(self.settings.new_tab_page == "home", "显示内置主页（搜索、收藏夹、最近访问）").clicked() {
                                self.settings.new_tab_page = "home".into(); changed = true;
                            }
                            if ui.radio(self.settings.new_tab_page == "blank", "显示空白页").clicked() {
                                self.settings.new_tab_page = "blank".into(); changed = true;
                            }
                        }
                        SettingsSection::Search => {
                            let s = &mut self.settings;
                            ui.heading("搜索");
                            ui.add_space(6.0);
                            ui.label(RichText::new("默认搜索引擎").size(13.0).strong());
                            ui.label(RichText::new("在地址栏输入关键词时使用该引擎搜索").size(11.5).color(hex("#B3B1AD")));
                            for (k, label) in [
                                ("bing", "Bing（必应）"),
                                ("baidu", "百度"),
                                ("google", "Google"),
                                ("duckduckgo", "DuckDuckGo"),
                            ] {
                                if ui.radio(s.search_engine == k, label).clicked() {
                                    s.search_engine = k.into(); changed = true;
                                }
                            }
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("地址栏建议").size(13.0).strong());
                            if ui.checkbox(&mut s.address_suggestions, "输入时显示收藏夹与历史记录匹配建议").changed() { changed = true; }
                        }
                        SettingsSection::Privacy => {
                            let s = &mut self.settings;
                            ui.heading("隐私与安全");
                            ui.add_space(6.0);
                            ui.label(RichText::new("增强型跟踪保护").size(13.0).strong());
                            ui.label(RichText::new("通过 Obscura CDP Network.setBlockedURLs 拦截已知跟踪与广告域名").size(11.5).color(hex("#B3B1AD")));
                            for (k, label) in [("standard", "标准（拦截常见跟踪器）"), ("strict", "严格（拦截更多广告与跟踪器）"), ("off", "关闭")] {
                                if ui.radio(s.tracking_protection == k, label).clicked() {
                                    s.tracking_protection = k.into(); changed = true;
                                }
                            }
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("历史记录").size(13.0).strong());
                            if ui.checkbox(&mut s.record_history, "记录浏览历史").changed() { changed = true; }
                            if ui.checkbox(&mut s.clear_history_on_exit, "退出时清除浏览历史").changed() { changed = true; }
                            ui.horizontal(|ui| {
                                if ui.button("清除浏览数据").clicked() { action = Some("clear_history"); }
                                if ui.button(if self.private_mode { "退出无痕浏览" } else { "开启无痕浏览" }).clicked() {
                                    action = Some("private");
                                }
                            });
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("无痕浏览不会保存历史记录、搜索记录或表单数据；关闭无痕标签页即销毁会话。")
                                .size(11.5).color(hex("#B3B1AD")));
                            ui.label(RichText::new("注意：Obscura 引擎不提供 Chromium 的 HTTPS-Only / 密码管理器 / WebExtensions，本设置页不做虚假开关。")
                                .size(11.0).color(hex("#9B9AA5")));
                        }
                        SettingsSection::Appearance => {
                            let s = &mut self.settings;
                            ui.heading("外观");
                            ui.add_space(6.0);
                            ui.label(RichText::new("浏览器主题").size(13.0).strong());
                            for (k, label) in [("dark", "Firefox 深色（橙色）"), ("aurora", "极光紫"), ("sky", "天山蓝")] {
                                if ui.radio(s.theme == k, label).clicked() { s.theme = k.into(); changed = true; }
                            }
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("工具栏与栏位").size(13.0).strong());
                            if ui.checkbox(&mut s.show_bookmarks_bar, "显示收藏夹栏").changed() { changed = true; }
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                if ui.radio(s.bookmarks_pos == "top", "顶部").clicked() { s.bookmarks_pos = "top".into(); changed = true; }
                                if ui.radio(s.bookmarks_pos == "bottom", "底部").clicked() { s.bookmarks_pos = "bottom".into(); changed = true; }
                            });
                            if ui.checkbox(&mut s.show_status_bar, "显示底部状态栏").changed() { changed = true; }
                            if ui.checkbox(&mut s.show_nav_extra, "显示历史 / 无痕 / 抓取按钮").changed() { changed = true; }
                            if ui.checkbox(&mut s.show_bookmark_star, "显示地址栏收藏星标").changed() { changed = true; }
                        }
                        SettingsSection::Tabs => {
                            let s = &mut self.settings;
                            ui.heading("标签页与抓取");
                            ui.add_space(6.0);
                            ui.label(RichText::new("页面缩放（通过 Obscura 注入页面样式）").size(13.0).strong());
                            ui.horizontal(|ui| {
                                if ui.add(egui::Slider::new(&mut s.page_zoom, 0.75..=1.5).text("x")).changed() { changed = true; }
                                if ui.button("重置 100%").clicked() { s.page_zoom = 1.0; changed = true; }
                            });
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("页面抓取输出目录").size(13.0).strong());
                            ui.label(RichText::new(format!("留空则保存到 {}（text / links / html）", store::data_dir_hint()))
                                .size(11.5).color(hex("#B3B1AD")));
                            if ui.text_edit_singleline(&mut s.extract_dir).changed() { changed = true; }
                        }
                        SettingsSection::Data => {
                            ui.heading("收藏夹与数据");
                            ui.add_space(6.0);
                            ui.label(RichText::new(format!("当前收藏夹：{} 条 · 历史记录：{} 条", self.bookmarks.len(), self.history.len())).size(12.5));
                            ui.horizontal(|ui| {
                                if ui.button("管理收藏夹").clicked() { action = Some("bookmarks"); }
                                if ui.button("查看历史记录").clicked() { action = Some("history"); }
                            });
                            ui.add_space(8.0);
                            ui.separator();
                            ui.label(RichText::new("导入 Firefox / Chrome 书签 HTML").size(13.0).strong());
                            ui.horizontal(|ui| {
                                ui.text_edit_singleline(&mut self.settings_import_path);
                                if ui.button("导入").clicked() { action = Some("import_bookmarks"); }
                            });
                            ui.label(RichText::new("填写 bookmarks.html 的完整路径后点击导入，可与现有收藏夹合并。")
                                .size(11.0).color(hex("#B3B1AD")));
                            ui.add_space(8.0);
                            ui.separator();
                            if ui.button("恢复默认设置").clicked() { action = Some("reset_settings"); }
                        }
                        SettingsSection::About => {
                            ui.heading("关于内核");
                            ui.add_space(6.0);
                            ui.label("托木尔浏览器 v1.0.0 · 取名自新疆天山最高峰托木尔峰");
                            ui.label("界面：仿 Firefox");
                            ui.label("渲染内核：Obscura v0.3.0（Apache-2.0，Rust + V8）");
                            ui.label("交互通道：Chrome DevTools Protocol (CDP)");
                            ui.label(RichText::new("不使用 Chromium、Edge WebView2 或系统自带网页组件渲染任何页面。")
                                .color(accent));
                            ui.add_space(8.0);
                            ui.label(RichText::new("内核源码：github.com/h4ckf0r0day/obscura").color(hex("#A9C8FF")));
                        }
                    }
                    });
                });
            });
        });
        if !open { self.show_settings = false; }
        if changed { self.commit_settings(ctx); }
        match action {
            Some("clear_history") => {
                self.history.clear(); store::save_history(&self.history);
                self.status = "浏览历史已清空".into();
            }
            Some("private") => { self.toggle_private(); }
            Some("bookmarks") => { self.show_bookmarks = true; self.show_history = false; self.show_settings = false; }
            Some("history") => { self.show_history = true; self.show_bookmarks = false; self.show_settings = false; }
            Some("default_browser") => {
                #[cfg(windows)]
                { let _ = std::process::Command::new("cmd").args(["/C", "start", "ms-settings:defaultapps"]).spawn(); }
                #[cfg(not(windows))]
                { let _ = std::process::Command::new("xdg-settings").args(["set", "default-web-browser", "tomurbrowser.desktop"]).spawn(); }
                self.status = "已打开系统默认浏览器设置".into();
            }
            Some("reset_settings") => {
                self.settings = store::Settings::default();
                self.settings_home_edit = self.settings.home_url.clone();
                self.commit_settings(ctx);
                self.status = "已恢复默认设置".into();
            }
            Some("import_bookmarks") => {
                let path = self.settings_import_path.trim().to_string();
                if let Ok(html) = std::fs::read_to_string(&path) {
                    let mut added = 0;
                    for line in html.lines() {
                        if let Some(hi) = line.find("HREF=\"") {
                            let rest = &line[hi + 6..];
                            if let Some(e) = rest.find('"') {
                                let url = rest[..e].trim().to_string();
                                let title = if let Some(gt) = rest[e..].find('>') {
                                    let tail = &rest[e + gt + 1..];
                                    let end = tail.find('<').unwrap_or(tail.len());
                                    tail[..end].trim().to_string()
                                } else { url.clone() };
                                if (url.starts_with("http://") || url.starts_with("https://")) && !self.is_bookmarked(&url) {
                                    self.bookmarks.push(store::Bookmark { title, url, ts: store::now() });
                                    added += 1;
                                }
                            }
                        }
                    }
                    store::save_bookmarks(&self.bookmarks);
                    self.status = format!("已从书签 HTML 导入 {added} 条收藏");
                } else {
                    self.status = format!("无法读取书签文件: {path}");
                }
            }
            _ => {}
        }
    }
}

impl eframe::App for TomurApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(std::time::Duration::from_millis(80));
        self.apply_visuals(ctx);
        let mut shortcut = false;
        if ctx.input(|i| i.modifiers.ctrl && !i.modifiers.alt) {
            let shift = ctx.input(|i| i.modifiers.shift);
            if !shift {
                if ctx.input(|i| i.key_pressed(egui::Key::D)) { self.toggle_bookmark(); shortcut = true; }
                if ctx.input(|i| i.key_pressed(egui::Key::H)) {
                    self.show_history = !self.show_history; self.show_bookmarks = false; self.show_settings = false; shortcut = true;
                }
                if ctx.input(|i| i.key_pressed(egui::Key::T)) { self.new_tab("about:home"); shortcut = true; }
                if ctx.input(|i| i.key_pressed(egui::Key::W)) { let i = self.active_idx(); self.close_tab(i); shortcut = true; }
                if ctx.input(|i| i.key_pressed(egui::Key::R)) {
                    let id = self.active_tab().id;
                    self.send(EngineCommand::Reload { tab: id, width: self.viewport_w, height: self.viewport_h });
                    shortcut = true;
                }
                if ctx.input(|i| i.key_pressed(egui::Key::L)) {
                    self.sync_address();
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new("tomur-address")));
                    shortcut = true;
                }
            } else if ctx.input(|i| i.key_pressed(egui::Key::O)) {
                self.show_bookmarks = !self.show_bookmarks; self.show_history = false; self.show_settings = false; shortcut = true;
            } else if ctx.input(|i| i.key_pressed(egui::Key::P)) {
                self.toggle_private(); shortcut = true;
            }
        }

        self.drain_events(ctx);
        self.paint_titlebar(ctx);
        self.paint_navbar(ctx);
        if self.settings.show_bookmarks_bar && self.settings.bookmarks_pos == "top" {
            self.paint_bookmarks(ctx, true);
        }
        self.paint_content(ctx);
        if self.settings.show_bookmarks_bar && self.settings.bookmarks_pos == "bottom" {
            self.paint_bookmarks(ctx, false);
        }
        self.paint_statusbar(ctx);
        self.paint_overlays(ctx);

        // 地址栏建议下拉（仅当地址栏聚焦且有输入时）
        let suggestions = if self.address_focused { self.address_suggestions() } else { Vec::new() };
        if !suggestions.is_empty() {
            let mut picked: Option<String> = None;
            egui::Window::new("地址栏建议").collapsible(false).resizable(false).title_bar(false)
                .anchor(egui::Align2::LEFT_TOP, Vec2::new(74.0, if self.settings.compact { 76.0 } else { 88.0 }))
                .frame(egui::Frame::none().fill(self.panel_bg()).stroke(egui::Stroke::new(1.0, hex("#4A4956")))
                    .rounding(8.0).inner_margin(egui::Margin::same(6.0)))
                .show(ctx, |ui| {
                ui.set_min_width(420.0);
                for (label, url) in suggestions {
                    if ui.add(egui::Button::new(RichText::new(format!("{label}   ")).size(12.0))
                        .frame(false)).clicked() { picked = Some(url.clone()); }
                }
            });
            if let Some(url) = picked {
                self.navigate_active(&url);
                self.address_focused = false;
            }
        }
        let _ = shortcut;
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.settings.clear_history_on_exit {
            self.history.clear();
            store::save_history(&self.history);
        }
    }
}

fn hex(s: &str) -> Color32 {
    let s = s.trim_start_matches('#');
    let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(0);
    let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(0);
    let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(0);
    Color32::from_rgb(r, g, b)
}

fn tomur_emblem(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(size, size), egui::Sense::hover());
    let c = rect.center();
    let r = size * 0.5;
    ui.painter().circle_filled(c, r, hex("#FF713A"));
    ui.painter().circle_stroke(c, r, egui::Stroke::new(1.5, hex("#FFD8B8")));
    // 远山
    ui.painter().add(egui::Shape::convex_polygon(
        vec![c + Vec2::new(-r * 0.82, r * 0.42), c + Vec2::new(-r * 0.44, -r * 0.34), c + Vec2::new(-r * 0.02, r * 0.42)],
        hex("#FFD8B8"), Stroke::NONE));
    ui.painter().add(egui::Shape::convex_polygon(
        vec![c + Vec2::new(r * 0.02, r * 0.42), c + Vec2::new(r * 0.48, -r * 0.28), c + Vec2::new(r * 0.84, r * 0.42)],
        hex("#FFD8B8"), Stroke::NONE));
    // 托木尔主峰
    ui.painter().add(egui::Shape::convex_polygon(
        vec![c + Vec2::new(-r * 0.72, r * 0.46), c + Vec2::new(0.0, -r * 0.82), c + Vec2::new(r * 0.72, r * 0.46)],
        hex("#FFF6EE"), Stroke::NONE));
    // 雪线阴影（冰川蓝）
    ui.painter().add(egui::Shape::convex_polygon(
        vec![c + Vec2::new(0.0, -r * 0.82), c + Vec2::new(r * 0.72, r * 0.46), c + Vec2::new(r * 0.16, r * 0.46), c + Vec2::new(0.0, r * 0.02)],
        hex("#E6F2FA"), Stroke::NONE));
    // 雪顶
    ui.painter().add(egui::Shape::convex_polygon(
        vec![c + Vec2::new(-r * 0.30, -r * 0.28), c + Vec2::new(0.0, -r * 0.82), c + Vec2::new(r * 0.30, -r * 0.28), c + Vec2::new(r * 0.10, -r * 0.38), c + Vec2::new(-r * 0.08, -r * 0.22)],
        hex("#FFFFFF"), Stroke::NONE));
}

/// 关于面板里显示的运行平台标识。
fn platform_label() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "Windows x86_64",
        ("windows", "aarch64") => "Windows ARM64",
        ("linux", "x86_64") => "Linux x86_64 (DEB)",
        ("linux", "aarch64") => "Linux ARM64",
        ("macos", "aarch64") => "macOS Apple Silicon",
        ("macos", "x86_64") => "macOS x86_64",
        _ => Box::leak(format!("{} {}", std::env::consts::OS, std::env::consts::ARCH).into_boxed_str()),
    }
}

/// 电磁波标志：E 场（实线）与 B 场（虚线）相互垂直、同相传播；
/// 波长沿传播方向由 10 m 连续压缩到 0.1 m，下方为对数刻度标尺。
fn em_wave_badge(ui: &mut egui::Ui) {
    use egui::{pos2, Shape, Stroke};

    let w = 520.0_f32;
    let h = 150.0_f32;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 10.0, hex("#1B1A22"));
    p.rect_stroke(rect, 10.0, Stroke::new(1.0, hex("#34323C")));

    let left = rect.left() + 22.0;
    let right = rect.right() - 22.0;
    let span = right - left;
    let axis_y = rect.top() + 56.0;
    let amp = 28.0_f32;

    // 像素波长：左端代表 10 m，右端代表 0.1 m（示意比例，对数渐变）
    let lam_l = 150.0_f32;
    let lam_r = 18.0_f32;
    let ratio = lam_r / lam_l;
    let neg_ln_r = -(ratio.ln());
    let phase = |u: f32| -> f32 {
        std::f32::consts::TAU * (span / lam_l) * (ratio.powf(-u) - 1.0) / neg_ln_r
    };

    // 传播方向轴 + 箭头
    p.line_segment([pos2(left, axis_y), pos2(right, axis_y)], Stroke::new(1.0, hex("#4A4855")));
    p.add(Shape::convex_polygon(
        vec![pos2(right + 8.0, axis_y), pos2(right - 2.0, axis_y - 4.5), pos2(right - 2.0, axis_y + 4.5)],
        hex("#6B6975"), Stroke::NONE));

    // E 场（垂直于纸面方向的电场分量）与 B 场（斜向投影表示与 E 垂直）
    let n = 520usize;
    let mut e_pts: Vec<egui::Pos2> = Vec::with_capacity(n + 1);
    let mut b_pts: Vec<egui::Pos2> = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let u = i as f32 / n as f32;
        let x = left + span * u;
        let v = phase(u).sin();
        e_pts.push(pos2(x, axis_y - amp * v));
        b_pts.push(pos2(x + 0.36 * amp * v, axis_y - 0.36 * amp * v));
    }
    // B 场用虚线绘制，与 E 场实线区分
    let b_stroke = Stroke::new(1.6, hex("#7FB6FF"));
    let dash = 6usize;
    let gap = 4usize;
    let mut i = 0usize;
    while i < b_pts.len() {
        let end = (i + dash + 1).min(b_pts.len());
        if end - i >= 2 {
            p.add(Shape::line(b_pts[i..end].to_vec(), b_stroke));
        }
        i += dash + gap;
    }
    p.add(Shape::line(e_pts, Stroke::new(2.2, hex("#FF713A"))));

    // 场强标注
    p.text(pos2(left + 4.0, rect.top() + 18.0), egui::Align2::LEFT_CENTER,
        "E 电场", egui::FontId::proportional(11.0), hex("#FF713A"));
    p.text(pos2(left + 54.0, rect.top() + 18.0), egui::Align2::LEFT_CENTER,
        "B 磁场", egui::FontId::proportional(11.0), hex("#7FB6FF"));
    p.text(pos2(right, rect.top() + 18.0), egui::Align2::RIGHT_CENTER,
        "电磁波 · 传播方向 →", egui::FontId::proportional(11.0), hex("#B3B1AD"));

    // 波长双箭头标注（取左端第一个完整波长）
    let lam_px = lam_l;
    let y_lam = axis_y + amp + 10.0;
    p.line_segment([pos2(left, y_lam), pos2(left + lam_px, y_lam)], Stroke::new(1.0, hex("#FFD24A")));
    for x in [left, left + lam_px] {
        p.line_segment([pos2(x, y_lam - 4.0), pos2(x, y_lam + 4.0)], Stroke::new(1.0, hex("#FFD24A")));
    }
    p.text(pos2(left + lam_px * 0.5, y_lam + 10.0), egui::Align2::CENTER_CENTER,
        "λ 波长", egui::FontId::proportional(10.5), hex("#FFD24A"));

    // 对数刻度标尺：10 m → 1 m → 0.1 m
    let ruler_y = rect.bottom() - 30.0;
    p.line_segment([pos2(left, ruler_y), pos2(right, ruler_y)], Stroke::new(1.2, hex("#5A5866")));
    let ticks: [(f32, &str, &str); 3] = [
        (0.0, "λ = 10 m", "30 MHz"),
        (0.5, "λ = 1 m", "300 MHz"),
        (1.0, "λ = 0.1 m", "3 GHz"),
    ];
    for (u, lam_txt, f_txt) in ticks {
        let x = left + span * u;
        p.line_segment([pos2(x, ruler_y - 5.0), pos2(x, ruler_y + 5.0)], Stroke::new(1.4, hex("#8E8C99")));
        let align = if u <= 0.0 { egui::Align2::LEFT_TOP } else if u >= 1.0 { egui::Align2::RIGHT_TOP } else { egui::Align2::CENTER_TOP };
        p.text(pos2(x, ruler_y + 8.0), align, lam_txt, egui::FontId::proportional(11.5), hex("#FBF9F8"));
        p.text(pos2(x, ruler_y + 21.0), align, f_txt, egui::FontId::proportional(9.5), hex("#8E8C99"));
    }
}

fn egui_key(key: egui::Key) -> (String, String, i32) {
    use egui::Key;
    match key {
        Key::Enter => ("Enter".into(), "Enter".into(), 13),
        Key::Backspace => ("Backspace".into(), "Backspace".into(), 8),
        Key::Tab => ("Tab".into(), "Tab".into(), 9),
        Key::Escape => ("Escape".into(), "Escape".into(), 27),
        Key::Space => (" ".into(), "Space".into(), 32),
        Key::ArrowDown => ("ArrowDown".into(), "ArrowDown".into(), 40),
        Key::ArrowUp => ("ArrowUp".into(), "ArrowUp".into(), 38),
        Key::ArrowLeft => ("ArrowLeft".into(), "ArrowLeft".into(), 37),
        Key::ArrowRight => ("ArrowRight".into(), "ArrowRight".into(), 39),
        Key::Home => ("Home".into(), "Home".into(), 36),
        Key::End => ("End".into(), "End".into(), 35),
        Key::PageUp => ("PageUp".into(), "PageUp".into(), 33),
        Key::PageDown => ("PageDown".into(), "PageDown".into(), 34),
        Key::Delete => ("Delete".into(), "Delete".into(), 46),
        Key::Insert => ("Insert".into(), "Insert".into(), 45),
        Key::A => ("a".into(), "KeyA".into(), 65), Key::B => ("b".into(), "KeyB".into(), 66),
        Key::C => ("c".into(), "KeyC".into(), 67), Key::D => ("d".into(), "KeyD".into(), 68),
        Key::E => ("e".into(), "KeyE".into(), 69), Key::F => ("f".into(), "KeyF".into(), 70),
        Key::G => ("g".into(), "KeyG".into(), 71), Key::H => ("h".into(), "KeyH".into(), 72),
        Key::I => ("i".into(), "KeyI".into(), 73), Key::J => ("j".into(), "KeyJ".into(), 74),
        Key::K => ("k".into(), "KeyK".into(), 75), Key::L => ("l".into(), "KeyL".into(), 76),
        Key::M => ("m".into(), "KeyM".into(), 77), Key::N => ("n".into(), "KeyN".into(), 78),
        Key::O => ("o".into(), "KeyO".into(), 79), Key::P => ("p".into(), "KeyP".into(), 80),
        Key::Q => ("q".into(), "KeyQ".into(), 81), Key::R => ("r".into(), "KeyR".into(), 82),
        Key::S => ("s".into(), "KeyS".into(), 83), Key::T => ("t".into(), "KeyT".into(), 84),
        Key::U => ("u".into(), "KeyU".into(), 85), Key::V => ("v".into(), "KeyV".into(), 86),
        Key::W => ("w".into(), "KeyW".into(), 87), Key::X => ("x".into(), "KeyX".into(), 88),
        Key::Y => ("y".into(), "KeyY".into(), 89), Key::Z => ("z".into(), "KeyZ".into(), 90),
        Key::Num0 => ("0".into(), "Digit0".into(), 48), Key::Num1 => ("1".into(), "Digit1".into(), 49),
        Key::Num2 => ("2".into(), "Digit2".into(), 50), Key::Num3 => ("3".into(), "Digit3".into(), 51),
        Key::Num4 => ("4".into(), "Digit4".into(), 52), Key::Num5 => ("5".into(), "Digit5".into(), 53),
        Key::Num6 => ("6".into(), "Digit6".into(), 54), Key::Num7 => ("7".into(), "Digit7".into(), 55),
        Key::Num8 => ("8".into(), "Digit8".into(), 56), Key::Num9 => ("9".into(), "Digit9".into(), 57),
        _ => (format!("{key:?}"), format!("{key:?}"), 0),
    }
}

fn char_key(ch: char) -> (String, String, i32) {
    if ch.is_ascii_alphanumeric() {
        let upper = ch.to_ascii_uppercase();
        let vk = upper as i32;
        let code = if ch.is_ascii_alphabetic() { format!("Key{upper}") } else { format!("Digit{ch}") };
        (ch.to_string(), code, vk)
    } else {
        (ch.to_string(), String::new(), 0)
    }
}
