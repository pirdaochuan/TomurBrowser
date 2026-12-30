use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::{connect, stream::MaybeTlsStream, Message, WebSocket};

pub type TabId = u64;

#[derive(Debug, Clone)]
pub enum EngineEvent {
    Status(String),
    TabUpdated {
        tab: TabId,
        title: String,
        url: String,
        png: Option<Vec<u8>>,
    },
    Error(String),
}

pub enum EngineCommand {
    NewTab { tab: TabId, url: String, width: u32, height: u32 },
    Navigate { tab: TabId, url: String, width: u32, height: u32 },
    Reload { tab: TabId, width: u32, height: u32 },
    GoBack { tab: TabId, width: u32, height: u32 },
    GoForward { tab: TabId, width: u32, height: u32 },
    Capture { tab: TabId, width: u32, height: u32 },
    Mouse {
        tab: TabId,
        kind: &'static str,
        x: f64,
        y: f64,
        button: &'static str,
        click_count: i32,
        delta_x: f64,
        delta_y: f64,
    },
    Key {
        tab: TabId,
        kind: &'static str,
        text: Option<String>,
        key: String,
        code: String,
        vk: i32,
        modifiers: i32,
    },
    CloseTab { tab: TabId },
    Extract { tab: TabId, mode: String },
    Configure { tracking: String, zoom: f64, extract_dir: String },
}

type Ws = WebSocket<MaybeTlsStream<std::net::TcpStream>>;

pub fn spawn(port: u16, tx: Sender<EngineEvent>) -> Result<Sender<EngineCommand>, String> {
    let (url, _) = connect(format!("ws://127.0.0.1:{port}/devtools/browser"))
        .map_err(|e| format!("连接 Obscura CDP 失败: {e}"))?;
    let mut ws: Ws = url;
    if let MaybeTlsStream::Plain(ref mut stream) = *ws.get_mut() {
        stream.set_read_timeout(Some(Duration::from_millis(400))).ok();
    }
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
    thread::Builder::new()
        .name("obscura-cdp".into())
        .spawn(move || run(ws, cmd_rx, tx))
        .map_err(|e| e.to_string())?;
    Ok(cmd_tx)
}

