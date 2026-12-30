package com.tomurbrowser.browser

import android.annotation.SuppressLint
import android.app.AlertDialog
import android.content.Context
import android.graphics.Bitmap
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.text.InputType
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.*
import android.widget.ScrollView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import org.json.JSONArray
import org.json.JSONObject
import java.net.URLEncoder
import java.util.concurrent.Executors

/**
 * 托木尔浏览器 Android 版
 * 渲染内核仅使用 Obscura v0.3.0（通过 CDP 连接），不使用 Chromium / WebView / 系统网页组件。
 */
class MainActivity : AppCompatActivity() {

    private data class BrowserTab(
        var title: String = "托木尔浏览器",
        var url: String = "about:home",
        var history: MutableList<String> = mutableListOf(),
        var index: Int = -1,
        var cdp: CdpEngine? = null,
        var bitmap: Bitmap? = null,
        var cssWidth: Int = 412,
        var cssHeight: Int = 840,
    )

    private data class Bookmark(val title: String, val url: String, val ts: Long)
    private data class HistoryItem(var title: String, val url: String, val ts: Long)
    private data class Settings(
        var homeUrl: String = "about:home",
        var searchEngine: String = "bing",
        var tracking: String = "standard",
        var pageZoom: Double = 1.0,
        var showBookmarksBar: Boolean = true,
        var showStatusBar: Boolean = true,
        var showExtraTools: Boolean = true,
        var recordHistory: Boolean = true,
        var clearOnExit: Boolean = false,
    )

    private val normalTabs = mutableListOf<BrowserTab>()
    private val privateTabs = mutableListOf<BrowserTab>()
    private var activeIndex = 0
    private var privateActiveIndex = 0
    private var privateMode = false

    private val executor = Executors.newCachedThreadPool()
    private val mainHandler = android.os.Handler(android.os.Looper.getMainLooper())
    private lateinit var prefs: android.content.SharedPreferences

    private var cdpHost = "127.0.0.1:9223"
    private var cdpToken = ""
    private var cdpAvailable = false
    private var bookmarks = mutableListOf<Bookmark>()
    private var history = mutableListOf<HistoryItem>()
    private val settings = Settings()

    private lateinit var tabCountBtn: TextView
    private lateinit var addressEdit: EditText
    private lateinit var starBtn: TextView
    private lateinit var tabStrip: LinearLayout
    private lateinit var tabBar: LinearLayout
    private lateinit var statusText: TextView
    private lateinit var statusDot: TextView
    private lateinit var engineBar: LinearLayout
    private lateinit var contentFrame: FrameLayout
    private lateinit var homeView: LinearLayout
    private lateinit var homeSearch: EditText
    private lateinit var guideView: LinearLayout
    private lateinit var guideText: TextView
    private lateinit var cdpScroll: ScrollView
    private lateinit var cdpImage: ImageView
    private lateinit var bottomBar: LinearLayout
    private lateinit var backBtn: TextView
    private lateinit var forwardBtn: TextView
    private lateinit var reloadBtn: TextView
    private lateinit var extraTools: List<View>

    private var engineProcess: Process? = null
    @Volatile private var engineStopping = false
    @Volatile private var engineStarting = false
    @Volatile private var engineRestarts = 0
    @Volatile private var enginePort = 9223
    @Volatile private var lastCdpError = ""
    @Volatile private var lastHttpProbe = ""
    private var safeMode = false
    private val diagLog = StringBuilder()
    private val engineLog = StringBuilder()

    @SuppressLint("SetTextI18n")
    override fun onCreate(savedInstanceState: Bundle?) {
        installCrashRecorder()
        super.onCreate(savedInstanceState)
        prefs = getSharedPreferences("tomurbrowser", Context.MODE_PRIVATE)
        val ver = versionNameOf()
        val prevVer = prefs.getString("boot_version", null)
        val prevOk = prefs.getBoolean("boot_ok", false)
        prefs.edit().putBoolean("boot_ok", false).putString("boot_version", ver).apply()
        diag("=== 启动 $ver · Android ${android.os.Build.VERSION.RELEASE} (SDK ${android.os.Build.VERSION.SDK_INT}) · " +
            "${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL} · ABI ${android.os.Build.SUPPORTED_ABIS.joinToString()} ===")
        if (prevVer == ver && !prevOk) {
            safeMode = true
            diag("上次启动未完成，进入安全模式（不启动内置引擎，不加载历史数据）")
            buildSafeUi()
            return
        }
        val result = runCatching {
            loadData()
            buildUi()
            if (tabs().isEmpty()) addTab("about:home") else switchTab(0)
            warnLegacyWebViewApp()
            startBundledEngine()
            intent?.data?.let { uri -> navigateActive(uri.toString()) }
        }
        result.exceptionOrNull()?.let { e ->
            safeMode = true
            diag("启动异常: $e\n" + e.stackTrace.take(18).joinToString("\n") { "  at $it" })
            buildSafeUi()
            return
        }
        window.decorView.postDelayed({
            if (!safeMode) prefs.edit().putBoolean("boot_ok", true).apply()
        }, 2000)
    }

    private fun versionNameOf(): String = runCatching {
        packageManager.getPackageInfo(packageName, 0).versionName ?: "?"
    }.getOrDefault("?")

    private fun versionCodeOf(): Long = runCatching {
        val pi = packageManager.getPackageInfo(packageName, 0)
        if (android.os.Build.VERSION.SDK_INT >= 28) pi.longVersionCode else pi.versionCode.toLong()
    }.getOrDefault(-1L)

    private fun diagFile(): java.io.File =
        java.io.File(getExternalFilesDir(null) ?: filesDir, "tomur_diag.log")

    private fun diag(msg: String) {
        val line = "[" + java.text.SimpleDateFormat("HH:mm:ss", java.util.Locale.US)
            .format(java.util.Date()) + "] " + msg
        diagLog.appendLine(line)
        runCatching { android.util.Log.i("TomurBrowser", line) }
        runCatching {
            val f = diagFile()
            f.parentFile?.mkdirs()
            f.appendText(line + "\n")
        }
    }

    private fun installCrashRecorder() {
        val prev = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { t, e ->
            val text = "$e\n" + e.stackTrace.take(22).joinToString("\n") { "  at $it" }
            runCatching {
                getSharedPreferences("tomurbrowser", Context.MODE_PRIVATE).edit()
                    .putString("last_crash", text).apply()
            }
            runCatching { diag("CRASH thread=" + t.name + "\n" + text) }
            if (prev != null) runCatching { prev.uncaughtException(t, e) }
            else runCatching { android.os.Process.killProcess(android.os.Process.myPid()) }
        }
    }

