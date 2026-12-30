#!/bin/bash
# Linux 版托木尔浏览器端到端实测：首次运行释放内置引擎 -> 启动 CDP -> 真实渲染网页
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
A="${TOMUR_LAB:-$ROOT/.lab}"; mkdir -p "$A"
T=$A/linuxtest
BIN=$ROOT/desktop/target/x86_64-unknown-linux-gnu/release/tomurbrowser
rm -rf "$T"; mkdir -p "$T/home/.local/share/TomurBrowser" "$T/www"

cat > "$T/www/tomur.html" <<'HTML'
<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<title>托木尔内核自检</title>
<body style="margin:0;background:#1C1B22;color:#FFF6EE;font-family:sans-serif">
<div style="padding:48px">
<h1 style="color:#FF713A;font-size:44px;margin:0 0 12px">托木尔浏览器 · Linux DEB</h1>
<p style="font-size:26px;margin:6px 0">内置 Obscura 0.3.0 内核渲染成功 ✅</p>
<p style="font-size:20px;color:#A9C8FF">电磁波波长 λ = 10 m → 0.1 m（30 MHz → 3 GHz）</p>
<p style="font-size:20px">中文显示测试：天山托木尔峰，海拔 7443 米。</p>
<div style="margin-top:24px;height:14px;width:520px;background:linear-gradient(90deg,#FF713A,#FFD24A,#7FB6FF)"></div>
</div></body></html>
HTML

# 预置设置：启动即打开本地测试页，验证内核真实渲染
cat > "$T/home/.local/share/TomurBrowser/settings.json" <<'JSON'
{"home_url":"http://127.0.0.1:8899/tomur.html","startup":"home","search_engine":"bing",
"new_tab_page":"home","theme":"dark","compact":false,"ui_scale":1.0,"page_zoom":1.0,
"show_bookmarks_bar":true,"bookmarks_pos":"top","show_status_bar":true,"show_nav_extra":true,
"show_bookmark_star":true,"address_suggestions":true,"tracking_protection":"standard",
"record_history":true,"clear_history_on_exit":false,"extract_dir":""}
JSON

cd "$T/www" && python3 -m http.server 8899 --bind 127.0.0.1 >"$T/http.log" 2>&1 &
HTTP_PID=$!
sleep 1

export HOME="$T/home"
export XDG_DATA_HOME="$T/home/.local/share"
export LIBGL_ALWAYS_SOFTWARE=1
export GALLIUM_DRIVER=llvmpipe
export WINIT_UNIX_BACKEND=x11

xvfb-run -a -s "-screen 0 1400x900x24 -nolisten tcp" bash -c '
  A="${TOMUR_LAB:-$ROOT/.lab}"; mkdir -p "$A"
  T=$A/linuxtest
  '"$BIN"' >"$T/app.log" 2>&1 &
  APP=$!
  for i in $(seq 1 60); do
    if [ -f "$T/home/.local/share/TomurBrowser/engine/v0.3.0-linux/.extracted" ]; then break; fi
    sleep 1
  done
  sleep 12
  echo "=== 进程 ==="; ps -o pid,comm,args -p $APP 2>/dev/null | tail -2
  pgrep -a obscura | head -3
  echo "=== 监听端口 ==="; ss -ltnp 2>/dev/null | grep -E "obscura|9223|:88" | head -5
  echo "=== 引擎目录 ==="; ls -la "$T/home/.local/share/TomurBrowser/engine/v0.3.0-linux/" 2>/dev/null
  echo "=== 引擎日志 ==="; tail -12 "$T/home/.local/share/TomurBrowser/engine/v0.3.0-linux/engine.log" 2>/dev/null
  echo "=== 应用日志 ==="; tail -12 "$T/app.log"
  import -window root "$T/shot_home.png" 2>/dev/null && echo "截图 OK"
  echo "=== WM_CLASS ==="; xdotool search --name "托木尔" getwindowname %@ 2>/dev/null | head -3
  W=$(xdotool search --class tomurbrowser 2>/dev/null | head -1); echo "window=$W"
  [ -n "$W" ] && xprop -id "$W" WM_CLASS 2>/dev/null
  kill $APP 2>/dev/null; pkill -f "obscura serve" 2>/dev/null
'
kill $HTTP_PID 2>/dev/null
pkill -f "http.server 8899" 2>/dev/null
echo "=== 完成 ==="
ls -la "$T/shot_home.png" 2>/dev/null