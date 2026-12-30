#!/bin/bash
# 常驻测试环境：Xvfb :99 + 托木尔浏览器（便于分步点击验证 UI）
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
A="${TOMUR_LAB:-$ROOT/.lab}"; mkdir -p "$A"
T=$A/linuxtest2
BIN=$ROOT/desktop/target/x86_64-unknown-linux-gnu/release/tomurbrowser
mkdir -p "$T/home/.local/share/TomurBrowser" "$T/www"
cp "$A/linuxtest/www/tomur.html" "$T/www/" 2>/dev/null

cd "$T/www" && python3 -m http.server 8899 --bind 127.0.0.1 >"$T/http.log" 2>&1 &
echo $! > "$T/http.pid"
sleep 1

Xvfb :99 -screen 0 1400x900x24 -nolisten tcp >"$T/xvfb.log" 2>&1 &
echo $! > "$T/xvfb.pid"
sleep 2

export HOME="$T/home"
export XDG_DATA_HOME="$T/home/.local/share"
export DISPLAY=:99
export LIBGL_ALWAYS_SOFTWARE=1
export GALLIUM_DRIVER=llvmpipe
export WINIT_UNIX_BACKEND=x11
# 命令行直接传网址，验证 .desktop 的 Exec=tomurbrowser %u 关联能力
"$BIN" "http://127.0.0.1:8899/tomur.html" >"$T/app.log" 2>&1 &
echo $! > "$T/app.pid"
wait