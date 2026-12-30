#!/bin/bash
# arm64 引擎在 qemu 下跑完整 CDP 流程，抓取全部 syscall，与 Android 14 白名单比对
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
A="${TOMUR_LAB:-$ROOT/.lab}"; mkdir -p "$A"
J=$ROOT/android/app/src/main/jniLibs/arm64-v8a
G=$ROOT/android/app/src/main/assets/tomur/glibc
F=$ROOT/android/app/src/main/assets/tomur/fonts
T=$A/arm64trace
mkdir -p "$T"
PORT=9444

export GLIBC_TUNABLES="glibc.pthread.rseq=0"
export LD_PRELOAD="$J/libtomur_shim.so"
export OBSCURA_SCRIPT_DEADLINE_MS=60000
export QEMU_STRACE=1

qemu-aarch64-static -strace "$J/libtomur_ld.so" --library-path "$G" \
  "$J/libtomur_obscura.so" serve --port $PORT --host 127.0.0.1 \
  --allow-private-network --font-dir "$F" > "$T/engine.out" 2> "$T/trace.log" &
EP=$!
echo "qemu pid=$EP"
for i in $(seq 1 90); do
  (echo > /dev/tcp/127.0.0.1/$PORT) 2>/dev/null && break
  sleep 1
done
echo "--- TCP ---"; (echo > /dev/tcp/127.0.0.1/$PORT) 2>/dev/null && echo OK || echo FAIL
echo "--- HTTP ---"; curl -s -m 8 "http://127.0.0.1:$PORT/json/version" | head -c 120; echo
echo "--- WS + 渲染 ---"
timeout 120 python3 - <<PY
import json, websocket
try:
    ws = websocket.create_connection("ws://127.0.0.1:$PORT/devtools/browser", timeout=30)
    print("WS 握手成功")
    mid=0
    def cmd(m,p=None,sid=None):
        global mid; mid+=1
        msg={"id":mid,"method":m,"params":p or {}}
        if sid: msg["sessionId"]=sid
        ws.send(json.dumps(msg))
        while True:
            r=json.loads(ws.recv())
            if r.get("id")==mid: return r
    r=cmd("Target.createTarget",{"url":"data:text/html,<title>arm64</title><h1>托木尔 OK</h1>"})
    tid=r.get("result",{}).get("targetId"); print("target:",tid)
    a=cmd("Target.attachToTarget",{"targetId":tid,"flatten":True})
    sid=a.get("result",{}).get("sessionId")
    import time; time.sleep(3)
    e=cmd("Runtime.evaluate",{"expression":"document.title+' || '+document.body.innerText","returnByValue":True},sid)
    print("渲染:", json.dumps(e.get("result",{}).get("result",{}).get("value",""),ensure_ascii=False))
    s=cmd("Page.captureScreenshot",{"format":"png"},sid)
    print("截图字节:", len(s.get("result",{}).get("data","")))
    ws.close(); print("完成")
except Exception as ex:
    print("失败:", type(ex).__name__, repr(str(ex)))
PY
echo "--- qemu 存活? ---"; kill -0 $EP 2>/dev/null && echo alive || echo DEAD
kill $EP 2>/dev/null; sleep 1; kill -9 $EP 2>/dev/null
echo "--- trace 行数 ---"; wc -l < "$T/trace.log"
echo "--- 引擎 stdout ---"; tail -8 "$T/engine.out"