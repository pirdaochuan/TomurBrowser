<div align="center">

# 托木尔浏览器 · Tomur Browser

**自带渲染内核的跨平台浏览器 —— Windows / Linux / Android 三端安装包内置内核，装完即用。**

取名自新疆天山最高峰 **托木尔峰**（海拔 7443 m）。界面仿 Firefox，内核为 [Obscura](https://github.com/h4ckf0r0day/obscura) v0.3.0（Rust + V8 原生渲染）。

[![License](https://img.shields.io/badge/license-BSD--3--Clause-blue.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20Android-4c8eda.svg)
![Engine](https://img.shields.io/badge/engine-Obscura%200.3.0-ff713a.svg)
![Android](https://img.shields.io/badge/Android-7.0%2B%20·%20arm64%20%2B%20x86__64-3ddc84.svg)

</div>

---

## 这个项目解决什么问题

市面上的「壳浏览器」几乎都依赖系统 WebView 或 Chromium：安卓上换个 ROM 就换个内核版本，桌面上要装一堆运行库，
隐私与指纹完全受制于人。托木尔浏览器走另一条路——**把渲染内核直接编进安装包**：

- **Windows**：单文件绿色 exe，内核以 `include_bytes!` 编进二进制，双击即用，不写注册表、不装运行库。
- **Linux**：一个 `.deb`，`dpkg -i` 装完即用，内核与中文字体同样内嵌，首次运行自动释放到 XDG 数据目录。
- **Android**：APK 里带着 **Linux ARM64 / x86_64 版内核 + 整套 glibc + 沙箱兼容层**，
  打开就在手机本机拉起引擎并联网渲染，**不需要电脑、不需要 Termux、不需要 root**。

> **内核原则**：不使用 Chromium、Edge WebView2、Android WebView 或任何系统自带网页组件渲染网页。
> 所有画面都由 Obscura 引擎通过 Chrome DevTools Protocol（CDP）生成并呈现。
> 三端**全部自带内核**，不提供任何需要外接远程 CDP 的精简版。

## 特性

**浏览与内核**

- 多标签页（新建 / 切换 / 关闭）、前进 / 后退 / 刷新 / 主页
- 鼠标点击、拖拽、滚轮与键盘输入转发到内核
- 页面抓取：纯文本 / 链接 / HTML，输出目录可配置
- 启动自动释放引擎、分配空闲端口、拉起本机 CDP 服务，进程守护 + 自动重启

**Firefox 风格常用功能**

- **收藏夹**：地址栏 ☆ 一键收藏，收藏夹栏位置可配，管理 / 搜索 / 导出 HTML，导入 Firefox / Chrome `bookmarks.html`
- **历史记录**：自动记录（可关）、搜索、单条删除、一键清空、退出自动清除、地址栏匹配建议
- **无痕浏览**：紫色主题与「无痕」标识，独立会话，不记录历史与搜索数据，退出即销毁
- **会话恢复**：启动时恢复上次打开的标签页

**设置中心（8 个分区，全部持久化）**

常规 · 主页与启动 · 搜索（Bing / 百度 / Google / DuckDuckGo）· 隐私与安全 · 外观 · 标签页与抓取 · 收藏夹与数据 · 关于内核

其中**增强型跟踪保护**（标准 / 严格 / 关闭）基于 CDP `Network.setBlockedURLs` 做真实拦截，不是摆设；
外观提供深色 / 极光紫 / 天山蓝三套主题。

**快捷键**：`Ctrl+T` 新标签 · `Ctrl+W` 关闭 · `Ctrl+L` 地址栏 · `Ctrl+R` 刷新 · `Ctrl+D` 收藏 ·
`Ctrl+Shift+O` 收藏夹 · `Ctrl+H` 历史 · `Ctrl+Shift+P` 无痕

**关于面板的电磁波标志**：E 场实线、B 场虚线相互垂直同相传播，波长沿传播方向由 **10 m 压缩到 0.1 m**，
下方对数标尺标注 `λ=10 m / 30 MHz`、`1 m / 300 MHz`、`0.1 m / 3 GHz`，并显示当前运行平台。三端一致。

## 下载与安装

三个安装包都在发行版页面（**[Gitee](https://gitee.com/sj15305333087/TomurBrowser/releases)** · **[AtomGit](https://atomgit.com/piedaochuanlv/TomurBrowser/releases)** · **[GitHub](https://github.com/pirdaochuan/TomurBrowser/releases)**），无需登录即可下载。

| 平台 | 文件 | 大小 | 安装方式 |
|---|---|---|---|
| **Android 7.0+** | `tomurbrowser-2.4.0-android.apk` | 89 MB | 直接安装；arm64-v8a + x86_64 双架构，签名一致可覆盖升级 |
| **Windows 10/11 x64** | `tomurbrowser-1.0.0-windows-x64.exe` | 87 MB | 单文件绿色版，双击运行 |
| **Linux x86_64** | `tomurbrowser_1.0.0_amd64.deb` | 85 MB | `sudo dpkg -i tomurbrowser_1.0.0_amd64.deb` |

```bash
# Linux：装完在应用菜单搜「托木尔浏览器」，或终端直接跑
tomurbrowser                      # 新标签页
tomurbrowser https://example.com  # 直接打开网址
sudo dpkg -r tomurbrowser         # 卸载（用户数据保留在 ~/.local/share/TomurBrowser）
```

**Linux 系统要求**：glibc ≥ 2.35（Ubuntu 22.04+ / Debian 12+ / Fedora 35+ / openSUSE Leap 15.4+），
X11 或 Wayland + OpenGL（Mesa 软件渲染 `llvmpipe` 也可）。依赖包普通桌面系统均已自带，
缺依赖时 `sudo apt-get -f install` 自动补齐。

**Android 说明**：首次启动会把 glibc 与字体释放到应用私有目录并拉起内核，状态栏变绿
「Obscura 引擎已就绪 · 127.0.0.1:<端口>」即表示本机内核在工作。若机型限制执行，App 不会闪退，
而是给出明确诊断（菜单 ☰ → 诊断信息 → 一键复制）。

## 界面预览

![托木尔浏览器 Linux 版：上为内置内核渲染的页面，下为关于面板的电磁波标志](docs/screenshot-linux.png)

## 从源码构建

仓库只放**源码与小体积资产**（约 20 MB，克隆很快）。渲染内核二进制单个 76–86 MB，
超过 Gitee / AtomGit 仓库单文件上限，因此放在发行版附件里，用一条命令取回：

```bash
git clone https://gitee.com/sj15305333087/TomurBrowser.git        # 镜像：atomgit.com/piedaochuanlv/TomurBrowser · github.com/pirdaochuan/TomurBrowser
cd TomurBrowser
bash tools/fetch_assets.sh        # 从发行版附件下载内核二进制到正确位置（自动识别 Gitee / AtomGit / GitHub 源）
```

然后按平台构建：

```bash
# Windows x86_64（产物 desktop/target/x86_64-pc-windows-gnu/release/tomurbrowser.exe）
cd desktop && cargo build --release --target x86_64-pc-windows-gnu

# Linux amd64：先编译，再打 DEB
cd desktop && cargo build --release --target x86_64-unknown-linux-gnu
bash tools/build_deb.sh           # 输出 dist/托木尔浏览器_1.0.0_amd64.deb

# Android 双架构（需要 Android SDK 35 + JDK 17 + Gradle 8.9）
export ANDROID_HOME=<Android SDK 路径>
bash tools/build_android.sh       # 输出 dist/托木尔浏览器.apk
```

> **签名说明**：出于安全考虑，**发布用的签名密钥不公开**。`build_android.sh` 会在缺失时自动生成
> 一个本地密钥，因此自行构建的 APK 与官方发行版签名不同，覆盖安装前需先卸载旧版。

Linux 桌面集成：主程序 `/usr/lib/tomurbrowser/tomurbrowser`、命令入口 `/usr/bin/tomurbrowser`、
`.desktop` 启动器、hicolor 16–512 图标 + SVG、AppStream 元数据；窗口 `WM_CLASS=tomurbrowser`
与 `StartupWMClass` 一致，任务栏 / Dock 正确归组；声明 `http/https/text/html` 关联并 `Provides: www-browser`，
可作为默认浏览器候选。

## 仓库结构

```
TomurBrowser/
├── desktop/                 Rust 桌面端（Windows + Linux 共用一套代码）
│   ├── src/{main,cdp,engine,store}.rs
│   ├── cjk.otf symbols.ttf  中文字体子集（按源码全量字符生成，任意系统中文不缺字）
│   ├── icon.svg             应用图标源文件
│   └── engine*.zip          内核包（发行版附件，fetch_assets.sh 取回）
├── android/                 Kotlin 安卓端
│   ├── app/src/main/java/…  MainActivity / CdpEngine / EmWaveView
│   ├── app/src/main/assets/tomur/{glibc,glibc_x86_64,fonts}
│   └── app/src/main/jniLibs/{arm64-v8a,x86_64}/
├── packaging/deb/           DEB 的 control / postinst / postrm / .desktop / AppStream / changelog
├── tools/                   兼容层源码、内核补丁、seccomp 验证装置、构建脚本
├── docs/                    截图与安卓技术内幕
└── licenses/                第三方组件许可证全文
```

## 技术内幕：安卓是怎么跑起 Linux 内核的

这是本项目最有意思的部分，完整记录见 **[docs/ANDROID-INTERNALS.md](docs/ANDROID-INTERNALS.md)**。三个关键坎：

1. **执行**：安卓用 bionic，但可以直接 `execve` 自带动态链接器的 ELF。把 glibc 的 `ld.so` 与运行库
   一起打包，用 `--library-path` 指定私有目录即可跑起 Linux 版内核。注意**不要改 `ld.so` 的 SONAME**，
   否则触发 glibc 重复加载断言。
2. **seccomp**：安卓应用进程的白名单不含 `poll / access / epoll_wait / rseq / set_robust_list / pkey_*`，
   Android 14 还额外拦 `clone3 / epoll_pwait2`。被拦时 `SECCOMP_RET_TRAP` 发 `SIGSYS`（退出码 159）。
   解法是**内核二进制补丁**（`tools/patch_startup.py`）+ 兼容层双保险；其中 `clone3` 必须强制 glibc
   回退 legacy `clone`，直接返回 `ENOSYS` 会让 Rust 线程 panic。
3. **DNS**：安卓**没有 `/etc/resolv.conf`**，glibc 的 `getaddrinfo` 必然返回
   `Temporary failure in name resolution`——引擎活着、CDP 通了，但任何网址都打不开。
   兼容层（`tools/tomur_shim.c`）拦截 `getaddrinfo`，用白名单内的原始 syscall 自己发 DNS 查询，
   优先使用 App 写入的系统 DNS，读不到则回退公共 DNS。

验证不靠真机：`tools/` 里有从 bionic 名单生成**真实 seccomp BPF（TRAP）**的脚本与 launcher，
能在 x86_64 宿主机复现安卓沙箱；arm64 用 `qemu-aarch64 -strace` 核对全流程系统调用。
已验证 50 种系统调用全部在白名单内，`https://example.com` 与必应搜索均渲染成功。

## 已知限制与路线图

- [ ] **移动端 UA / 视口**：当前内核默认发送桌面 User-Agent，部分站点会返回电脑版页面；计划加入移动端 UA 与设备视口覆盖
- [ ] Linux 目前只有 x86_64 DEB，arm64（ARM 笔记本 / 开发板）待交叉编译
- [ ] Windows 仅 x64，ARM64 待补
- [ ] 安卓端下载管理、多窗口、书签同步
- [ ] 内核版本跟进 Obscura 上游

欢迎提 Issue 与 Pull Request。

## 第三方组件与许可

发行版二进制中捆绑了以下第三方组件，各自遵循其原始许可证（全文见 `licenses/`）：

| 组件 | 许可证 | 用途 |
|---|---|---|
| [Obscura](https://github.com/h4ckf0r0day/obscura) v0.3.0 | Apache-2.0（`licenses/Apache-2.0.txt`） | 渲染内核，三端安装包内嵌 |
| [Noto Sans CJK SC](https://github.com/notofonts/noto-cjk) | SIL OFL 1.1（`licenses/OFL-1.1.txt`） | 中文字体（桌面端为子集化版本） |
| glibc 2.35 | LGPL-2.1+ | 安卓端随内核打包的运行库 |
| egui / eframe | MIT / Apache-2.0 | 桌面端 UI |
| OkHttp | Apache-2.0 | 安卓端 CDP WebSocket 客户端 |

本项目自身的源码与文档采用 **BSD-3-Clause**；对 Obscura 二进制的修改（seccomp 补丁）已在
`tools/patch_startup.py` 中完整公开，便于复现与审计。

## 许可证

[BSD 3-Clause License](LICENSE) © 2026 Tomur Browser Project（托木尔浏览器项目）

允许自由使用、修改、再分发（含商用），只需保留版权声明与免责声明；
未经许可不得用项目名义为衍生产品背书。

## 致谢

- [Obscura](https://github.com/h4ckf0r0day/obscura) 提供了轻量、可嵌入的原生渲染内核
- [Noto Sans CJK](https://github.com/notofonts/noto-cjk) 让中文在任何系统上都不缺字
- Firefox 的界面与设置结构是本项目的交互参考