fn run(mut ws: Ws, rx: Receiver<EngineCommand>, tx: Sender<EngineEvent>) {
    let mut next_id: u64 = 1;
    let mut tabs: HashMap<TabId, (String, String)> = HashMap::new();
    let mut events: Vec<Value> = Vec::new();
    let mut tracking = "standard".to_string();
    let mut zoom: f64 = 1.0;
    let mut extract_dir = String::new();
    let _ = tx.send(EngineEvent::Status("Obscura 0.3.0 · Rust/V8 内核已连接".into()));

    while let Ok(cmd) = rx.recv() {
        let res: Result<(), String> = match cmd {
            EngineCommand::NewTab { tab, url, width, height } => {
                (|| {
                    let target = call(&mut ws, &mut next_id, "Target.createTarget", &json!({"url": "about:blank"}), None, &mut events)?;
                    let target_id = target["result"]["targetId"].as_str().ok_or("createTarget 无返回")?.to_string();
                    let attached = call(&mut ws, &mut next_id, "Target.attachToTarget",
                        &json!({"targetId": target_id, "flatten": true}), None, &mut events)?;
                    let session = attached["result"]["sessionId"].as_str().ok_or("attachToTarget 无返回")?.to_string();
                    tabs.insert(tab, (target_id, session.clone()));
                    call(&mut ws, &mut next_id, "Page.enable", &json!({}), Some(&session), &mut events)?;
                    call(&mut ws, &mut next_id, "Runtime.enable", &json!({}), Some(&session), &mut events)?;
                    apply_privacy(&mut ws, &mut next_id, &session, &tracking, &mut events);
                    set_viewport(&mut ws, &mut next_id, &session, width, height, &mut events)?;
                    if url != "about:home" && !url.is_empty() {
                        navigate(&mut ws, &mut next_id, &session, &url, width, height, &mut events)?;
                        refresh_tab(&mut ws, &mut next_id, tab, &session, width, height, &tx, &mut events)?;
                    }
                    Ok(())
                })()
            }
            EngineCommand::Navigate { tab, url, width, height } => {
                let _ = tx.send(EngineEvent::Status(format!("正在加载 {url} …")));
                with_session(&tabs, tab, |s| {
                    navigate(&mut ws, &mut next_id, s, &url, width, height, &mut events)?;
                    refresh_tab(&mut ws, &mut next_id, tab, s, width, height, &tx, &mut events)
                })
            }
            EngineCommand::Reload { tab, width, height } => {
                with_session(&tabs, tab, |s| {
                    call(&mut ws, &mut next_id, "Page.reload", &json!({"ignoreCache": false}), Some(s), &mut events)?;
                    wait_ready(&mut ws, &mut next_id, s, &mut events);
                    refresh_tab(&mut ws, &mut next_id, tab, s, width, height, &tx, &mut events)
                })
            }
            EngineCommand::GoBack { tab, width, height } => {
                with_session(&tabs, tab, |s| {
                    call(&mut ws, &mut next_id, "Page.goBack", &json!({}), Some(s), &mut events)?;
                    wait_ready(&mut ws, &mut next_id, s, &mut events);
                    refresh_tab(&mut ws, &mut next_id, tab, s, width, height, &tx, &mut events)
                })
            }
            EngineCommand::GoForward { tab, width, height } => {
                with_session(&tabs, tab, |s| {
                    call(&mut ws, &mut next_id, "Page.goForward", &json!({}), Some(s), &mut events)?;
                    wait_ready(&mut ws, &mut next_id, s, &mut events);
                    refresh_tab(&mut ws, &mut next_id, tab, s, width, height, &tx, &mut events)
                })
            }
            EngineCommand::Capture { tab, width, height } => {
                with_session(&tabs, tab, |s| refresh_tab(&mut ws, &mut next_id, tab, s, width, height, &tx, &mut events))
            }
            EngineCommand::Mouse { tab, kind, x, y, button, click_count, delta_x, delta_y } => {
                with_session(&tabs, tab, |s| {
                    let mut p = json!({
                        "type": kind, "x": x, "y": y, "button": button,
                        "buttons": if button == "left" && (kind == "mousePressed" || kind == "mouseMoved" && click_count > 0) { 1 } else { 0 },
                        "clickCount": click_count
                    });
                    if kind == "mouseWheel" {
                        p["deltaX"] = json!(delta_x);
                        p["deltaY"] = json!(delta_y);
                    }
                    call(&mut ws, &mut next_id, "Input.dispatchMouseEvent", &p, Some(s), &mut events)?;
                    Ok(())
                })
            }
            EngineCommand::Key { tab, kind, text, key, code, vk, modifiers } => {
                with_session(&tabs, tab, |s| {
                    let mut p = json!({
                        "type": kind, "key": key, "code": code,
                        "windowsVirtualKeyCode": vk, "nativeVirtualKeyCode": vk,
                        "modifiers": modifiers
                    });
                    if let Some(t) = text {
                        p["text"] = json!(t);
                        p["unmodifiedText"] = json!(t);
                    }
                    call(&mut ws, &mut next_id, "Input.dispatchKeyEvent", &p, Some(s), &mut events)?;
                    Ok(())
                })
            }
            EngineCommand::CloseTab { tab } => {
                if let Some((target_id, _)) = tabs.remove(&tab) {
                    let _ = call(&mut ws, &mut next_id, "Target.closeTarget", &json!({"targetId": target_id}), None, &mut events);
                }
                Ok(())
            }
            EngineCommand::Extract { tab, mode } => {
                with_session(&tabs, tab, |s| {
                    let expr = match mode.as_str() {
                        "links" => "JSON.stringify(Array.from(document.links).map(a=>a.href+'  '+a.textContent.trim()).slice(0,300))",
                        "html" => "document.documentElement.outerHTML",
                        "markdown" => "document.body ? document.body.innerText : ''",
                        _ => "document.body ? document.body.innerText : ''",
                    };
                    let r = call(&mut ws, &mut next_id, "Runtime.evaluate",
                        &json!({"expression": expr, "returnByValue": true}), Some(s), &mut events)?;
                    let val = r["result"]["result"]["value"].as_str().unwrap_or("");
                    let text = if val.starts_with('[') {
                        serde_json::from_str::<Vec<String>>(val).map(|v| v.join("\n")).unwrap_or_else(|_| val.to_string())
                    } else { val.to_string() };
                    let out_dir = if extract_dir.trim().is_empty() {
                        crate::store::data_dir()
                    } else {
                        std::path::PathBuf::from(extract_dir.trim())
                    };
                    let _ = std::fs::create_dir_all(&out_dir);
                    let out_file = out_dir.join(format!("extract-{mode}.txt"));
                    let _ = std::fs::write(&out_file, &text);
                    let _ = tx.send(EngineEvent::Status(format!("抓取 {mode} 完成（{} 字符）→ {}", text.len(), out_file.display())));
                    Ok(())
                })
            }
            EngineCommand::Configure { tracking: t, zoom: z, extract_dir: dir } => {
                tracking = t.clone();
                zoom = z;
                PAGE_ZOOM_BITS.store(zoom.to_bits(), std::sync::atomic::Ordering::Relaxed);
                extract_dir = dir.clone();
                for (_, session) in tabs.values() {
                    apply_privacy(&mut ws, &mut next_id, session, &tracking, &mut events);
                    apply_zoom(&mut ws, &mut next_id, session, zoom, &mut events);
                }
                let _ = tx.send(EngineEvent::Status(
                    format!("设置已应用 · 跟踪保护 {} · 页面缩放 {}%", t, (z * 100.0) as i32)));
                Ok(())
            }
        };
        if let Err(e) = res {
            let _ = tx.send(EngineEvent::Error(e));
        }
    }
}