    private fun diagnosticsText(): String {
        val sb = StringBuilder()
        val nativeDir = applicationInfo.nativeLibraryDir
        sb.appendLine("版本: ${versionNameOf()} (versionCode ${versionCodeOf()})")
        sb.appendLine("设备: ${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL}")
        sb.appendLine("系统: Android ${android.os.Build.VERSION.RELEASE} (SDK ${android.os.Build.VERSION.SDK_INT})")
        sb.appendLine("ABI: ${android.os.Build.SUPPORTED_ABIS.joinToString()}")
        sb.appendLine("nativeLibraryDir: $nativeDir")
        java.io.File(nativeDir).listFiles()?.sortedBy { it.name }?.forEach {
            sb.appendLine("  ${it.name}  ${it.length()} bytes  exec=${it.canExecute()}")
        }
        val glibc = java.io.File(filesDir, "tomur/glibc")
        sb.appendLine("glibc 目录: ${glibc.absolutePath}  存在=${glibc.exists()}  文件数=${glibc.listFiles()?.size ?: 0}")
        glibc.listFiles()?.sortedBy { it.name }?.forEach {
            sb.appendLine("  ${it.name}  ${it.length()} bytes")
        }
        sb.appendLine("内存: 可用 ${runCatching {
            val am = getSystemService(Context.ACTIVITY_SERVICE) as android.app.ActivityManager
            val mi = android.app.ActivityManager.MemoryInfo(); am.getMemoryInfo(mi)
            "${mi.availMem / 1048576} MB / 阈值 ${mi.threshold / 1048576} MB 低内存=${mi.lowMemory}"
        }.getOrDefault("?")}")
        sb.appendLine("\n--- 引擎运行时状态 ---")
        sb.appendLine("cdpHost: $cdpHost   manual_cdp=${prefs.getBoolean("manual_cdp", false)}")
        sb.appendLine("引擎进程: ${runCatching {
            val p = engineProcess
            if (p == null) "（未启动）" else if (p.isAlive) "运行中 pid 存活" else "已退出 exit=${p.exitValue()}"
        }.getOrDefault("?")}")
        sb.appendLine("自动重启次数: $engineRestarts")
        sb.appendLine("HTTP 预检: ${lastHttpProbe.ifEmpty { "（未执行）" }}")
        sb.appendLine("最近 CDP 错误: ${lastCdpError.ifEmpty { "（无）" }}")
        sb.appendLine("引擎输出:\n${engineLog.toString().takeLast(1500).ifEmpty { "（空）" }}")
        sb.appendLine("上次异常堆栈:\n${prefs.getString("last_crash", null) ?: "（无）"}")
        sb.appendLine("\n--- 本次启动日志 ---")
        sb.append(diagLog.toString().takeLast(5000))
        val logFile = diagFile()
        if (logFile.exists()) {
            sb.appendLine("\n--- 历史日志 (${logFile.absolutePath}) ---")
            sb.append(runCatching { logFile.readText().takeLast(4000) }.getOrDefault("读取失败"))
        }
        return sb.toString()
    }

    /** 安全模式：完全独立的纯文本界面，不依赖任何正常模式的成员视图，保证打开不再闪退。 */
    @SuppressLint("SetTextI18n")
    private fun buildSafeUi() {
        val scroll = ScrollView(this)
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#141318"))
            setPadding(dp(18), dp(32), dp(18), dp(24))
        }
        val title = TextView(this).apply {
            text = "托木尔浏览器 · 安全模式"
            textSize = 20f
            setTypeface(null, Typeface.BOLD)
            setTextColor(Color.parseColor("#FFF1E6"))
        }
        val info = TextView(this).apply {
            text = "上次启动过程中发生异常，已自动切换到安全模式。\n" +
                "下面是完整的崩溃堆栈与设备诊断信息，请截图或导出发给我们。\n"
            textSize = 12f
            setTextColor(Color.parseColor("#FFB86C"))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { topMargin = dp(8) }
        }
        val detail = TextView(this).apply {
            text = diagnosticsText()
            textSize = 10.5f
            setTextColor(Color.parseColor("#B3B1AD"))
            typeface = android.graphics.Typeface.MONOSPACE
            setTextIsSelectable(true)
            setPadding(dp(12), dp(12), dp(12), dp(12))
            background = roundedBg(Color.parseColor("#24232B"), 8)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { topMargin = dp(12) }
        }
        val retry = Button(this).apply {
            text = "清除崩溃记录并重新启动"
            setTextColor(Color.parseColor("#FFFFFF"))
            background = roundedBg(Color.parseColor("#FF713A"), 20)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(46)
            ).apply { topMargin = dp(16) }
            setOnClickListener {
                prefs.edit().putBoolean("boot_ok", true).remove("last_crash").apply()
                finish()
                startActivity(Intent(this@MainActivity, MainActivity::class.java))
            }
        }
        val export = Button(this).apply {
            text = "导出诊断日志到文件"
            setTextColor(Color.parseColor("#FBF9F8"))
            background = roundedBg(Color.parseColor("#42414D"), 20)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(44)
            ).apply { topMargin = dp(10) }
            setOnClickListener {
                val f = diagFile()
                runCatching {
                    f.parentFile?.mkdirs()
                    f.writeText(diagnosticsText())
                    Toast.makeText(this@MainActivity, "已导出: ${f.absolutePath}", Toast.LENGTH_LONG).show()
                }.onFailure {
                    Toast.makeText(this@MainActivity, "导出失败: ${it.message}", Toast.LENGTH_LONG).show()
                }
            }
        }
        val copy = Button(this).apply {
            text = "复制诊断信息到剪贴板"
            setTextColor(Color.parseColor("#FBF9F8"))
            background = roundedBg(Color.parseColor("#42414D"), 20)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(44)
            ).apply { topMargin = dp(10) }
            setOnClickListener {
                runCatching {
                    val cm = getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                    cm.setPrimaryClip(android.content.ClipData.newPlainText("tomur-diag", diagnosticsText()))
                    Toast.makeText(this@MainActivity, "已复制，可直接粘贴发送", Toast.LENGTH_LONG).show()
                }.onFailure {
                    Toast.makeText(this@MainActivity, "复制失败: ${it.message}", Toast.LENGTH_LONG).show()
                }
            }
        }
        col.addView(title)
        col.addView(info)
        col.addView(detail)
        col.addView(retry)
        col.addView(copy)
        col.addView(export)
        scroll.addView(col)
        setContentView(scroll)
    }

    /** 若手机上仍残留早期使用 WebView 的 ObscuraFox 旧版，引导卸载，避免图标混淆。 */
    private fun warnLegacyWebViewApp() {
        try {
            packageManager.getPackageInfo("com.obscurafox.browser", 0)
            AlertDialog.Builder(this)
                .setTitle("检测到旧版 WebView 浏览器")
                .setMessage("您手机上还装有早期使用 WebView 的「ObscuraFox」旧版（com.obscurafox.browser）。\n\n" +
                    "当前运行的是托木尔浏览器 v2.0，已内置 Obscura 0.3.0 内核，完全不使用 WebView。\n\n" +
                    "建议卸载旧版，避免桌面图标混淆。")
                .setPositiveButton("卸载旧版") { _, _ ->
                    try {
                        startActivity(Intent(Intent.ACTION_UNINSTALL_PACKAGE,
                            android.net.Uri.parse("package:com.obscurafox.browser")))
                    } catch (_: Exception) {
                        Toast.makeText(this, "请在设置中手动卸载旧版 ObscuraFox", Toast.LENGTH_LONG).show()
                    }
                }
                .setNegativeButton("稍后", null)
                .show()
        } catch (_: Exception) {}
    }

    /** 在 arm64 设备上直接启动 APK 内置的 Obscura 0.3.0 引擎（glibc 运行库随包提供）。 */
    private fun startBundledEngine() {
        if (engineStarting) { diag("引擎启动已在进行中，跳过重复启动"); return }
        engineStarting = true
        val nativeDir = applicationInfo.nativeLibraryDir
        var ld = java.io.File(nativeDir, "libtomur_ld.so")
        var engine = java.io.File(nativeDir, "libtomur_obscura.so")
        if (!ld.exists() || !engine.exists()) {
            engineStarting = false
            diag("内置引擎文件缺失: ld=${ld.exists()} engine=${engine.exists()}")
            setStatus("本机引擎不可用 · 请使用远程 CDP", "#FFB86C")
            checkConnection()
            return
        }
        // 按 ABI 选择随包携带的 glibc 运行库目录
        val abi = when {
            nativeDir.contains("x86_64") -> "x86_64"
            nativeDir.contains("arm64") -> "arm64-v8a"
            else -> android.os.Build.SUPPORTED_ABIS.firstOrNull() ?: "arm64-v8a"
        }
        val assetDir = if (abi == "x86_64") "tomur/glibc_x86_64" else "tomur/glibc"
        setStatus("正在启动内置 Obscura 0.3.0 引擎（$abi）…", "#FFB86C")
        diag("准备启动内置引擎 abi=$abi ld=${ld.absolutePath} engine=${engine.absolutePath}")
        executor.execute {
            try {
                val root = java.io.File(filesDir, "tomur")
                val glibcDir = java.io.File(root, "glibc")
                val fontDir = java.io.File(root, "fonts")
                val binDir = java.io.File(root, "bin")
                // 标记必须跟着「本次安装时间」走：覆盖安装时 filesDir 会保留，
                // 旧版 glibc 若不刷新就会和新内核不匹配，表现为引擎能监听但一连 CDP 就断。
                val installStamp = runCatching {
                    packageManager.getPackageInfo(packageName, 0).lastUpdateTime
                }.getOrDefault(0L)
                val marker = java.io.File(root, "assets.$abi.$installStamp.v8")
                if (!marker.exists()) {
                    root.mkdirs()
                    glibcDir.mkdirs(); fontDir.mkdirs(); binDir.mkdirs()
                    glibcDir.listFiles()?.forEach { it.delete() }
                    binDir.listFiles()?.forEach { it.delete() }
                    root.listFiles()?.filter { it.name.startsWith("assets.") }?.forEach { it.delete() }
                    diag("刷新内置运行库 abi=$abi installStamp=$installStamp")
                    assets.list(assetDir)?.forEach { name ->
                        assets.open("$assetDir/$name").use { inp ->
                            java.io.FileOutputStream(java.io.File(glibcDir, name)).use { out -> inp.copyTo(out) }
                        }
                    }
                    assets.open("tomur/fonts/NotoSansCJKsc-Regular.otf").use { inp ->
                        java.io.FileOutputStream(java.io.File(fontDir, "NotoSansCJKsc-Regular.otf")).use { out ->
                            inp.copyTo(out)
                        }
                    }
                    // 备用执行副本：部分系统限制在 nativeLibraryDir 直接 execve
                    listOf(ld, engine).forEach { src ->
                        val dst = java.io.File(binDir, src.name)
                        src.inputStream().use { inp -> java.io.FileOutputStream(dst).use { out -> inp.copyTo(out) } }
                        dst.setExecutable(true, false)
                        dst.setReadable(true, false)
                    }
                    marker.writeText(abi)
                }

                val shim = java.io.File(nativeDir, "libtomur_shim.so")

                // 安卓没有 /etc/resolv.conf，glibc 的 getaddrinfo 必然返回
                // 「Temporary failure in name resolution」。把系统当前网络的 DNS
                // 写成一个 resolv.conf 交给兼容层（libtomur_shim）自带的解析器使用。
                val resolvFile = java.io.File(root, "resolv.conf")
                try {
                    val cm = getSystemService(android.net.ConnectivityManager::class.java)
                    val lp = cm?.getLinkProperties(cm.activeNetwork)
                    val sb = StringBuilder()
                    lp?.dnsServers?.forEach { addr ->
                        val h = addr.hostAddress ?: ""
                        if (h.isNotEmpty() && !h.contains(":")) sb.appendLine("nameserver $h")
                    }
                    resolvFile.writeText(sb.toString())
                    diag("系统 DNS: ${sb.toString().trim().ifEmpty { "（无，兼容层用公共 DNS 兜底）" }}")
                } catch (e: Exception) {
                    diag("读取系统 DNS 失败: ${e.message}")
                }

                fun probe(ldFile: java.io.File, engineFile: java.io.File, withShim: Boolean): Pair<Int, String> {
                    return try {
                        val pb = ProcessBuilder(
                            ldFile.absolutePath, "--library-path", glibcDir.absolutePath,
                            engineFile.absolutePath, "--version"
                        )
                        pb.redirectErrorStream(true)
                        pb.environment()["GLIBC_TUNABLES"] = "glibc.pthread.rseq=0"
                        if (withShim) pb.environment()["LD_PRELOAD"] = shim.absolutePath
                        else pb.environment().remove("LD_PRELOAD")
                        val pr = pb.start()
                        val out = pr.inputStream.bufferedReader().readText().take(600)
                        val code = pr.waitFor()
                        Pair(code, out.trim())
                    } catch (e: Exception) {
                        Pair(-99, "异常: ${CdpEngine.describe(e, null)}")
                    }
                }

                val ld2 = java.io.File(binDir, "libtomur_ld.so")
                val engine2 = java.io.File(binDir, "libtomur_obscura.so")
                var useShim = true
                var (code, out) = probe(ld, engine, true)
                diag("预检(nativeLibraryDir+兼容层) exit=$code out=$out")
                if (code != 0) {
                    val r2 = probe(ld2, engine2, true)
                    diag("预检(filesDir+兼容层) exit=${r2.first} out=${r2.second}")
                    if (r2.first == 0) { ld = ld2; engine = engine2 } else {
                        // 兼容层会接管 sigaction/signal，个别 ROM 上反而干扰 V8 自己的信号处理。
                        // 内核二进制已直接打过补丁，去掉 LD_PRELOAD 往往就能跑。
                        val r3 = probe(ld, engine, false)
                        diag("预检(nativeLibraryDir 无兼容层) exit=${r3.first} out=${r3.second}")
                        if (r3.first == 0) { useShim = false } else {
                            val r4 = probe(ld2, engine2, false)
                            diag("预检(filesDir 无兼容层) exit=${r4.first} out=${r4.second}")
                            if (r4.first == 0) { ld = ld2; engine = engine2; useShim = false }
                        }
                    }
                }

                engineStopping = true
                runCatching { engineProcess?.destroy() }
                engineStopping = false
                // 用系统分配的空闲端口，而不是写死 9223：
                // 覆盖安装/重启后旧引擎进程可能还占着 9223，新引擎绑不上就退出，
                // 而端口探测又会连到那个旧引擎上，表现为「能连上但一用就断」。
                val port = try {
                    java.net.ServerSocket(0, 1, java.net.InetAddress.getByName("127.0.0.1")).use { it.localPort }
                } catch (_: Exception) { 9223 }
                enginePort = port
                val pb = ProcessBuilder(
                    ld.absolutePath, "--library-path", glibcDir.absolutePath,
                    engine.absolutePath, "serve", "--port", port.toString(), "--host", "127.0.0.1",
                    "--allow-private-network", "--font-dir", fontDir.absolutePath
                )
                pb.redirectErrorStream(true)
                pb.environment()["OBSCURA_SCRIPT_DEADLINE_MS"] = "60000"
                pb.environment()["GLIBC_TUNABLES"] = "glibc.pthread.rseq=0"
                pb.environment()["TOMUR_RESOLV_CONF"] = resolvFile.absolutePath
                if (useShim) pb.environment()["LD_PRELOAD"] = shim.absolutePath
                else pb.environment().remove("LD_PRELOAD")
                val proc = pb.start()
                engineProcess = proc
                engineLog.setLength(0)
                executor.execute {
                    try {
                        proc.inputStream.bufferedReader().forEachLine { line ->
                            if (engineLog.length < 8000) engineLog.appendLine(line)
                            diag("engine: $line")
                        }
                    } catch (_: Exception) {}
                }
                diag("已拉起内置引擎进程 alive=${proc.isAlive} 兼容层=$useShim ld=${ld.absolutePath}")

                // 守护：引擎若被系统杀掉或自己崩溃，这里立刻记录退出码并自动重启，
                // 而不是让界面停在「连接失败: null」这种没信息量的状态。
                executor.execute {
                    val exit = runCatching { proc.waitFor() }.getOrDefault(-1)
                    diag("内置引擎进程退出 exit=$exit 主动停止=$engineStopping")
                    if (!engineStopping && !safeMode && !isFinishing) {
                        if (engineRestarts < 3) {
                            engineRestarts += 1
                            mainHandler.post {
                                setStatus("内置引擎意外退出（exit=$exit），第 $engineRestarts 次重启…", "#FFB86C")
                            }
                            Thread.sleep(900)
                            startBundledEngine()
                        } else {
                            mainHandler.post {
                                setStatus("内置引擎反复退出（exit=$exit）", "#FFB86C")
                                guideText.text = "内置 Obscura 引擎反复退出（exit=$exit）。\n\n" +
                                    "引擎输出：\n" + engineLog.toString().takeLast(700) + "\n\n" +
                                    "请打开菜单「诊断信息」并复制内容反馈；" +
                                    "也可点「引擎设置」改用电脑上的 Obscura CDP。\n" +
                                    "浏览器绝不使用 WebView 或 Chromium 渲染网页。"
                                if (current().url == "about:home") showGuide()
                            }
                        }
                    }
                }

                val deadline = System.currentTimeMillis() + 25_000
                var ready = false
                while (System.currentTimeMillis() < deadline && proc.isAlive) {
                    try {
                        java.net.Socket("127.0.0.1", port).use { ready = true }
                        if (ready) break
                    } catch (_: Exception) {}
                    Thread.sleep(200)
                }
                val httpInfo = if (ready) CdpEngine.httpProbe("127.0.0.1:$port", cdpToken) else "（端口未监听）"
                diag("引擎就绪=$ready 端口=$port HTTP预检=$httpInfo")
                mainHandler.post {
                    if (ready) {
                        if (!prefs.getBoolean("manual_cdp", false)) {
                            cdpHost = "127.0.0.1:$port"
                            prefs.edit().putString("cdp_host", cdpHost).apply()
                        }
                        setStatus("Obscura 0.3.0 本机引擎运行中（$abi）· 127.0.0.1:$port", "#81D4A0")
                        checkConnection()
                    } else {
                        val exit = runCatching { proc.exitValue() }.getOrDefault(-1)
                        diag("内置引擎未就绪 alive=${proc.isAlive} exit=$exit 输出=\n" + engineLog.toString())
                        setStatus("内置引擎启动失败 · 可切换远程 CDP", "#FFB86C")
                        guideText.text = "内置 Obscura 引擎未能启动（进程已退出或系统限制执行）。\n\n" +
                            "退出码：$exit\n引擎输出：\n" + engineLog.toString().takeLast(600) + "\n\n" +
                            "可点击「引擎设置」填写电脑上运行的 Obscura CDP 地址：\n" +
                            "obscura serve --port 9223 --host 0.0.0.0 --font-dir <中文字体目录>\n" +
                            "• 模拟器访问电脑：10.0.2.2:9223\n" +
                            "• 局域网电脑：192.168.x.x:9223\n\n" +
                            "浏览器绝不使用 WebView 或 Chromium 渲染网页。"
                        if (current().url == "about:home") showGuide()
                    }
                }
            } catch (e: Exception) {
                mainHandler.post {
                    val why = CdpEngine.describe(e, null)
                    setStatus("内置引擎异常: $why", "#FFB86C")
                    guideText.text = "内置 Obscura 引擎异常：$why\n\n" +
                        "可点击「引擎设置」改用远程 CDP 服务。绝不使用 WebView 或 Chromium。"
                    if (current().url == "about:home") showGuide()
                }
            } finally {
                engineStarting = false
            }
        }
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    private fun roundedBg(color: Int, radius: Int, stroke: Int? = null): GradientDrawable {
        return GradientDrawable().apply {
            shape = GradientDrawable.RECTANGLE
            setColor(color)
            cornerRadius = dp(radius).toFloat()
            if (stroke != null) setStroke(dp(1), stroke)
        }
    }

    private fun toolButton(text: String, hint: String, onClick: () -> Unit): TextView {
        return TextView(this).apply {
            this.text = text
            gravity = Gravity.CENTER
            textSize = 19f
            setTextColor(Color.parseColor("#FBF9F8"))
            layoutParams = LinearLayout.LayoutParams(dp(42), dp(46))
            setOnClickListener { onClick() }
            isClickable = true
            contentDescription = hint
        }
    }

    private fun loadData() {
        // 本机模式不沿用上次保存的端口：引擎每次启动都用新分配的空闲端口。
        cdpHost = if (prefs.getBoolean("manual_cdp", false)) {
            prefs.getString("cdp_host", cdpHost) ?: cdpHost
        } else {
            "127.0.0.1:$enginePort"
        }
        cdpToken = prefs.getString("cdp_token", "") ?: ""
        prefs.getString("bookmarks", null)?.let { raw ->
            try {
                val arr = JSONArray(raw)
                for (i in 0 until arr.length()) {
                    val o = arr.getJSONObject(i)
                    bookmarks.add(Bookmark(o.getString("title"), o.getString("url"), o.optLong("ts")))
                }
            } catch (_: Exception) {}
        }
        if (bookmarks.isEmpty()) {
            val now = System.currentTimeMillis()
            for ((t, u) in defaultLinks()) bookmarks.add(Bookmark(t, u, now))
        }
        prefs.getString("history", null)?.let { raw ->
            try {
                val arr = JSONArray(raw)
                for (i in 0 until arr.length()) {
                    val o = arr.getJSONObject(i)
                    history.add(HistoryItem(o.getString("title"), o.getString("url"), o.optLong("ts")))
                }
            } catch (_: Exception) {}
        }
        prefs.getString("settings", null)?.let { raw ->
            try {
                val o = JSONObject(raw)
                settings.homeUrl = o.optString("home_url", settings.homeUrl)
                settings.searchEngine = o.optString("search_engine", settings.searchEngine)
                settings.tracking = o.optString("tracking", settings.tracking)
                settings.pageZoom = o.optDouble("page_zoom", settings.pageZoom)
                settings.showBookmarksBar = o.optBoolean("show_bookmarks_bar", settings.showBookmarksBar)
                settings.showStatusBar = o.optBoolean("show_status_bar", settings.showStatusBar)
                settings.showExtraTools = o.optBoolean("show_extra_tools", settings.showExtraTools)
                settings.recordHistory = o.optBoolean("record_history", settings.recordHistory)
                settings.clearOnExit = o.optBoolean("clear_on_exit", settings.clearOnExit)
            } catch (_: Exception) {}
        }
    }

    private fun saveBookmarks() {
        val arr = JSONArray()
        bookmarks.forEach { arr.put(JSONObject().put("title", it.title).put("url", it.url).put("ts", it.ts)) }
        prefs.edit().putString("bookmarks", arr.toString()).apply()
    }

    private fun saveHistory() {
        val arr = JSONArray()
        history.take(300).forEach { arr.put(JSONObject().put("title", it.title).put("url", it.url).put("ts", it.ts)) }
        prefs.edit().putString("history", arr.toString()).apply()
    }

    private fun saveSettings() {
        val o = JSONObject()
            .put("home_url", settings.homeUrl)
            .put("search_engine", settings.searchEngine)
            .put("tracking", settings.tracking)
            .put("page_zoom", settings.pageZoom)
            .put("show_bookmarks_bar", settings.showBookmarksBar)
            .put("show_status_bar", settings.showStatusBar)
            .put("show_extra_tools", settings.showExtraTools)
            .put("record_history", settings.recordHistory)
            .put("clear_on_exit", settings.clearOnExit)
        prefs.edit().putString("settings", o.toString()).apply()
        applyUiSettings()
        tabs().forEach { it.cdp?.configure(settings.tracking, settings.pageZoom) }
    }

    private fun defaultLinks(): Array<Pair<String, String>> = arrayOf(
        "示例站点" to "https://example.com",
        "Obscura" to "https://github.com/h4ckf0r0day/obscura",
        "GitHub" to "https://github.com",
        "Wikipedia" to "https://zh.wikipedia.org",
        "Bing" to "https://www.bing.com"
    )

    @SuppressLint("SetTextI18n")
    private fun buildUi() {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#1C1B22"))
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        }

        // ---- Firefox Fenix 风格顶部地址栏 ----
        val topBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(Color.parseColor("#2B2A33"))
            setPadding(dp(6), dp(6), dp(6), dp(6))
        }
        tabCountBtn = TextView(this).apply {
            text = "1"
            gravity = Gravity.CENTER
            setTextColor(Color.parseColor("#FBF9F8"))
            textSize = 13f
            background = roundedBg(Color.parseColor("#42414D"), 8)
            layoutParams = LinearLayout.LayoutParams(dp(36), dp(36)).apply { marginEnd = dp(6) }
            setOnClickListener { showTabSwitcher() }
        }
        addressEdit = EditText(this).apply {
            hint = "搜索或输入网址"
            setHintTextColor(Color.parseColor("#9B9AA5"))
            setTextColor(Color.parseColor("#FBF9F8"))
            textSize = 14f
            isSingleLine = true
            imeOptions = android.view.inputmethod.EditorInfo.IME_ACTION_GO
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            background = roundedBg(Color.parseColor("#1C1B22"), 18)
            setPadding(dp(14), dp(6), dp(10), dp(6))
            layoutParams = LinearLayout.LayoutParams(0, dp(38), 1f).apply { marginEnd = dp(4) }
            setOnEditorActionListener { _, actionId, _ ->
                if (actionId == android.view.inputmethod.EditorInfo.IME_ACTION_GO) {
                    navigateActive(text.toString()); hideKeyboard(); true
                } else false
            }
        }
        starBtn = TextView(this).apply {
            text = "☆"
            gravity = Gravity.CENTER
            textSize = 20f
            setTextColor(Color.parseColor("#FBF9F8"))
            layoutParams = LinearLayout.LayoutParams(dp(34), dp(36))
            setOnClickListener { toggleBookmark() }
        }
        val menuBtn = TextView(this).apply {
            text = "⋮"
            gravity = Gravity.CENTER
            textSize = 22f
            setTextColor(Color.parseColor("#FBF9F8"))
            layoutParams = LinearLayout.LayoutParams(dp(34), dp(36))
            setOnClickListener { showMainMenu() }
        }
        topBar.addView(tabCountBtn)
        topBar.addView(addressEdit)
        topBar.addView(starBtn)
        topBar.addView(menuBtn)
        root.addView(topBar, LinearLayout.LayoutParams.MATCH_PARENT, dp(50))

        // ---- 横向标签条 ----
        tabBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(Color.parseColor("#232229"))
            setPadding(dp(6), dp(2), dp(6), dp(2))
        }
        val tabScroll = HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            layoutParams = LinearLayout.LayoutParams(0, dp(34), 1f)
        }
        tabStrip = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        tabScroll.addView(tabStrip)
        val addTabBtn = TextView(this).apply {
            text = "+"
            gravity = Gravity.CENTER
            textSize = 18f
            setTextColor(Color.parseColor("#A9C8FF"))
            layoutParams = LinearLayout.LayoutParams(dp(34), dp(32))
            setOnClickListener { addTab("about:home") }
        }
        tabBar.addView(tabScroll)
        tabBar.addView(addTabBtn)
        root.addView(tabBar, LinearLayout.LayoutParams.MATCH_PARENT, dp(38))

        // ---- Obscura 引擎状态条 ----
        engineBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(Color.parseColor("#24232B"))
            setPadding(dp(10), 0, dp(6), 0)
        }
        statusDot = TextView(this).apply {
            text = "●"; textSize = 11f
            setTextColor(Color.parseColor("#FFB86C"))
            layoutParams = LinearLayout.LayoutParams(dp(18), dp(26))
        }
        statusText = TextView(this).apply {
            text = "Obscura 0.3.0 · 引擎启动中"
            textSize = 11f
            setTextColor(Color.parseColor("#B3B1AD"))
            layoutParams = LinearLayout.LayoutParams(0, dp(26), 1f)
        }
        val engineToggle = Button(this).apply {
            text = "引擎设置"
            textSize = 10f
            setTextColor(Color.parseColor("#FBF9F8"))
            background = roundedBg(Color.parseColor("#42414D"), 6)
            layoutParams = LinearLayout.LayoutParams(dp(86), dp(24))
            setOnClickListener { showEngineSettings() }
        }
        engineBar.addView(statusDot)
        engineBar.addView(statusText)
        engineBar.addView(engineToggle)
        root.addView(engineBar, LinearLayout.LayoutParams.MATCH_PARENT, dp(28))

        // ---- 内容区：仅内置主页与 Obscura CDP 画面 ----
        contentFrame = FrameLayout(this).apply { setBackgroundColor(Color.parseColor("#141318")) }
        homeView = buildHomeView()
        contentFrame.addView(homeView, FrameLayout.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)

        guideView = buildConnectGuide()
        contentFrame.addView(guideView, FrameLayout.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)

        cdpScroll = ScrollView(this).apply { visibility = View.GONE }
        cdpImage = ImageView(this).apply {
            scaleType = ImageView.ScaleType.FIT_XY
            adjustViewBounds = true
        }
        cdpScroll.addView(cdpImage, FrameLayout.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        contentFrame.addView(cdpScroll, FrameLayout.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        setupCdpTouch()

        root.addView(contentFrame, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        // ---- Firefox Android 底部工具栏 ----
        bottomBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(Color.parseColor("#2B2A33"))
            setPadding(dp(2), dp(2), dp(2), dp(2))
        }
        backBtn = toolButton("←", "后退") { goBack() }
        forwardBtn = toolButton("→", "前进") { goForward() }
        reloadBtn = toolButton("↻", "刷新") { reload() }
        val homeBtn = toolButton("⌂", "主页") { goHome() }
        val bmBtn = toolButton("★", "收藏夹") { showBookmarksDialog() }
        val histBtn = toolButton("🕒", "历史记录") { showHistoryDialog() }
        val privBtn = toolButton("◌", "无痕浏览") { togglePrivate() }
        val addBtn = toolButton("＋", "新标签页") { addTab("about:home") }
        extraTools = listOf(bmBtn, histBtn, privBtn, addBtn)
        bottomBar.addView(backBtn)
        bottomBar.addView(forwardBtn)
        bottomBar.addView(reloadBtn)
        bottomBar.addView(homeBtn)
        bottomBar.addView(bmBtn)
        bottomBar.addView(histBtn)
        bottomBar.addView(privBtn)
        bottomBar.addView(addBtn)
        root.addView(bottomBar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(52)))

        setContentView(root)
        applyUiSettings()
    }

    private fun applyUiSettings() {
        val purple = privateMode
        val accentBg = if (purple) "#332A4E" else "#2B2A33"
        val barBg = if (purple) "#231C38" else "#1C1B22"
        val stripBg = if (purple) "#292142" else "#232229"
        val statBg = if (purple) "#292142" else "#24232B"
        (bottomBar.parent as? LinearLayout)?.getChildAt(0)?.setBackgroundColor(Color.parseColor(accentBg))
        bottomBar.setBackgroundColor(Color.parseColor(accentBg))
        tabBar.setBackgroundColor(Color.parseColor(stripBg))
        engineBar.setBackgroundColor(Color.parseColor(statBg))
        addressEdit.background = roundedBg(Color.parseColor(barBg), 18)
        engineBar.visibility = if (settings.showStatusBar) View.VISIBLE else View.GONE
        tabBar.visibility = if (settings.showBookmarksBar) View.VISIBLE else View.GONE
        extraTools.forEach { it.visibility = if (settings.showExtraTools || it === extraTools[3]) View.VISIBLE else View.GONE }
        starBtn.visibility = if (settings.showExtraTools) View.VISIBLE else View.GONE
        updateStar()
        updateThemeTint()
    }

    private fun updateThemeTint() {
        val purple = privateMode
        val topBar = bottomBar.parent as LinearLayout // not used for color directly
        // 顶部栏着色
        (window.decorView.findViewById<View>(android.R.id.content) as? ViewGroup)?.getChildAt(0)?.let { root ->
            if (root is LinearLayout && root.childCount > 0) {
                (root.getChildAt(0) as? LinearLayout)?.setBackgroundColor(
                    Color.parseColor(if (purple) "#332A4E" else "#2B2A33"))
            }
        }
    }

    @SuppressLint("SetTextI18n")
    private fun buildConnectGuide(): LinearLayout {
        return LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setBackgroundColor(Color.parseColor("#141318"))
            setPadding(dp(24), dp(48), dp(24), dp(24))
            visibility = View.GONE
            val icon = TextView(this@MainActivity).apply {
                text = "🏔"; textSize = 48f; gravity = Gravity.CENTER
            }
            addView(icon)
            val title = TextView(this@MainActivity).apply {
                text = "Obscura 0.3.0 本机引擎"
                textSize = 20f; setTypeface(null, Typeface.BOLD)
                setTextColor(Color.parseColor("#FFF1E6")); gravity = Gravity.CENTER
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(44)).apply { topMargin = dp(12) }
            }
            addView(title)
            guideText = TextView(this@MainActivity).apply {
                text = "托木尔浏览器内置 Obscura 0.3.0 引擎（arm64-v8a / x86_64），仅用 Obscura 渲染网页，绝不使用 Chromium 或系统 WebView。\n\n" +
                    "若本机引擎未就绪，可在电脑启动：\n" +
                    "obscura serve --port 9223 --host 0.0.0.0 --font-dir <中文字体目录>\n\n" +
                    "• 模拟器访问电脑：10.0.2.2:9223\n" +
                    "• 局域网电脑：192.168.x.x:9223\n" +
                    "• 点击「引擎设置」可切换本机/远程内核"
                textSize = 12f
                setTextColor(Color.parseColor("#B3B1AD"))
                setPadding(dp(16), dp(14), dp(16), dp(14))
                background = roundedBg(Color.parseColor("#24232B"), 10)
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                    .apply { topMargin = dp(10) }
            }
            addView(guideText)
            val retry = Button(this@MainActivity).apply {
                text = "重试连接"
                setTextColor(Color.parseColor("#FFFFFF"))
                background = roundedBg(Color.parseColor("#FF713A"), 20)
                layoutParams = LinearLayout.LayoutParams(dp(160), dp(42)).apply { topMargin = dp(20) }
                setOnClickListener {
                    val alive = runCatching { engineProcess?.isAlive == true }.getOrDefault(false)
                    val local = cdpHost.startsWith("127.0.0.1") || cdpHost.startsWith("localhost")
                    // 内核已经死了就重新拉起，光重连 WebSocket 永远连不上。
                    if (local && !alive) {
                        engineRestarts = 0
                        setStatus("正在重新启动内置 Obscura 引擎…", "#FFB86C")
                        startBundledEngine()
                    } else {
                        val url = current().url
                        if (url != "about:home") loadCdp(current(), url) else checkConnection()
                    }
                }
            }
            addView(retry)
            val cfg = Button(this@MainActivity).apply {
                text = "引擎设置"
                setTextColor(Color.parseColor("#FBF9F8"))
                background = roundedBg(Color.parseColor("#42414D"), 20)
                layoutParams = LinearLayout.LayoutParams(dp(160), dp(40)).apply { topMargin = dp(10) }
                setOnClickListener { showEngineSettings() }
            }
            addView(cfg)
        }
    }

    @SuppressLint("SetTextI18n")
    private fun buildHomeView(): LinearLayout {
        return LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setBackgroundColor(Color.parseColor("#141318"))
            setPadding(dp(20), dp(36), dp(20), dp(24))

            val emblem = TextView(this@MainActivity).apply {
                text = if (privateMode) "🕶" else "🏔"
                textSize = 50f; gravity = Gravity.CENTER
            }
            addView(emblem)
            val title = TextView(this@MainActivity).apply {
                text = if (privateMode) "无痕浏览" else "托木尔浏览器"
                textSize = 26f; setTypeface(null, Typeface.BOLD)
                setTextColor(Color.parseColor("#FFF1E6")); gravity = Gravity.CENTER
            }
            addView(title, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            val sub = TextView(this@MainActivity).apply {
                text = if (privateMode) "不保存历史记录与搜索数据 · 内置 Obscura 内核"
                    else "v${versionNameOf()} · 内置 Obscura 0.3.0 内核 · 无 WebView"
                textSize = 12f; setTextColor(Color.parseColor("#B3B1AD")); gravity = Gravity.CENTER
            }
            addView(sub, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(40)))

            homeSearch = EditText(this@MainActivity).apply {
                hint = "搜索或输入网址"
                setHintTextColor(Color.parseColor("#9B9AA5"))
                setTextColor(Color.parseColor("#FBF9F8"))
                textSize = 14f; isSingleLine = true
                background = roundedBg(Color.parseColor("#2B2A33"), 22)
                setPadding(dp(16), dp(8), dp(12), dp(8))
                imeOptions = android.view.inputmethod.EditorInfo.IME_ACTION_GO
                setOnEditorActionListener { _, actionId, _ ->
                    if (actionId == android.view.inputmethod.EditorInfo.IME_ACTION_GO) {
                        navigateActive(text.toString()); hideKeyboard(); true
                    } else false
                }
            }
            addView(homeSearch, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(44)))
            val go = Button(this@MainActivity).apply {
                text = "前往"
                setTextColor(Color.parseColor("#FBF9F8"))
                background = roundedBg(Color.parseColor("#FF713A"), 20)
                layoutParams = LinearLayout.LayoutParams(dp(120), dp(38)).apply { topMargin = dp(12) }
                setOnClickListener { navigateActive(homeSearch.text.toString()); hideKeyboard() }
            }
            addView(go)

            val shortcutsTitle = TextView(this@MainActivity).apply {
                text = "收藏夹快捷方式"
                textSize = 13f; setTextColor(Color.parseColor("#FBF9F8")); setTypeface(null, Typeface.BOLD)
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(32)).apply { topMargin = dp(20) }
            }
            addView(shortcutsTitle)
            val row = LinearLayout(this@MainActivity).apply { orientation = LinearLayout.VERTICAL }
            bookmarks.take(8).forEach { b ->
                val btn = TextView(this@MainActivity).apply {
                    text = "${b.title}   ${b.url.trimStart('h','t','t','p','s',':','/','/')}"
                    textSize = 12f; setTextColor(Color.parseColor("#FBF9F8"))
                    background = roundedBg(Color.parseColor("#24232B"), 10)
                    setPadding(dp(14), dp(12), dp(10), dp(12))
                    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(42)).apply { bottomMargin = dp(6) }
                    setOnClickListener { navigateActive(b.url) }
                }
                row.addView(btn)
            }
            addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

            if (!privateMode && history.isNotEmpty()) {
                val recentTitle = TextView(this@MainActivity).apply {
                    text = "最近访问"
                    textSize = 13f; setTextColor(Color.parseColor("#FBF9F8")); setTypeface(null, Typeface.BOLD)
                    layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(32)).apply { topMargin = dp(14) }
                }
                addView(recentTitle)
                val recentRow = LinearLayout(this@MainActivity).apply { orientation = LinearLayout.VERTICAL }
                history.take(4).forEach { h ->
                    val btn = TextView(this@MainActivity).apply {
                        text = "🕒 ${prettyTitle(h.title, h.url)}"
                        textSize = 11.5f; setTextColor(Color.parseColor("#B3B1AD"))
                        background = roundedBg(Color.parseColor("#24232B"), 8)
                        setPadding(dp(12), dp(10), dp(10), dp(10))
                        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(38)).apply { bottomMargin = dp(5) }
                        setOnClickListener { navigateActive(h.url) }
                    }
                    recentRow.addView(btn)
                }
                addView(recentRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }

            val info = TextView(this@MainActivity).apply {
                text = "内核来源：github.com/h4ckf0r0day/obscura (Apache-2.0)\n" +
                    "仅通过 CDP 使用 Obscura 渲染，不含 Chromium / WebView。"
                textSize = 10f; setTextColor(Color.parseColor("#8E8D99")); gravity = Gravity.CENTER
                layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                    .apply { topMargin = dp(16) }
            }
            addView(info)
        }
    }

    private fun tabs(): MutableList<BrowserTab> = if (privateMode) privateTabs else normalTabs
    private fun activeIdx(): Int = if (privateMode) privateActiveIndex else activeIndex
    private fun setActiveIdx(i: Int) {
        if (privateMode) privateActiveIndex = i else activeIndex = i
    }
    /** 当前标签页；列表为空或索引越界时自动补一个标签页并纠正索引，避免启动阶段崩溃。 */
    private fun current(): BrowserTab {
        val list = tabs()
        if (list.isEmpty()) {
            val t = BrowserTab()
            list.add(t)
            setActiveIdx(0)
            return t
        }
        val i = activeIdx().coerceIn(0, list.size - 1)
        if (i != activeIdx()) setActiveIdx(i)
        return list[i]
    }

    private fun prettyTitle(title: String, url: String): String {
        val t = title.trim()
        return if (t.isEmpty() || t == "加载中…" || t == "托木尔浏览器" || t == "about:home") {
            url.removePrefix("https://").removePrefix("http://")
        } else t
    }

    private fun fmtAgo(ts: Long): String {
        val diff = (System.currentTimeMillis() - ts) / 1000
        return when {
            diff < 60 -> "刚刚"
            diff < 3600 -> "${diff / 60} 分钟前"
            diff < 86400 -> "${diff / 3600} 小时前"
            diff < 172800 -> "昨天"
            else -> "${diff / 86400} 天前"
        }
    }

    @SuppressLint("SetTextI18n")
    private fun rebuildTabStrip() {
        tabStrip.removeAllViews()
        tabs().forEachIndexed { idx, tab ->
            val active = idx == activeIdx()
            val chip = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = roundedBg(
                    Color.parseColor(if (active) (if (privateMode) "#6B46C1" else "#42414D") else "#2B2A33"), 7)
                layoutParams = LinearLayout.LayoutParams(dp(132), dp(28)).apply { marginEnd = dp(5) }
                setOnClickListener { switchTab(idx) }
            }
            val label = TextView(this).apply {
                val t = tab.title
                text = if (t.length > 10) t.take(9) + "…" else t
                textSize = 11f
                setTextColor(Color.parseColor(if (active) "#FBF9F8" else "#B3B1AD"))
                layoutParams = LinearLayout.LayoutParams(0, dp(26), 1f).apply { marginStart = dp(8) }
            }
            val close = TextView(this).apply {
                text = "×"; textSize = 14f; gravity = Gravity.CENTER
                setTextColor(Color.parseColor("#B3B1AD"))
                layoutParams = LinearLayout.LayoutParams(dp(22), dp(26))
                setOnClickListener { closeTab(idx) }
            }
            chip.addView(label); chip.addView(close); tabStrip.addView(chip)
        }
        tabCountBtn.text = tabs().size.toString()
    }

    private fun addTab(url: String) {
        val tab = BrowserTab()
        tabs().add(tab)
        setActiveIdx(tabs().size - 1)
        switchTab(activeIdx())
        if (url != "about:home") navigateActive(url) else rebuildTabStrip()
    }

    private fun closeTab(idx: Int) {
        if (tabs().size <= 1) {
            if (privateMode) togglePrivate() else addTab("about:home")
            return
        }
        val tab = tabs()[idx]
        tab.cdp?.close()
        tabs().removeAt(idx)
        val last = tabs().size - 1
        if (activeIdx() > last) setActiveIdx(last)
        switchTab(activeIdx())
    }

    private fun switchTab(idx: Int) {
        setActiveIdx(idx)
        val tab = current()
        contentFrame.removeAllViews()
        if (tab.url == "about:home") {
            showHome()
        } else {
            addressEdit.setText(tab.url)
            showCdpView()
            if (tab.bitmap != null) cdpImage.setImageBitmap(tab.bitmap)
        }
        updateNavButtons()
        updateStar()
        rebuildTabStrip()
    }

    private fun fillParams(): FrameLayout.LayoutParams = FrameLayout.LayoutParams(
        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)

    private fun showHome() {
        addressEdit.setText("")
        contentFrame.removeAllViews()
        homeView.visibility = View.VISIBLE
        contentFrame.addView(homeView, fillParams())
    }

    private fun showCdpView() {
        contentFrame.removeAllViews()
        cdpScroll.visibility = View.VISIBLE
        contentFrame.addView(cdpScroll, fillParams())
    }

    private fun showGuide() {
        addressEdit.setText("")
        contentFrame.removeAllViews()
        guideView.visibility = View.VISIBLE
        contentFrame.addView(guideView, fillParams())
    }

    @SuppressLint("SetTextI18n")
    private fun updateNavButtons() {
        val tab = current()
        backBtn.alpha = if (tab.index > 0) 1f else 0.35f
        forwardBtn.alpha = if (tab.index < tab.history.size - 1) 1f else 0.35f
    }

    private fun normalizeUrl(raw: String): String {
        val s = raw.trim()
        if (s.isEmpty()) return "about:home"
        if (s.startsWith("http://") || s.startsWith("https://") || s.startsWith("about:")) return s
        return if (s.contains('.') && !s.contains(' ')) {
            "https://$s"
        } else {
            val q = URLEncoder.encode(s, "UTF-8").replace("+", "%20")
            when (settings.searchEngine) {
                "baidu" -> "https://www.baidu.com/s?wd=$q"
                "google" -> "https://www.google.com/search?q=$q"
                "duckduckgo" -> "https://duckduckgo.com/?q=$q"
                else -> "https://www.bing.com/search?q=$q"
            }
        }
    }

    private fun recordHistory(title: String, url: String) {
        if (privateMode || !settings.recordHistory || url.startsWith("about:") || url.isEmpty()) return
        val now = System.currentTimeMillis()
        val pos = history.indexOfFirst { it.url == url }
        val pretty = prettyTitle(title, url)
        if (pos >= 0) {
            val old = history.removeAt(pos)
            history.add(0, HistoryItem(if (title == "加载中…") old.title else pretty, url, now))
        } else {
            history.add(0, HistoryItem(pretty, url, now))
        }
        if (history.size > 300) history = history.take(300).toMutableList()
        saveHistory()
    }

    private fun updateHistoryTitle(url: String, title: String) {
        if (privateMode || title.isEmpty() || title == "加载中…") return
        val item = history.find { it.url == url } ?: return
        val pretty = prettyTitle(title, url)
        if (item.title != pretty) { item.title = pretty; saveHistory() }
    }

    private fun isBookmarked(url: String): Boolean = bookmarks.any { it.url == url }

    private fun updateStar() {
        val url = current().url
        val marked = isBookmarked(url)
        starBtn.text = if (marked) "★" else "☆"
        starBtn.setTextColor(Color.parseColor(if (marked) "#FFD24A" else "#FBF9F8"))
    }

    private fun toggleBookmark() {
        val url = current().url
        if (url.startsWith("about:") || url.isEmpty()) {
            Toast.makeText(this, "当前页面无法收藏", Toast.LENGTH_SHORT).show(); return
        }
        if (isBookmarked(url)) {
            bookmarks.removeAll { it.url == url }
            Toast.makeText(this, "已取消收藏", Toast.LENGTH_SHORT).show()
        } else {
            bookmarks.add(0, Bookmark(prettyTitle(current().title, url), url, System.currentTimeMillis()))
            Toast.makeText(this, "已加入收藏夹", Toast.LENGTH_SHORT).show()
        }
        saveBookmarks()
        updateStar()
    }

    @SuppressLint("SetTextI18n")
    private fun goHome() {
        val url = normalizeUrl(settings.homeUrl)
        if (url == "about:home") {
            current().url = "about:home"; current().title = if (privateMode) "无痕浏览" else "托木尔浏览器"
            switchTab(activeIdx())
        } else navigateActive(url)
    }

    @SuppressLint("SetTextI18n")
    private fun togglePrivate() {
        if (privateMode) {
            privateTabs.forEach { it.cdp?.close() }
            privateTabs.clear()
            privateActiveIndex = 0
            privateMode = false
            switchTab(activeIndex.coerceAtMost(normalTabs.size - 1))
            setStatus("已退出无痕浏览 · 已清除无痕会话", "#81D4A0")
        } else {
            privateMode = true
            privateTabs.add(BrowserTab())
            privateActiveIndex = 0
            switchTab(0)
            setStatus("无痕浏览 · 不保存历史与搜索记录", "#B388FF")
        }
        applyUiSettings()
        buildHomeView()
        if (current().url == "about:home") showHome()
    }

    @SuppressLint("SetTextI18n")
    private fun navigateActive(raw: String) {
        val url = normalizeUrl(raw)
        val tab = current()
        if (url == "about:home") { goHome(); return }
        if (tab.index < tab.history.size - 1) tab.history.subList(tab.index + 1, tab.history.size).clear()
        tab.history.add(url); tab.index = tab.history.size - 1
        tab.url = url; tab.title = "加载中…"
        addressEdit.setText(url)
        recordHistory("加载中…", url)
        updateNavButtons(); updateStar(); rebuildTabStrip()
        showCdpView()
        loadCdp(tab, url)
    }

    private fun checkConnection() {
        setStatus("Obscura 0.3.0 · 正在检测 $cdpHost …", "#FFB86C")
        executor.execute {
            // 先做 HTTP 预检：能拿到 /json/version 就说明内核活着，
            // 后面 WebSocket 再失败也能立刻区分是「内核没了」还是「WS 升级出问题」。
            lastHttpProbe = CdpEngine.httpProbe(cdpHost, cdpToken)
            diag("CDP 预检 $cdpHost → $lastHttpProbe")
            try {
                val probe = CdpEngine(cdpHost, cdpToken, { _, _, _ -> }, {})
                probe.connect(true)
                probe.close()
                lastCdpError = ""
                engineRestarts = 0
                mainHandler.post {
                    cdpAvailable = true
                    setStatus("Obscura 引擎已就绪 · $cdpHost", "#81D4A0")
                }
            } catch (e: Exception) {
                val why = CdpEngine.describe(e, null)
                lastCdpError = why
                val alive = runCatching { engineProcess?.isAlive == true }.getOrDefault(false)
                val exit = runCatching { engineProcess?.exitValue() }.getOrNull()
                diag("CDP 连接失败: $why · 引擎存活=$alive exit=$exit · HTTP=$lastHttpProbe")
                mainHandler.post {
                    cdpAvailable = false
                    setStatus("Obscura 引擎未连接 · $why", "#FFB86C")
                    guideText.text = "无法连接本机 Obscura 内核。\n\n" +
                        "原因：$why\n" +
                        "HTTP 预检：$lastHttpProbe\n" +
                        "引擎进程：${if (alive) "运行中" else "已退出（exit=$exit）"}\n\n" +
                        "内核输出：\n" + engineLog.toString().takeLast(500) + "\n\n" +
                        "请点菜单「诊断信息」→「复制诊断」把内容发回来，可据此精确定位。\n" +
                        "也可点「引擎设置」改用电脑上的 Obscura CDP。绝不使用 WebView 或 Chromium。"
                    if (current().url == "about:home") showGuide()
                }
            }
        }
    }

    @SuppressLint("SetTextI18n")
    private fun loadCdp(tab: BrowserTab, url: String) {
        setStatus("Obscura 正在通过 CDP 渲染…", "#FFB86C")
        executor.execute {
            try {
                val engine = tab.cdp ?: CdpEngine(cdpHost, cdpToken,
                    onPage = { title, pageUrl, bitmap ->
                        mainHandler.post {
                            if (tabs().contains(tab) && current() === tab) {
                                tab.title = title
                                tab.url = pageUrl
                                tab.bitmap = bitmap
                                if (bitmap != null) {
                                    tab.cssWidth = bitmap.width
                                    tab.cssHeight = bitmap.height
                                    cdpImage.setImageBitmap(bitmap)
                                    val vw = if (contentFrame.width > 0) contentFrame.width
                                        else resources.displayMetrics.widthPixels
                                    val h = (bitmap.height.toFloat() * vw / bitmap.width.toFloat()).toInt()
                                    cdpImage.layoutParams = FrameLayout.LayoutParams(
                                        ViewGroup.LayoutParams.MATCH_PARENT, h.coerceAtLeast(1))
                                    showCdpView()
                                }
                                addressEdit.setText(pageUrl)
                                recordHistory(title, pageUrl)
                                updateHistoryTitle(pageUrl, title)
                                updateStar()
                                rebuildTabStrip()
                            }
                        }
                    },
                    onStatus = { s -> mainHandler.post { setStatus(s, "#81D4A0") } }
                ).also { tab.cdp = it; it.connect(); it.configure(settings.tracking, settings.pageZoom) }
                val w = contentFrame.width.coerceAtLeast(360)
                val h = contentFrame.height.coerceAtLeast(640)
                engine.navigate(url, w, h)
                mainHandler.post {
                    cdpAvailable = true
                    setStatus("Obscura 0.3.0 · $cdpHost", "#81D4A0")
                }
            } catch (e: Exception) {
                val why = CdpEngine.describe(e, null)
                lastCdpError = why
                diag("页面渲染失败: $why")
                mainHandler.post {
                    cdpAvailable = false
                    tab.cdp?.close(); tab.cdp = null
                    setStatus("需要 Obscura 引擎 · $why", "#FFB86C")
                    showGuide()
                }
            }
        }
    }

    private fun goBack() {
        val tab = current()
        if (tab.index <= 0) return
        tab.index--
        tab.url = tab.history[tab.index]
        addressEdit.setText(tab.url)
        updateNavButtons(); updateStar()
        executor.execute { runCatching { tab.cdp?.goBack(contentFrame.width, contentFrame.height) } }
    }

    private fun goForward() {
        val tab = current()
        if (tab.index >= tab.history.size - 1) return
        tab.index++
        tab.url = tab.history[tab.index]
        addressEdit.setText(tab.url)
        updateNavButtons(); updateStar()
        executor.execute { runCatching { tab.cdp?.goForward(contentFrame.width, contentFrame.height) } }
    }

    private fun reload() {
        val tab = current()
        if (tab.url == "about:home") return
        executor.execute { runCatching { tab.cdp?.reload(contentFrame.width, contentFrame.height) } }
    }

    private fun setupCdpTouch() {
        var lastX = 0f; var lastY = 0f
        cdpImage.setOnTouchListener { v, ev ->
            val engine = current().cdp ?: return@setOnTouchListener false
            val scale = if (v.width > 0) current().cssWidth.toFloat() / v.width else 1f
            val loc = IntArray(2)
            v.getLocationOnScreen(loc)
            val x = ((ev.rawX - loc[0]) * scale).toDouble()
            val y = ((ev.rawY - loc[1]) * scale).toDouble()
            when (ev.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    lastX = ev.rawX; lastY = ev.rawY
                    executor.execute { runCatching { engine.dispatchMouse("mousePressed", x, y) } }
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dy = ev.rawY - lastY
                    lastX = ev.rawX; lastY = ev.rawY
                    executor.execute {
                        runCatching {
                            if (kotlin.math.abs(dy) > 6) engine.dispatchMouse("mouseWheel", x, y, "none", 0, 0.0, -dy.toDouble() * scale)
                            else engine.dispatchMouse("mouseMoved", x, y)
                        }
                    }
                    false
                }
                MotionEvent.ACTION_UP -> {
                    executor.execute {
                        runCatching {
                            engine.dispatchMouse("mouseReleased", x, y)
                            Thread.sleep(600)
                            engine.refresh()
                        }
                    }
                    true
                }
                else -> false
            }
        }
    }

    @SuppressLint("SetTextI18n")
    private fun setStatus(msg: String, color: String) {
        statusText.text = msg
        statusDot.setTextColor(Color.parseColor(color))
    }

    private fun hideKeyboard() {
        try {
            val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as android.view.inputmethod.InputMethodManager
            imm.hideSoftInputFromWindow(addressEdit.windowToken, 0)
        } catch (_: Exception) {}
    }

    private fun showTabSwitcher() {
        val names = tabs().mapIndexed { i, t -> "${i + 1}. ${t.title}" }.toTypedArray()
        AlertDialog.Builder(this)
            .setTitle(if (privateMode) "无痕标签页 (${tabs().size})" else "标签页 (${tabs().size})")
            .setItems(names) { _, which -> switchTab(which) }
            .setPositiveButton("新建标签页") { _, _ -> addTab("about:home") }
            .show()
    }

    private fun showEngineSettings() {
        val view = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(12), dp(20), dp(4))
        }
        val hintView = TextView(this).apply {
            text = "已内置 Obscura 0.3.0 引擎（arm64-v8a / x86_64），默认在本机 127.0.0.1 自动分配端口直接渲染，绝不使用 WebView / Chromium。\n\n" +
                "如需改用外部内核，在电脑运行（局域网暴露必须带 token）：\n" +
                "export OBSCURA_CDP_TOKEN=$(openssl rand -hex 32)\n" +
                "obscura serve --port 9223 --host 0.0.0.0 --font-dir <中文字体目录>\n" +
                "• 模拟器访问电脑：10.0.2.2:9223\n" +
                "• 局域网电脑：192.168.x.x:9223"
            textSize = 11f
            setTextColor(Color.parseColor("#B3B1AD"))
        }
        val hostEdit = EditText(this).apply {
            setText(cdpHost)
            setTextColor(Color.parseColor("#FBF9F8"))
            hint = "host:port"
            inputType = InputType.TYPE_CLASS_TEXT
        }
        val tokenEdit = EditText(this).apply {
            setText(cdpToken)
            setTextColor(Color.parseColor("#FBF9F8"))
            hint = "OBSCURA_CDP_TOKEN（远程内核必填，可留空）"
            inputType = InputType.TYPE_CLASS_TEXT
        }
        view.addView(hintView)
        view.addView(hostEdit)
        view.addView(tokenEdit)
        AlertDialog.Builder(this)
            .setTitle("Obscura 引擎设置")
            .setView(view)
            .setNeutralButton("使用本机内置引擎") { _, _ ->
                cdpHost = "127.0.0.1:$enginePort"
                prefs.edit().putString("cdp_host", cdpHost).putBoolean("manual_cdp", false).apply()
                startBundledEngine()
            }
            .setPositiveButton("保存并重连") { _, _ ->
                cdpHost = hostEdit.text.toString().trim().ifEmpty { "127.0.0.1:9223" }
                cdpToken = tokenEdit.text.toString().trim()
                prefs.edit().putString("cdp_host", cdpHost).putString("cdp_token", cdpToken)
                    .putBoolean("manual_cdp", true).apply()
                cdpAvailable = false
                tabs().forEach { it.cdp?.close(); it.cdp = null }
                setStatus("Obscura 0.3.0 · 准备连接 $cdpHost", "#FFB86C")
                if (current().url != "about:home") loadCdp(current(), current().url) else checkConnection()
            }
            .setNegativeButton("取消", null)
            .show()
    }

    private fun showBookmarksDialog() {
        if (bookmarks.isEmpty()) {
            AlertDialog.Builder(this).setTitle("收藏夹")
                .setMessage("暂无收藏，可在浏览网页时点击顶部 ☆ 添加。")
                .setPositiveButton("知道了", null).show()
            return
        }
        val labels = bookmarks.map { "${it.title}  ·  ${it.url.trimStart('h','t','t','p','s',':','/','/')}" }.toTypedArray()
        AlertDialog.Builder(this).setTitle("收藏夹 (${bookmarks.size})")
            .setItems(labels) { _, which -> navigateActive(bookmarks[which].url) }
            .setNeutralButton("删除收藏") { _, _ ->
                val delLabels = bookmarks.map { it.title }.toTypedArray()
                AlertDialog.Builder(this).setTitle("选择要删除的收藏")
                    .setItems(delLabels) { _, w ->
                        bookmarks.removeAt(w); saveBookmarks(); updateStar()
                        Toast.makeText(this, "已删除收藏", Toast.LENGTH_SHORT).show()
                    }.show()
            }
            .setPositiveButton("+ 收藏当前页") { _, _ -> toggleBookmark() }
            .show()
    }

    private fun showHistoryDialog() {
        if (privateMode) {
            Toast.makeText(this, "无痕模式下不保存历史记录", Toast.LENGTH_SHORT).show()
            return
        }
        if (history.isEmpty()) {
            AlertDialog.Builder(this).setTitle("历史记录")
                .setMessage("暂无浏览历史")
                .setPositiveButton("知道了", null).show()
            return
        }
        val labels = history.take(60).map { "${fmtAgo(it.ts)} · ${prettyTitle(it.title, it.url)}" }.toTypedArray()
        AlertDialog.Builder(this).setTitle("历史记录 (${history.size})")
            .setItems(labels) { _, which -> navigateActive(history[which].url) }
            .setNeutralButton("清空历史") { _, _ ->
                history.clear(); saveHistory()
                Toast.makeText(this, "历史记录已清空", Toast.LENGTH_SHORT).show()
            }
            .setPositiveButton("关闭", null).show()
    }

    private fun inputDialog(title: String, currentValue: String, onOk: (String) -> Unit) {
        val edit = EditText(this).apply {
            setText(currentValue)
            setTextColor(Color.parseColor("#FBF9F8"))
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
        }
        AlertDialog.Builder(this).setTitle(title).setView(edit)
            .setPositiveButton("保存") { _, _ -> onOk(edit.text.toString().trim()) }
            .setNegativeButton("取消", null).show()
    }

    @SuppressLint("SetTextI18n")
    private fun showSettingsDialog() {
        val categories = arrayOf(
            "主页与启动",
            "搜索引擎（当前：${when (settings.searchEngine) { "baidu" -> "百度"; "google" -> "Google"; "duckduckgo" -> "DuckDuckGo"; else -> "Bing" }}）",
            "隐私与安全",
            "外观与栏位",
            "Obscura 引擎设置",
            "关于 托木尔浏览器"
        )
        AlertDialog.Builder(this).setTitle("设置 · 托木尔浏览器")
            .setItems(categories) { _, which ->
                when (which) {
                    0 -> {
                        val opts = arrayOf("自定义主页地址（当前：${settings.homeUrl}）", "使用内置新标签页为主页")
                        AlertDialog.Builder(this).setTitle("主页与启动").setItems(opts) { _, o ->
                            if (o == 0) inputDialog("主页地址", settings.homeUrl) { v ->
                                settings.homeUrl = v.ifEmpty { "about:home" }
                                saveSettings(); Toast.makeText(this, "主页已保存", Toast.LENGTH_SHORT).show()
                            } else {
                                settings.homeUrl = "about:home"; saveSettings()
                                Toast.makeText(this, "已恢复内置主页", Toast.LENGTH_SHORT).show()
                            }
                        }.show()
                    }
                    1 -> {
                        val engines = arrayOf("Bing（必应）", "百度", "Google", "DuckDuckGo")
                        val keys = arrayOf("bing", "baidu", "google", "duckduckgo")
                        AlertDialog.Builder(this).setTitle("默认搜索引擎")
                            .setSingleChoiceItems(engines, keys.indexOf(settings.searchEngine)) { d, i ->
                                settings.searchEngine = keys[i]; saveSettings(); d.dismiss()
                                Toast.makeText(this, "默认搜索引擎：${engines[i]}", Toast.LENGTH_SHORT).show()
                            }.show()
                    }
                    2 -> {
                        val opts = arrayOf(
                            "增强型跟踪保护（当前：${when (settings.tracking) { "off" -> "关闭"; "strict" -> "严格"; else -> "标准" }}）",
                            if (settings.recordHistory) "记录浏览历史：开" else "记录浏览历史：关",
                            if (privateMode) "退出无痕浏览" else "开启无痕浏览",
                            "清除浏览数据"
                        )
                        AlertDialog.Builder(this).setTitle("隐私与安全").setItems(opts) { _, o ->
                            when (o) {
                                0 -> {
                                    val levels = arrayOf("标准", "严格", "关闭")
                                    val keys = arrayOf("standard", "strict", "off")
                                    AlertDialog.Builder(this).setTitle("增强型跟踪保护")
                                        .setSingleChoiceItems(levels, keys.indexOf(settings.tracking)) { d, i ->
                                            settings.tracking = keys[i]; saveSettings(); d.dismiss()
                                        }.show()
                                }
                                1 -> { settings.recordHistory = !settings.recordHistory; saveSettings() }
                                2 -> togglePrivate()
                                3 -> {
                                    history.clear(); saveHistory()
                                    Toast.makeText(this, "浏览历史已清空", Toast.LENGTH_SHORT).show()
                                }
                            }
                        }.show()
                    }
                    3 -> {
                        val zooms = arrayOf("75%", "100%", "125%", "150%")
                        val vals = doubleArrayOf(0.75, 1.0, 1.25, 1.5)
                        val opts = arrayOf(
                            if (settings.showBookmarksBar) "显示标签/收藏栏：开" else "显示标签/收藏栏：关",
                            if (settings.showStatusBar) "显示引擎状态栏：开" else "显示引擎状态栏：关",
                            if (settings.showExtraTools) "显示收藏/历史/无痕按钮：开" else "显示收藏/历史/无痕按钮：关",
                            "页面缩放（当前：${(settings.pageZoom * 100).toInt()}%）",
                            "恢复默认设置"
                        )
                        AlertDialog.Builder(this).setTitle("外观与栏位").setItems(opts) { _, o ->
                            when (o) {
                                0 -> { settings.showBookmarksBar = !settings.showBookmarksBar; saveSettings() }
                                1 -> { settings.showStatusBar = !settings.showStatusBar; saveSettings() }
                                2 -> { settings.showExtraTools = !settings.showExtraTools; saveSettings() }
                                3 -> AlertDialog.Builder(this).setTitle("页面缩放")
                                    .setSingleChoiceItems(zooms, vals.indexOfFirst { kotlin.math.abs(it - settings.pageZoom) < 0.01 }) { d, i ->
                                        settings.pageZoom = vals[i]; saveSettings(); d.dismiss()
                                    }.show()
                                4 -> {
                                    val def = Settings()
                                    settings.homeUrl = def.homeUrl; settings.searchEngine = def.searchEngine
                                    settings.tracking = def.tracking; settings.pageZoom = def.pageZoom
                                    settings.showBookmarksBar = def.showBookmarksBar
                                    settings.showStatusBar = def.showStatusBar
                                    settings.showExtraTools = def.showExtraTools
                                    settings.recordHistory = def.recordHistory
                                    saveSettings()
                                }
                            }
                        }.show()
                    }
                    4 -> showEngineSettings()
                    5 -> showAboutDialog()
                }
            }.show()
    }

    /** 关于对话框：顶部为电磁波标志（波长 10 m → 0.1 m），下方为版本与内核信息。 */
    @SuppressLint("SetTextI18n")
    private fun showAboutDialog() {
        val scroll = ScrollView(this)
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(8), dp(20), dp(8))
        }
        val wave = EmWaveView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            )
        }
        val info = TextView(this).apply {
            text = "托木尔浏览器 ${versionNameOf()}\n" +
                "取名自新疆天山最高峰 · 托木尔峰\n" +
                "仿 Firefox 用户窗口界面\n" +
                "内核：内置 Obscura v0.3.0 ARM64 (Apache-2.0, Rust + V8)\n" +
                "绝不使用 WebView / Chromium / 系统网页组件\n" +
                "源码：github.com/h4ckf0r0day/obscura"
            textSize = 13f
            setTextColor(Color.parseColor("#FBF9F8"))
            setLineSpacing(dp(4).toFloat(), 1f)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { topMargin = dp(12) }
        }
        col.addView(wave)
        col.addView(info)
        scroll.addView(col)
        AlertDialog.Builder(this)
            .setTitle("关于 托木尔浏览器")
            .setView(scroll)
            .setPositiveButton("关闭", null)
            .show()
    }

    private fun showExtractMenu() {
        val engine = current().cdp ?: run {
            Toast.makeText(this, "请先连接 Obscura 引擎", Toast.LENGTH_SHORT).show(); return
        }
        AlertDialog.Builder(this).setTitle("Obscura 页面抓取")
            .setItems(arrayOf("纯文本 (text)", "链接 (links)", "HTML")) { _, which ->
                val mode = arrayOf("text", "links", "html")[which]
                executor.execute {
                    try {
                        val result = engine.extract(mode)
                        mainHandler.post { showExtractResult(mode, result) }
                    } catch (e: Exception) {
                        mainHandler.post { showExtractResult(mode, "抓取失败: ${e.message}") }
                    }
                }
            }.show()
    }

    private fun showExtractResult(mode: String, text: String) {
        val tv = TextView(this).apply {
            this.text = text.take(20000)
            textSize = 11f
            setTextColor(Color.parseColor("#FBF9F8"))
            setPadding(dp(14), dp(10), dp(14), dp(10))
        }
        val scroll = ScrollView(this).apply { addView(tv) }
        AlertDialog.Builder(this).setTitle("抓取结果 · $mode").setView(scroll)
            .setPositiveButton("复制") { _, _ ->
                val cm = getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                cm.setPrimaryClip(android.content.ClipData.newPlainText("托木尔浏览器", text))
                Toast.makeText(this, "已复制", Toast.LENGTH_SHORT).show()
            }
            .setNegativeButton("关闭", null).show()
    }

    private fun showMainMenu() {
        val items = arrayOf(
            "＋ 新建标签页", "⌂ 返回主页", "↻ 重新加载", "★ 收藏当前页",
            "★ 收藏夹", "🕒 历史记录", if (privateMode) "◉ 退出无痕浏览" else "◌ 无痕浏览",
            "⤓ Obscura 页面抓取", "⚙ 设置", "⚙ Obscura 引擎设置", "ℹ 诊断信息", "ℹ 关于 托木尔浏览器"
        )
        AlertDialog.Builder(this).setTitle("托木尔浏览器 菜单").setItems(items) { _, which ->
            when (which) {
                0 -> addTab("about:home")
                1 -> goHome()
                2 -> reload()
                3 -> toggleBookmark()
                4 -> showBookmarksDialog()
                5 -> showHistoryDialog()
                6 -> togglePrivate()
                7 -> showExtractMenu()
                8 -> showSettingsDialog()
                9 -> showEngineSettings()
                10 -> AlertDialog.Builder(this).setTitle("诊断信息")
                    .setMessage(diagnosticsText())
                    .setPositiveButton("复制诊断") { _, _ ->
                        runCatching {
                            val cm = getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                            cm.setPrimaryClip(android.content.ClipData.newPlainText("tomur-diag", diagnosticsText()))
                            Toast.makeText(this, "诊断信息已复制，可直接粘贴反馈", Toast.LENGTH_LONG).show()
                        }
                    }
                    .setNegativeButton("关闭", null).show()
                11 -> showAboutDialog()
            }
        }.show()
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        intent?.data?.let { navigateActive(it.toString()) }
    }

    override fun onDestroy() {
        engineStopping = true
        runCatching { engineProcess?.destroy() }
        if (settings.clearOnExit) { history.clear(); saveHistory() }
        normalTabs.forEach { it.cdp?.close() }
        privateTabs.forEach { it.cdp?.close() }
        executor.shutdownNow()
        super.onDestroy()
    }
}
