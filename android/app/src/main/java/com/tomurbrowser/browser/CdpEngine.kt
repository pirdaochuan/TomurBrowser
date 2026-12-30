package com.tomurbrowser.browser

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONObject
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Thin Chrome DevTools Protocol client talking to an Obscura v0.3.0 CDP server
 * (`obscura serve --port 9222`). Each connection owns an isolated V8 page.
 */
class CdpEngine(
    private val host: String,
    private val token: String = "",
    private val onPage: (title: String, url: String, bitmap: Bitmap?) -> Unit,
    private val onStatus: (String) -> Unit,
) {
    private val client = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.SECONDS)
        .pingInterval(20, TimeUnit.SECONDS)
        .retryOnConnectionFailure(true)
        .build()
    private var ws: WebSocket? = null
    private var reqId = 0L
    private var sessionId: String? = null
    private var targetId: String? = null
    private var tracking: String = "standard"
    private var pageZoom: Double = 1.0
    private val futures = ConcurrentHashMap<Long, CompletableFuture<JSONObject>>()

    /** 最近一次底层失败的可读描述，供诊断面板展示。 */
    @Volatile var lastError: String = ""
        private set

    /** 是否已由本端主动关闭，用于把「关闭后的 EOF」和真故障区分开。 */
    @Volatile private var closing = false

    private val listener = object : WebSocketListener() {
        override fun onOpen(webSocket: WebSocket, response: Response) {
            openLatch.countDown()
        }
        override fun onMessage(webSocket: WebSocket, text: String) {
            try {
                val msg = JSONObject(text)
                val id = msg.optLong("id", -1)
                if (id > 0) {
                    futures.remove(id)?.complete(msg)
                }
            } catch (_: Exception) {
            }
        }
        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            // 我们主动 close() 之后，服务端往往直接断开 TCP 而不回 Close 帧，
            // OkHttp 读到 EOF 会抛一个 message 为 null 的 EOFException。
            // 那不是故障，以前却把它当成错误刷成「连接失败: null」，把正常状态盖掉了。
            if (closing) {
                futures.values.forEach { it.completeExceptionally(t) }
                futures.clear()
                return
            }
            val desc = describe(t, response)
            lastError = desc
            onStatus("Obscura 连接失败: $desc")
            futures.values.forEach { it.completeExceptionally(t) }
            futures.clear()
        }
        override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
            futures.values.forEach { it.completeExceptionally(IllegalStateException("CDP 已关闭")) }
            futures.clear()
        }
    }
    private val openLatch = CountDownLatch(1)

    fun connect() = connect(false)

    /**
     * @param light true 时只做 WebSocket 握手，不创建 V8 页面。
     *   连通性探测用轻连接，避免每次探测都拉起一个 V8 isolate 拖慢真机。
     */
    fun connect(light: Boolean) {
        val url = if (host.startsWith("ws://") || host.startsWith("wss://")) host else "ws://$host/devtools/browser"
        val req = Request.Builder().url(url)
        if (token.isNotEmpty()) req.header("Authorization", "Bearer $token")
        ws = client.newWebSocket(req.build(), listener)
        if (!openLatch.await(20, TimeUnit.SECONDS)) {
            val why = lastError.ifEmpty { "握手超时（20 秒无响应）" }
            throw IllegalStateException("无法连接 Obscura CDP: $host · $why")
        }
        if (light) {
            onStatus("Obscura CDP 已连接 · $host")
            return
        }
        val created = call("Target.createTarget", JSONObject().put("url", "about:blank"))
        targetId = created.getJSONObject("result").getString("targetId")
        val attached = call("Target.attachToTarget", JSONObject().put("targetId", targetId).put("flatten", true))
        sessionId = attached.getJSONObject("result").getString("sessionId")
        call("Page.enable", JSONObject())
        call("Runtime.enable", JSONObject())
        configure(tracking, pageZoom)
        onStatus("Obscura CDP 已连接 · $host")
    }

    companion object {
        /** 把底层异常翻译成人话：EOF = 对端直接断开（内核多半已退出）。 */
        fun describe(t: Throwable?, response: Response?): String {
            if (t == null) return "未知错误"
            val name = t.javaClass.simpleName.ifEmpty { t.javaClass.name }
            val msg = t.message?.trim().orEmpty()
            val http = response?.let { " · HTTP ${it.code}" } ?: ""
            val hint = when {
                t is java.io.EOFException -> "（内核在握手/通信中直接断开了连接，通常意味着引擎进程已退出或被系统杀掉）"
                t is java.net.ConnectException -> "（端口无人监听，引擎没有起来）"
                t is java.net.SocketTimeoutException -> "（超时，引擎可能仍在初始化）"
                t is java.io.InterruptedIOException -> "（连接被取消）"
                else -> ""
            }
            return if (msg.isEmpty()) "$name$hint$http" else "$name: $msg$hint$http"
        }

        /**
         * CDP 之前的 HTTP 预检：能拿到 /json/version 说明内核活着且 HTTP 栈正常，
         * 此时若 WebSocket 仍失败，问题就在 WS 升级或内核随后崩溃，而不是「没启动」。
         */
        fun httpProbe(host: String, token: String): String {
            val base = host.removePrefix("ws://").removePrefix("wss://")
            val cli = OkHttpClient.Builder()
                .connectTimeout(5, TimeUnit.SECONDS)
                .readTimeout(5, TimeUnit.SECONDS)
                .build()
            val rb = Request.Builder().url("http://$base/json/version")
            if (token.isNotEmpty()) rb.header("Authorization", "Bearer $token")
            return try {
                cli.newCall(rb.build()).execute().use { r ->
                    val body = r.body?.string()?.take(160) ?: ""
                    "HTTP ${r.code} ${body.replace('\n', ' ')}"
                }
            } catch (e: Exception) {
                "HTTP 预检失败 · ${describe(e, null)}"
            }
        }
    }

    fun configure(trackingLevel: String, zoom: Double) {
        tracking = trackingLevel
        pageZoom = zoom
        val patterns = when (trackingLevel) {
            "off" -> arrayOf<String>()
            "strict" -> arrayOf(
                "*doubleclick.net*", "*googletagmanager.com*", "*google-analytics.com*",
                "*connect.facebook.net*", "*facebook.net*", "*adservice.google.com*",
                "*scorecardresearch.com*", "*analytics.twitter.com*", "*taboola.com*",
                "*outbrain.com*", "*criteo.com*", "*quantserve.com*", "*hotjar.com*"
            )
            else -> arrayOf(
                "*doubleclick.net*", "*googletagmanager.com*", "*google-analytics.com*",
                "*connect.facebook.net*", "*scorecardresearch.com*"
            )
        }
        val arr = org.json.JSONArray()
        patterns.forEach { arr.put(it) }
        runCatching { call("Network.enable", JSONObject()) }
        runCatching { call("Network.setBlockedURLs", JSONObject().put("urls", arr)) }
        if (zoom != 1.0) applyZoom()
    }

    private fun applyZoom() {
        val expr = "(function(){var s=document.getElementById('tomur-zoom');if(!s){s=document.createElement('style');s.id='tomur-zoom';(document.head||document.documentElement).appendChild(s);}s.textContent='html{zoom:$pageZoom}';})()"
        runCatching { call("Runtime.evaluate", JSONObject().put("expression", expr)) }
    }

    fun setViewport(width: Int, height: Int) {
        call("Emulation.setDeviceMetricsOverride", JSONObject()
            .put("width", width.coerceAtLeast(320))
            .put("height", height.coerceAtLeast(400))
            .put("deviceScaleFactor", 1)
            .put("mobile", true))
    }

    fun navigate(url: String, width: Int, height: Int) {
        setViewport(width, height)
        call("Page.navigate", JSONObject().put("url", url))
        waitReady()
        applyZoom()
        refresh()
    }

    fun reload(width: Int, height: Int) {
        setViewport(width, height)
        call("Page.reload", JSONObject().put("ignoreCache", false))
        waitReady()
        applyZoom()
        refresh()
    }

    fun goBack(width: Int, height: Int) {
        setViewport(width, height)
        call("Page.goBack", JSONObject())
        waitReady()
        refresh()
    }

    fun goForward(width: Int, height: Int) {
        setViewport(width, height)
        call("Page.goForward", JSONObject())
        waitReady()
        refresh()
    }

    fun refresh() {
        val info = call("Runtime.evaluate", JSONObject()
            .put("expression", "JSON.stringify([document.title, location.href])")
            .put("returnByValue", true))
        val raw = info.optJSONObject("result")?.optJSONObject("result")?.optString("value", "[]") ?: "[]"
        var title = "托木尔浏览器"
        var url = ""
        try {
            val arr = org.json.JSONArray(raw)
            if (arr.length() >= 2) {
                title = arr.getString(0)
                url = arr.getString(1)
            }
        } catch (_: Exception) {}
        val shot = call("Page.captureScreenshot", JSONObject()
            .put("format", "png")
            .put("fromSurface", true)
            .put("captureBeyondViewport", false))
        val b64 = shot.optJSONObject("result")?.optString("data") ?: ""
        val bitmap = if (b64.isNotEmpty()) {
            val bytes = Base64.decode(b64, Base64.DEFAULT)
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        } else null
        onPage(title, url, bitmap)
    }

    fun waitReady() {
        Thread.sleep(350)
        val deadline = System.currentTimeMillis() + 9_000
        while (System.currentTimeMillis() < deadline) {
            try {
                val r = call("Runtime.evaluate", JSONObject()
                    .put("expression", "JSON.stringify([document.readyState, document.body ? document.body.innerText.length : 0])")
                    .put("returnByValue", true), 3000)
                val raw = r.optJSONObject("result")?.optJSONObject("result")?.optString("value", "[]") ?: "[]"
                val arr = org.json.JSONArray(raw)
                if (arr.optString(0) == "complete" || arr.optInt(1) > 20) break
            } catch (_: Exception) {}
            Thread.sleep(200)
        }
        Thread.sleep(150)
    }

    fun dispatchMouse(type: String, x: Double, y: Double, button: String = "left", clickCount: Int = 1,
                      deltaX: Double = 0.0, deltaY: Double = 0.0) {
        val p = JSONObject()
            .put("type", type).put("x", x).put("y", y)
            .put("button", button).put("clickCount", clickCount)
        if (type == "mouseWheel") p.put("deltaX", deltaX).put("deltaY", deltaY)
        call("Input.dispatchMouseEvent", p)
    }

    fun dispatchKey(type: String, key: String, code: String, vk: Int, text: String? = null, modifiers: Int = 0) {
        val p = JSONObject()
            .put("type", type).put("key", key).put("code", code)
            .put("windowsVirtualKeyCode", vk).put("nativeVirtualKeyCode", vk)
            .put("modifiers", modifiers)
        if (text != null) p.put("text", text).put("unmodifiedText", text)
        call("Input.dispatchKeyEvent", p)
    }

    fun extract(mode: String): String {
        val expr = when (mode) {
            "links" -> "JSON.stringify(Array.from(document.links).map(a=>a.href+'  '+a.textContent.trim()).slice(0,300))"
            "html" -> "document.documentElement.outerHTML"
            else -> "document.body ? document.body.innerText : ''"
        }
        val r = call("Runtime.evaluate", JSONObject().put("expression", expr).put("returnByValue", true))
        return r.optJSONObject("result")?.optJSONObject("result")?.optString("value", "") ?: ""
    }

    fun close() {
        closing = true
        try { ws?.close(1000, "bye") } catch (_: Exception) {}
    }

    private fun call(method: String, params: JSONObject, timeoutMs: Long = 25_000): JSONObject {
        val socket = ws ?: throw IllegalStateException("CDP 未连接")
        synchronized(this) { reqId += 1 }
        val id = reqId
        val msg = JSONObject().put("id", id).put("method", method).put("params", params)
        sessionId?.let { msg.put("sessionId", it) }
        val future = CompletableFuture<JSONObject>()
        futures[id] = future
        socket.send(msg.toString())
        val res = future.get(timeoutMs, TimeUnit.MILLISECONDS)
        if (res.has("error")) throw IllegalStateException("$method: ${res.getJSONObject("error")}")
        return res
    }
}
