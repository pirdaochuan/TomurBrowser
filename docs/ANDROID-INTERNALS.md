# 安卓端技术内幕：把 Linux 渲染内核塞进 APK

本文记录托木尔浏览器安卓端的内核内置方案、踩过的坑与验证方法。README 里只放结论，细节都在这里。

## 1. 为什么能内置

Obscura 官方提供 **Linux ARM64 (aarch64)** 发行版，只依赖 glibc 的 `libc.so.6`、`libm.so.6`、`libgcc_s.so.1`。
安卓应用进程虽然用 bionic，但**可以直接 execve 一个自带动态链接器的 ELF**，于是把整套 glibc 一起打包即可：

| APK 内位置 | 作用 |
|---|---|
| `lib/{arm64-v8a,x86_64}/libtomur_obscura.so` | Obscura 0.3.0 引擎本体（改名成 `lib*.so` 才能被安装器释放并保留可执行位） |
| `lib/{arm64-v8a,x86_64}/libtomur_ld.so` | glibc 动态链接器，替代 bionic，绕过 `PT_INTERP` 限制 |
| `lib/{arm64-v8a,x86_64}/libtomur_shim.so` | 沙箱兼容层（seccomp 绕行 + 自带 DNS），源码见 `tools/tomur_shim.c` |
| `assets/tomur/glibc/`、`assets/tomur/glibc_x86_64/` | glibc 运行库，首次启动释放到应用私有目录 |
| `assets/tomur/fonts/NotoSansCJKsc-Regular.otf` | 中文字体，通过 `--font-dir` 传给引擎 |

启动命令等价于：

```bash
libtomur_ld.so --library-path <filesDir>/tomur/glibc \
  libtomur_obscura.so serve --port <随机空闲端口> --host 127.0.0.1 \
  --allow-private-network --font-dir <filesDir>/tomur/fonts
```

随后 App 通过 CDP 连接该本机端口渲染网页。**全程不使用 WebView、Chromium 或任何系统网页组件。**

环境变量：`GLIBC_TUNABLES=glibc.pthread.rseq=0`、`LD_PRELOAD=<libtomur_shim.so>`、
`OBSCURA_SCRIPT_DEADLINE_MS=60000`、`TOMUR_RESOLV_CONF=<filesDir>/tomur/resolv.conf`。

## 2. 第一道坎：seccomp 白名单（退出码 159 / SIGSYS）

安卓应用进程被 seccomp 限制，glibc/V8 用到的一批系统调用不在白名单里，`SECCOMP_RET_TRAP`
直接发 `SIGSYS`，进程退出码 159，表现为「内置引擎启动失败、引擎输出为空」。

被拦的调用与对策：

| 被拦调用 | 对策 |
|---|---|
| `poll` / `epoll_wait` / `access` | 兼容层 PLT 包装改道 `ppoll` / `epoll_pwait` / `faccessat` |
| `set_robust_list` | 直接返回 0（二进制补丁 + SIGSYS 兜底） |
| `rseq` | `GLIBC_TUNABLES=glibc.pthread.rseq=0` + 返回 `ENOSYS` |
| `pkey_alloc` / `pkey_mprotect` | 返回 `ENOSYS` / 改道 `mprotect` |
| `clone3`（Android 14 额外拦截） | **二进制补丁强制 glibc 走 legacy `clone` 分支**；直接返回 `ENOSYS` 会让 Rust 线程 panic |
| `epoll_pwait2` | 补丁返回 `-ENOSYS`，glibc 自动回退 `epoll_pwait` |

两个关键教训：

1. **不要改 `ld.so` 的 SONAME**。用 patchelf 改名会触发 glibc「重复加载」断言；只改文件名、保留原 SONAME。
2. **SIGSYS 处理器保不住**。V8 会经非 PLT 路径复位信号处理，插桩 `sigaction/__libc_sigaction/syscall` 都无效。
   最终方案是**纯二进制补丁**（`tools/patch_startup.py`），兼容层只作为双保险。

## 3. 第二道坎：DNS（`Temporary failure in name resolution`）

引擎跑起来、CDP 也通了，但任何网址都打不开：

```
Page.navigate → Network error: dns error: failed to lookup address information:
Temporary failure in name resolution
```

根因：**安卓没有 `/etc/resolv.conf`**。bionic 走 netd 私有通道解析域名，而内置引擎是 glibc 程序，
`getaddrinfo` 读不到任何 nameserver，只能返回 `EAI_AGAIN`。

v2.4.0 的解法是让内核**自带 DNS 解析**（`tools/tomur_shim.c`）：

- 拦截 `getaddrinfo / freeaddrinfo / gethostbyname / gai_strerror`；
- 用原始 `socket / sendto / recvfrom / ppoll / openat / read / mmap` 系统调用（全部在白名单内）
  自己构造 DNS 报文查询 A/AAAA，解析应答、处理压缩指针与 CNAME；
- App 启动时把系统当前网络的 DNS（`ConnectivityManager.LinkProperties.dnsServers`）写成
  `files/tomur/resolv.conf`，经 `TOMUR_RESOLV_CONF` 优先使用；读不到时回退公共 DNS
  （223.5.5.5 / 119.29.29.29 / 8.8.8.8 / 1.1.1.1）；
