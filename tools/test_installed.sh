#!/bin/bash
# 安装后验收：以全新用户 HOME 启动 /usr/bin/tomurbrowser，验证「装完即用」
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
A="${TOMUR_LAB:-$ROOT/.lab}"; mkdir -p "$A"
T=$A/debtest
rm -rf "$T"; mkdir -p "$T/home" "$T/www"
cp "$A/linuxtest/www/tomur.html" "$T/www/"

cd "$T/www" && python3 -m http.server 8901 --bind 127.0.0.1 >"$T/http.log" 2>&1 &
HP=$!
sleep 1

export HOME="$T/home"
unset XDG_DATA_HOME
export LIBGL_ALWAYS_SOFTWARE=1 GALLIUM_DRIVER=llvmpipe WINIT_UNIX_BACKEND=x11

xvfb-run -a -s "-screen 0 1400x900x24 -nolisten tcp" bash -c '
  A="${TOMUR_LAB:-$ROOT/.lab}"; mkdir -p "$A"
  T=$A/debtest
  /usr/bin/tomurbrowser "http://127.0.0.1:8901/tomur.html" >"$T/app.log" 2>&1 &
  APP=$!
  for i in $(seq 1 60); do
    [ -f "$T/home/.local/share/TomurBrowser/engine/v0.3.0-linux/.extracted" ] && break
    sleep 1
  done
  sleep 12
  echo "=== 首次运行释放的内核 ==="
  ls -la "$T/home/.local/share/TomurBrowser/engine/v0.3.0-linux/" 2>/dev/null
  echo "=== 内核进程 ==="; pgrep -a obscura | head -2
  echo "=== CDP 端口 ==="; ss -ltnp 2>/dev/null | grep obscura | head -2
  echo "=== 引擎 stderr ==="; cat "$T/home/.local/share/TomurBrowser/engine/v0.3.0-linux/engine.log" 2>/dev/null | tail -5
  echo "=== 应用 stderr ==="; tail -5 "$T/app.log"
  import -window root "$T/shot_installed.png" 2>/dev/null && echo "截图 OK"
  kill $APP 2>/dev/null; pkill -f "obscura serve" 2>/dev/null
'
kill $HP 2>/dev/null; pkill -f "http.server 8901" 2>/dev/null
echo "=== 验收完成 ==="