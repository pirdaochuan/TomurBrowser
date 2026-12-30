import websocket, json, time
ws = websocket.create_connection("ws://127.0.0.1:9223/devtools/page/page-1", timeout=20)
mid=0
def cmd(method, params=None):
    global mid; mid+=1
    ws.send(json.dumps({"id":mid,"method":method,"params":params or {}}))
    while True:
        m=json.loads(ws.recv())
        if m.get("id")==mid: return m
cmd("Page.enable")
r=cmd("Page.navigate",{"url":"https://example.com"})
print("navigate:", json.dumps(r.get("result",{}),ensure_ascii=False))
time.sleep(6)
r=cmd("Runtime.evaluate",{"expression":"document.title + ' | ' + document.body.innerText.slice(0,80)","returnByValue":True})
print("页面内容:", json.dumps(r.get("result",{}).get("result",{}).get("value",""),ensure_ascii=False))
ws.close()