- 同时解析 `/system/etc/hosts` 与数字 IP，localhost / 直连 IP 不受影响。

## 4. 连接层修复记录（v2.3.0）

真机曾显示 `Obscura 连接失败: null`。`null` 来自 OkHttp 的 `EOFException`（它的 `message` 本身就是 null）。

| 问题 | 修复 |
|---|---|
| WebSocket 握手只等 4 秒，真机首次拉起 V8 来不及 | 放宽到 20 秒，连接超时 3s → 10s，开启 20s ping 保活 |
| 每次探测都 `Target.createTarget` 新建 V8 页面 | 探测改为轻连接：只握手，不建页面 |
| 覆盖安装保留 `filesDir`，旧 glibc 不刷新 | 释放标记绑定**本次安装时间戳**，每次升级强制重新释放 |
| 引擎写死 9223，旧进程可能占着端口 | 改为**系统分配的空闲端口** |
| 主动 `close()` 后的 EOF 被当故障 | 增加 `closing` 标志，不再误报 |
| 引擎被系统杀掉后只会一直报错 | **进程守护**：记录退出码并自动重启（最多 3 次） |
| 兼容层在个别 ROM 上干扰 V8 信号处理 | 预检失败时自动去掉 `LD_PRELOAD` 重试（二进制已打补丁） |
| 报错不可读 | 状态栏显示异常类型 + 含义；诊断面板可一键复制 |

诊断信息包含：设备与系统版本、ABI、`nativeLibraryDir` 文件清单与可执行位、glibc 文件清单、
可用内存与低内存阈值、CDP 地址与端口、引擎进程状态与退出码、自动重启次数、HTTP `/json/version`
预检结果、最近一次 CDP 错误、内核输出尾部、完整启动日志（同时落盘到
`Android/data/<包名>/files/tomur_diag.log`）。

## 5. 启动崩溃修复记录（v2.0.1）

早期一打开就闪退：界面构建阶段 `applyUiSettings() → updateStar() → current()` 时标签页列表仍为空，
抛 `IndexOutOfBoundsException`。修复：

- `current()` 在列表为空或索引越界时自动补建标签页并纠正索引；
- 启动全程 `runCatching`，异常时进入**安全模式**（纯文本界面）显示堆栈与设备诊断，可一键复制/导出；
- 修复内容区视图可见性，网页截图按宽度等比设置高度；
- 关键事件写入 logcat（tag `TomurBrowser`）与诊断日志。

## 6. 怎么验证（不靠真机也能测）

`tools/` 里提供了完整的验证装置：

| 脚本 | 用途 |
|---|---|
| `gen_bpf2.py` | 从 bionic `SYSCALLS.TXT` / `SECCOMP_ALLOWLIST` / `BLOCKLIST` 生成真实白名单 BPF（注意 Android 14 名单带返回类型前缀） |
| `launcher.c` | `prctl` 装上 `SECCOMP_RET_TRAP` 过滤器后 `execv` 引擎，在 x86_64 宿主机复现安卓沙箱 |
| `check_seccomp.py` / `diff_syscalls.py` | 比对实际用到的系统调用与白名单 |
| `test_ws_seccomp.sh` | 白名单下跑完整 CDP：`/json/version`、握手、`Target.createTarget` |
| `test_arm64_trace.sh` | `qemu-aarch64 -strace` 追踪 arm64 引擎全流程系统调用 |
| `cdp_nav3.py` | 导航 + 中文渲染 + 截图验收 |

已验证结论：

- x86_64 引擎在**真实 Android 14 seccomp TRAP 白名单**下，`/json/version`、WebSocket 握手、
  `Target.createTarget` 全部正常；strace 确认 DNS 查询发往 `223.5.5.5:53`，
  `https://example.com` 与 `https://www.bing.com/search?q=Linux` 均渲染成功。
- arm64 引擎在 qemu 下跑完整 CDP 流程（建目标 → 中文渲染 → 截图），实际用到的 **50 种系统调用全部在白名单内**；
  导航必应成功（标题 `Linux - Search`）。

## 7. 远程内核（可选）

Obscura 0.3.0 绑定非回环地址时**强制要求 token**，客户端已支持 `Authorization: Bearer`：

```bash
export OBSCURA_CDP_TOKEN="$(openssl rand -hex 32)"
obscura serve --port 9223 --host 0.0.0.0 --font-dir <中文字体目录>
```

在 App「引擎设置」里填 `host:port` 与同一个 token；点「使用本机内置引擎」可随时切回。
模拟器访问电脑用 `10.0.2.2:9223`，局域网用 `192.168.x.x:9223`。

> 远程模式只是排障备用，**发行版一律内置内核**，不提供需要外接 CDP 的精简版。

## 8. 旧包名提示

旧版包名 `com.obscurafox.browser`（WebView 渲染）与新版 `com.tomurbrowser.browser`（纯 Obscura）不同。
若手机上还装着旧版 ObscuraFox，请先卸载；新版首次启动会检测并弹出卸载引导。