fn with_session<F>(tabs: &HashMap<TabId, (String, String)>, tab: TabId, f: F) -> Result<(), String>
where F: FnOnce(&str) -> Result<(), String> {
    let (_, session) = tabs.get(&tab).ok_or_else(|| format!("标签页 {tab} 未就绪"))?;
    f(session)
}

static PAGE_ZOOM_BITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn current_zoom() -> f64 {
    let bits = PAGE_ZOOM_BITS.load(std::sync::atomic::Ordering::Relaxed);
    if bits == 0 { 1.0 } else { f64::from_bits(bits) }
}

fn apply_privacy(ws: &mut Ws, id: &mut u64, session: &str, tracking: &str, events: &mut Vec<Value>) {
    let patterns: Vec<&str> = match tracking {
        "off" => vec![],
        "strict" => vec![
            "*doubleclick.net*", "*googletagmanager.com*", "*google-analytics.com*",
            "*connect.facebook.net*", "*facebook.net*", "*adservice.google.com*",
            "*scorecardresearch.com*", "*analytics.twitter.com*", "*taboola.com*",
            "*outbrain.com*", "*criteo.com*", "*quantserve.com*", "*hotjar.com*",
        ],
        _ => vec![
            "*doubleclick.net*", "*googletagmanager.com*", "*google-analytics.com*",
            "*connect.facebook.net*", "*scorecardresearch.com*",
        ],
    };
    let _ = call(ws, id, "Network.enable", &json!({}), Some(session), events);
    let _ = call(ws, id, "Network.setBlockedURLs", &json!({"urls": patterns}), Some(session), events);
}

fn apply_zoom(ws: &mut Ws, id: &mut u64, session: &str, zoom: f64, events: &mut Vec<Value>) {
    if (zoom - 1.0).abs() < 0.001 { return; }
    let expr = format!(
        "(function(){{var s=document.getElementById('tomur-zoom');if(!s){{s=document.createElement('style');s.id='tomur-zoom';(document.head||document.documentElement).appendChild(s);}}s.textContent='html{{zoom:{zoom}}}';}})()"
    );
    let _ = call(ws, id, "Runtime.evaluate", &json!({"expression": expr}), Some(session), events);
}

fn set_viewport(ws: &mut Ws, id: &mut u64, session: &str, width: u32, height: u32, events: &mut Vec<Value>) -> Result<(), String> {
    call(ws, id, "Emulation.setDeviceMetricsOverride",
        &json!({"width": width.max(320), "height": height.max(240), "deviceScaleFactor": 1, "mobile": false}),
        Some(session), events)?;
    Ok(())
}

fn navigate(ws: &mut Ws, id: &mut u64, session: &str, url: &str, width: u32, height: u32, events: &mut Vec<Value>) -> Result<(), String> {
    set_viewport(ws, id, session, width, height, events)?;
    call(ws, id, "Page.navigate", &json!({"url": url}), Some(session), events)?;
    wait_ready(ws, id, session, events);
    apply_zoom(ws, id, session, current_zoom(), events);
    Ok(())
}

