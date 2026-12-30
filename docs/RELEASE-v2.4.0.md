# v2.4.0 —— 三端自带内核，安卓真机可联网渲染

首个公开开源版本。Windows / Linux / Android 三端安装包**全部内置 Obscura v0.3.0 渲染内核**，
装完即用，不依赖 WebView、Chromium 或任何外部程序。

## 本次亮点

- **安卓自带 DNS 解析**：安卓没有 `/etc/resolv.conf`，glibc 内核此前必然报
  `Temporary failure in name resolution`（引擎活着、CDP 通了，但打不开任何网址）。
  现在兼容层拦截 `getaddrinfo`，用 seccomp 白名单内的原始 syscall 自己发 DNS 查询，
  优先使用系统当前网络的 DNS，读不到则回退公共 DNS。真机实测必应搜索正常渲染。
- **安卓连接层加固**：握手等待 4s → 20s、轻连接探测、释放标记绑定安装时间戳、
  系统分配空闲端口、引擎进程守护与自动重启、可读的错误信息与一键复制诊断。
- **Linux DEB 版**：`dpkg -i` 装完即用，内核与中文字体内嵌，XDG 数据目录、
  `.desktop` / AppStream / hicolor 图标 / `Provides: www-browser` 桌面集成完整。
- **关于面板电磁波标志**：E 场实线、B 场虚线，波长 10 m → 0.1 m，对数标尺标注频率，三端一致。

## 下载

| 平台 | 附件 | 大小 | SHA256 |
|---|---|---|---|
| Android 7.0+（arm64-v8a + x86_64） | `tomurbrowser-2.4.0-android.apk` | 89 MB | `8df887d6482e125486b46d60b326e0dc17695cac94415a26d639e97e4a5a4e76` |
| Windows 10/11 x64 | `tomurbrowser-1.0.0-windows-x64.exe` | 87 MB | `1b8281689020a04266f4f157c4dbaede040acea6246cfcb6e274a0f80c71cdde` |
| Linux x86_64（glibc ≥ 2.35） | `tomurbrowser_1.0.0_amd64.deb` | 85 MB | `62c78ff013587a4e29086edcd535313aea130670214978b5a641f8d3a76bc81d` |

```bash
# Linux
sudo dpkg -i tomurbrowser_1.0.0_amd64.deb
sudo apt-get -f install     # 若提示缺依赖
tomurbrowser https://example.com
```

Android 直接安装 APK；Windows 双击 exe 即可（单文件绿色版）。

## 构建依赖附件（源码构建用）

内核二进制单个 76–86 MB，超过 Gitee 单文件 50 MB 上限，因此随发行版分发，
克隆仓库后执行 `bash tools/fetch_assets.sh` 一键取回并校验：

| 附件 | 用途 | SHA256 |
|---|---|---|
| `engine-windows-x64.zip` | 桌面端 Windows 内核包（`desktop/engine.zip`） | `85cf6fa423bb44cfdf800dcd45fa2777c96ee8de9cc468243ff014f3995e0df1` |
| `engine-linux-x64.zip` | 桌面端 Linux 内核包（`desktop/engine-linux.zip`） | `c06d7130e85757c145215f687ce59ebcfd88c55e597975ad5db530d841e5a5c6` |
| `engine-android-arm64.zip` | 安卓 arm64-v8a 内核 + ld.so + 兼容层 | `55978040727a245b6c9c716f56e762710795c4e5b9d8751e918d0d037f288554` |
| `engine-android-x86_64.zip` | 安卓 x86_64 内核 + ld.so + 兼容层 | `77bcb503ede2b4edb55ac585c37221c30f2a7d35b4e93b61a9e4f122d1cddbff` |

## 验证情况

- x86_64 内核在**真实 Android 14 seccomp TRAP 白名单**下：`/json/version`、WebSocket 握手、
  `Target.createTarget` 全部正常；strace 确认 DNS 查询发往 `223.5.5.5:53`，
  `https://example.com` 与 `https://www.bing.com/search?q=Linux` 均渲染成功。
- arm64 内核在 qemu 下跑完整 CDP 流程，实际用到的 50 种系统调用全部在白名单内，必应导航成功。
- Linux DEB 已真实 `dpkg -i` 安装，全新用户首次启动即释放内核并渲染中文页面与外网 HTTPS 页面。

## 已知限制

- 内核当前发送桌面 User-Agent，部分站点会返回电脑版页面（移动端 UA / 视口覆盖在路线图上）。
- Linux 仅 x86_64；Windows 仅 x64；arm64 桌面版待补。
- 发布签名密钥不公开，自行构建的 APK 签名与官方包不同，覆盖安装前需先卸载。

## 许可证

本项目源码 BSD-3-Clause；捆绑的 Obscura 内核为 Apache-2.0，Noto Sans CJK 字体为 SIL OFL 1.1，
全文见仓库 `licenses/`。对内核二进制的 seccomp 补丁在 `tools/patch_startup.py` 中完整公开。
