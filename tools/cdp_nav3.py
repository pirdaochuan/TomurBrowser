import websocket, json, time
ws = websocket.create_connection("ws://127.0.0.1:9223/devtools/browser", timeout=20)
mid=0
def cmd(method, params=None, sessionId=None):
    global mid; mid+=1
    msg={"id":mid,"method":method,"params":params or {}}
    if sessionId: msg["sessionId"]=sessionId
    ws.send(json.dumps(msg))
    while True:
        m=json.loads(ws.recv())
        if m.get("id")==mid: return m
r=cmd("Target.createTarget",{"url":"data:text/html,<title>托木尔</title><h1>内置引擎渲染成功 OK</h1>"})
print("createTarget:", json.dumps(r,ensure_ascii=False)[:200])
tid=r.get("result",{}).get("targetId")
if tid:
    a=cmd("Target.attachToTarget",{"targetId":tid,"flatten":True})
    sid=a.get("result",{}).get("sessionId")
    time.sleep(2)
    e=cmd("Runtime.evaluate",{"expression":"document.title+' || '+document.body.innerText","returnByValue":True},sessionId=sid)
    print("渲染内容:", json.dumps(e.get("result",{}).get("result",{}).get("value",""),ensure_ascii=False))
ws.close()
