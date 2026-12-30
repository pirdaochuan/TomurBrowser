import websocket, json, time
ws = websocket.create_connection("ws://127.0.0.1:9223/devtools/page/page-1", timeout=20)
mid=0
def cmd(method, params=None):
    global mid; mid+=1
    ws.send(json.dumps({"id":mid,"method":method,"params":params or {}}))
    while True:
        m=json.loads(ws.recv())
        if m.get("id")==mid: return m
cmd("Page.enable"); cmd("Runtime.enable")
r=cmd("Page.navigate",{"url":"data:text/html,<title>托木尔测试</title><h1>内置引擎渲染成功</h1>"})
print("navigate 完整:", json.dumps(r,ensure_ascii=False))
time.sleep(3)
r=cmd("Runtime.evaluate",{"expression":"document.title+' || '+document.body.innerText","returnByValue":True})
print("data: 页面:", json.dumps(r.get("result",{}).get("result",{}).get("value",""),ensure_ascii=False))
r=cmd("Runtime.evaluate",{"expression":"location.href","returnByValue":True})
print("当前 URL:", json.dumps(r.get("result",{}).get("result",{}).get("value",""),ensure_ascii=False))
ws.close()
