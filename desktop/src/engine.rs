use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

// 安装包自带渲染内核：Windows 内嵌官方 PE 版，Linux 内嵌官方 ELF 版。
// 两者都不依赖系统里预先装好的任何浏览器或外部程序。
#[cfg(windows)]
const ENGINE_ZIP: &[u8] = include_bytes!("../engine.zip");
#[cfg(not(windows))]
const ENGINE_ZIP: &[u8] = include_bytes!("../engine-linux.zip");

#[cfg(windows)]
const ENGINE_BIN: &str = "obscura.exe";
#[cfg(not(windows))]
const ENGINE_BIN: &str = "obscura";

#[cfg(windows)]
const ENGINE_SUBDIR: &str = "v0.3.0";
#[cfg(not(windows))]
const ENGINE_SUBDIR: &str = "v0.3.0-linux";

/// 把安装包内置的官方 Obscura v0.3.0 渲染内核释放到用户数据目录（仅首次运行），
/// 然后启动它的 CDP 服务。Windows 释放到 %LOCALAPPDATA%\TomurBrowser\engine，
/// Linux 释放到 $XDG_DATA_HOME/TomurBrowser/engine。
pub fn launch_engine() -> Result<(Child, u16, PathBuf), String> {
    let engine_dir = crate::store::data_dir().join("engine").join(ENGINE_SUBDIR);
    let exe_path = engine_dir.join(ENGINE_BIN);
    let stamp = engine_dir.join(".extracted");

    // 只有「二进制存在 + 释放完成标记存在」才算可用，避免上次解压中断留下半截文件。
    if !exe_path.exists() || !stamp.exists() {
        extract_engine(&engine_dir)?;
        std::fs::write(&stamp, b"obscura 0.3.0").map_err(|e| format!("写入引擎标记失败: {e}"))?;
    }

    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("无法分配端口: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    drop(listener);

    // Obscura 只内置拉丁字体，不自动扫描系统字体；必须显式加载中文字体目录，
    // 否则中文网页会显示为方块。字体随引擎包一起释放，完全自包含。
    let font_dir = engine_dir.join("fonts");

    let mut cmd = Command::new(&exe_path);
    cmd.args(["serve", "--port", &port.to_string(), "--host", "127.0.0.1",
              "--allow-private-network", "--font-dir"])
        .arg(&font_dir)
        .env("OBSCURA_SCRIPT_DEADLINE_MS", "60000")
        .current_dir(&engine_dir)
        .stdout(Stdio::null());

    // Linux 下把内核 stderr 落盘，出问题时可直接查看 engine.log 定位。
    #[cfg(not(windows))]
    {
        let log = std::fs::File::create(engine_dir.join("engine.log"))
            .map_err(|e| format!("创建引擎日志失败: {e}"))?;
        cmd.stderr(Stdio::from(log));
    }
    #[cfg(windows)]
    {
        cmd.stderr(Stdio::null());
    }

    let child = cmd.spawn().map_err(|e| format!("无法启动 Obscura 内核: {e}"))?;

    // Wait for CDP HTTP endpoint to accept connections.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut ready = false;
    while Instant::now() < deadline {
        if TcpListener::bind(("127.0.0.1", port)).is_err() {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    if !ready {
        return Err("Obscura 内核启动超时".into());
    }
    std::thread::sleep(Duration::from_millis(350));
    Ok((child, port, engine_dir))
}

fn extract_engine(dir: &PathBuf) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建引擎目录失败: {e}"))?;
    let mut archive = zip::ZipArchive::new(Cursor::new(ENGINE_ZIP))
        .map_err(|e| format!("内置引擎包损坏: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().to_string();
        if name.contains("..") || name.starts_with('/') {
            continue;
        }
        let out = dir.join(&name);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        let mut file = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut file).map_err(|e| e.to_string())?;
        file.flush().map_err(|e| e.to_string())?;

        // zip 不保留 Unix 可执行位，ELF 内核必须手动补上，否则 spawn 报 EACCES。
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if name == "obscura" || name == "obscura-worker" {
                std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755))
                    .map_err(|e| format!("设置内核可执行权限失败: {e}"))?;
            }
        }
    }
    Ok(())
}