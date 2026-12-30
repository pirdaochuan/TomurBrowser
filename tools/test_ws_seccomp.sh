#!/bin/bash
# 在宿主机用「真实 Android 14 seccomp TRAP 白名单」复现 WebSocket 路径
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
A="${TOMUR_LAB:-$ROOT/.lab}"; mkdir -p "$A"
J=$ROOT/android/app/src/main/jniLibs/x86_64
G=$ROOT/android/app/src/main/assets/tomur/glibc_x86_64
F=$ROOT/android/app/src/main/assets/tomur/fonts
T=$A/wstest
mkdir -p "$T"
PORT=9333

export GLIBC_TUNABLES="glibc.pthread.rseq=0"
export LD_PRELOAD="$J/libtomur_shim.so"
export OBSCURA_SCRIPT_DEADLINE_MS=60000

"$A/launcher_x86_a14" "$J/libtomur_ld.so" --library-path "$G" \
  "$J/libtomur_obscura.so" serve --port $PORT --host 127.0.0.1 \
  --allow-private-network --font-dir "$F" > "$T/engine.log" 2>&1 &
EP=$!
echo "engine pid=$EP"
for i in $(seq 1 40); do
  (echo > /dev/tcp/127.0.0.1/$PORT) 2>/dev/null && break
  sleep 0.5
done
echo "--- 端口探测 ---"
(echo > /dev/tcp/127.0.0.1/$PORT) 2>/dev/null && echo "TCP 可连接" || echo "TCP 不可连接"
echo "--- HTTP /json/version ---"
curl -s -m 5 "http://127.0.0.1:$PORT/json/version" | head -c 300; echo
echo "--- 进程存活? ---"; kill -0 $EP 2>/dev/null && echo alive || echo DEAD
echo "--- WebSocket 测试 ---"
python3 - <<PY
import json,sys
try:
    import websocket
except ImportError:
    print("缺少 websocket-client"); sys.exit(0)
try:
    ws = websocket.create_connection("ws://127.0.0.1:$PORT/devtools/browser", timeout=10)
    print("WS 握手成功")
    ws.send(json.dumps({"id":1,"method":"Target.createTarget","params":{"url":"about:blank"}}))
    print("回复:", ws.recv()[:200])
    ws.close()
except Exception as e:
    print("WS 失败:", type(e).__name__, repr(str(e)))
PY
echo "--- 进程存活? ---"; kill -0 $EP 2>/dev/null && echo alive || echo DEAD
wait $EP 2>/dev/null; echo "引擎退出码=$?"
echo "--- 引擎日志 ---"; tail -25 "$T/engine.log"