fn wait_ready(ws: &mut Ws, id: &mut u64, session: &str, events: &mut Vec<Value>) {
    // 许多站点有长轮询/常驻脚本，readyState 永远不会变成 complete；
    // 只要页面已有可读正文就先渲染，避免长时间白屏。
    let deadline = Instant::now() + Duration::from_secs(8);
    thread::sleep(Duration::from_millis(350));
    while Instant::now() < deadline {
        if let Ok(r) = call(ws, id, "Runtime.evaluate",
            &json!({"expression": "JSON.stringify([document.readyState, document.body ? document.body.innerText.length : 0])", "returnByValue": true}),
            Some(session), events) {
            let raw = r["result"]["result"]["value"].as_str().unwrap_or("[]");
            let pair: Vec<Value> = serde_json::from_str(raw).unwrap_or_default();
            if pair.get(0).and_then(|v| v.as_str()) == Some("complete")
                || pair.get(1).and_then(|v| v.as_u64()).unwrap_or(0) > 20 {
                break;
            }
        }
        thread::sleep(Duration::from_millis(200));
    }
    thread::sleep(Duration::from_millis(150));
}

fn refresh_tab(
    ws: &mut Ws, id: &mut u64, tab: TabId, session: &str,
    width: u32, height: u32, tx: &Sender<EngineEvent>, events: &mut Vec<Value>,
) -> Result<(), String> {
    set_viewport(ws, id, session, width, height, events)?;
    let info = call(ws, id, "Runtime.evaluate",
        &json!({"expression": "JSON.stringify([document.title, location.href])", "returnByValue": true}),
        Some(session), events)?;
    let raw = info["result"]["result"]["value"].as_str().unwrap_or("[]");
    let pair: Vec<String> = serde_json::from_str(raw).unwrap_or_default();
    let title = pair.get(0).cloned().unwrap_or_else(|| "新标签页".into());
    let url = pair.get(1).cloned().unwrap_or_else(|| "about:blank".into());

    apply_zoom(ws, id, session, current_zoom(), events);
    let shot = call(ws, id, "Page.captureScreenshot",
        &json!({"format": "png", "fromSurface": true, "captureBeyondViewport": false}),
        Some(session), events);
    let png = shot.ok().and_then(|r| {
        let b64 = r["result"]["data"].as_str()?;
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64).ok()
    });
    let _ = tx.send(EngineEvent::TabUpdated { tab, title, url, png });
    Ok(())
}

fn call(
    ws: &mut Ws, id: &mut u64, method: &str, params: &Value,
    session: Option<&str>, events: &mut Vec<Value>,
) -> Result<Value, String> {
    *id += 1;
    let my_id = *id;
    let mut msg = json!({"id": my_id, "method": method, "params": params});
    if let Some(s) = session {
        msg["sessionId"] = json!(s);
    }
    let text = msg.to_string();
    ws.write_message(Message::Text(text.into())).map_err(|e| format!("CDP 发送失败 ({method}): {e}"))?;

    let deadline = Instant::now() + Duration::from_secs(25);
    while Instant::now() < deadline {
        match ws.read_message() {
            Ok(Message::Text(t)) => {
                if let Ok(v) = serde_json::from_str::<Value>(&t) {
                    if v.get("id").and_then(|x| x.as_u64()) == Some(my_id) {
                        if let Some(err) = v.get("error") {
                            return Err(format!("CDP {method} 错误: {err}"));
                        }
                        return Ok(v);
                    }
                    if v.get("method").is_some() {
                        events.push(v);
                    }
                }
            }
            Ok(Message::Ping(p)) => { let _ = ws.write_message(Message::Pong(p)); }
            Ok(_) => {}
            Err(e) => {
                let timeout = matches!(&e, tungstenite::Error::Io(io) if io.kind() == std::io::ErrorKind::TimedOut || io.kind() == std::io::ErrorKind::WouldBlock);
                if timeout { continue; }
                return Err(format!("CDP 读取失败 ({method}): {e}"));
            }
        }
    }
    Err(format!("CDP {method} 超时"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cdp_navigate_and_capture_smoke() {
        let port: u16 = std::env::var("TOMURBROWSER_TEST_PORT").ok()
            .and_then(|s| s.parse().ok()).unwrap_or(9223);
        let (tx, rx) = std::sync::mpsc::channel();
        let cmd_tx = spawn(port, tx).expect("connect to obscura serve");
        cmd_tx.send(EngineCommand::NewTab { tab: 1, url: "https://example.com".into(), width: 1000, height: 700 }).unwrap();
        let deadline = Instant::now() + Duration::from_secs(25);
        let mut got_png = false;
        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(EngineEvent::TabUpdated { tab, title, url, png }) if tab == 1 && png.is_some() => {
                    println!("title={title} url={url} png={} bytes", png.as_ref().unwrap().len());
                    assert!(title.contains("Example"));
                    got_png = true;
                    break;
                }
                Ok(_) => continue,
                Err(_) => continue,
            }
        }
        assert!(got_png, "no screenshot received from Obscura CDP");
    }
}
