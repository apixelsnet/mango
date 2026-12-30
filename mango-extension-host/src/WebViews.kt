// A web view a person uses: a site's page, opened in the browser the runtime brings along,
// shown as pictures and steered with a mouse and keys that come over HTTP.
//
// It is for what a source cannot do by itself: pass a check, or sign in. The page has a
// profile of its own that is gone when it closes. What a source is to keep of it, the
// cookies of its site, is handed over by the core (Checks.kt), which may have opened the
// page in another host than the one the source runs in.
//
// Nothing here runs, and no browser is started, until the first web view is opened.

package mango.host

import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import org.cef.CefApp
import org.cef.CefBrowserSettings
import org.cef.CefClient
import org.cef.browser.CefBrowser
import org.cef.browser.CefFrame
import org.cef.browser.CefRendering
import org.cef.browser.CefRequestContext
import org.cef.callback.CefAuthCallback
import org.cef.callback.CefCommandLine
import org.cef.callback.CefContextMenuParams
import org.cef.callback.CefFileDialogCallback
import org.cef.callback.CefJSDialogCallback
import org.cef.callback.CefMenuModel
import org.cef.handler.CefAppHandlerAdapter
import org.cef.handler.CefContextMenuHandlerAdapter
import org.cef.handler.CefDialogHandler
import org.cef.handler.CefDisplayHandlerAdapter
import org.cef.handler.CefJSDialogHandler
import org.cef.handler.CefJSDialogHandlerAdapter
import org.cef.handler.CefLifeSpanHandlerAdapter
import org.cef.handler.CefLoadHandler
import org.cef.handler.CefLoadHandlerAdapter
import org.cef.handler.CefRenderHandlerAdapter
import org.cef.handler.CefRequestHandler
import org.cef.handler.CefRequestHandlerAdapter
import org.cef.handler.CefScreenInfo
import org.cef.misc.BoolRef
import org.cef.network.CefRequest
import uy.kohesive.injekt.Injekt
import uy.kohesive.injekt.api.get
import xyz.nulldev.androidcompat.webkit.CefHelper
import xyz.nulldev.androidcompat.webkit.dispose
import java.awt.Point
import java.awt.Rectangle
import java.awt.event.InputEvent
import java.awt.event.KeyEvent
import java.awt.event.MouseEvent
import java.awt.event.MouseWheelEvent
import java.awt.image.BufferedImage
import java.awt.image.DataBufferInt
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.SecureRandom
import java.util.Vector
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.locks.ReentrantLock
import javax.imageio.IIOImage
import javax.imageio.ImageIO
import javax.imageio.ImageWriteParam
import javax.imageio.stream.MemoryCacheImageOutputStream
import javax.swing.JPanel
import kotlin.concurrent.thread
import kotlin.concurrent.withLock

/** Long enough to download the browser on a slow line. */
private const val START_MINUTES = 20L

/** A web view nobody looked at for this long is closed. */
private const val LEFT_MS = 120_000L

/** How long a call waits for something new to show. */
private const val POLL_MS = 20_000L

/** Enough to follow what one types; a video is not what this is for. */
private const val FRAMES_PER_SECOND = 15
private const val QUALITY = 0.72f

/** How many changed areas are remembered: one who looked before them gets the whole picture. */
private const val AREAS = 48

/**
 * What the page is, asked of the page itself: a check, a site that turns us away, or a page.
 * Some sites have a check of their own behind Cloudflare's: a page with its widget and hardly a
 * word beside it. The same widget on a page with something to read guards a form there.
 */
private const val WHAT_IT_IS =
    """JSON.stringify({agent: navigator.userAgent, check: !!window._cf_chl_opt ||
    !!document.querySelector('script[src*="challenges.cloudflare.com/turnstile"], .cf-turnstile, [name="cf-turnstile-response"]')
        && (document.body?.innerText ?? '').trim().length < 400 && document.images.length < 3,
    banned: !!document.querySelector('#cf-error-details, .cf-error-details') || /^Attention Required! \| Cloudflare/.test(document.title)})"""

internal object WebViews {
    val limit = System.getenv("MANGO_HOST_WEBVIEW_SESSIONS")?.toIntOrNull()?.coerceIn(1, 20) ?: 1

    /** Whether the web views are other Mangos' too: then nothing on a private network is let through. */
    val shared = System.getenv("MANGO_HOST_WEBVIEW_SHARED") == "1"
    private val open = ConcurrentHashMap<String, WebPage>()
    private val starting = Any()
    private var client: CefClient? = null

    @Synchronized
    fun open(body: JsonObject): JsonObject {
        if (!webViewWanted) throw ApiError(501, "no_web_view", "The web view is switched off")
        if (open.size >= limit) throw ApiError(503, "web_view_busy", "The web view is in use. Try again in a few minutes.")
        val id = ByteArray(16).also(SecureRandom()::nextBytes).joinToString("") { "%02x".format(it) }
        open[id] = WebPage(body, id, shared) { open.remove(id) }
        return buildJsonObject { put("id", id) }
    }

    fun get(id: String): WebPage = open[id] ?: throw ApiError(404, "web_view_closed", "The web view was closed. Open it again.")

    /** The one client all web views share. Starts the browser, and downloads it first where it is missing. */
    fun client(): CefClient =
        synchronized(starting) {
            client ?: runBlocking { withTimeout(TimeUnit.MINUTES.toMillis(START_MINUTES)) { CefHelper.createClient() } }.also {
                Listening.to(it)
                client = it
            }
        }

    /**
     * What the browser is told as it starts, besides what the runtime tells it: the relay
     * everything goes through, itself included, and not to let calls between browsers around it.
     */
    fun prepare() {
        val relay = Relay.start(if (shared) null else sourcesWay())
        CefApp.addAppHandler(
            object : CefAppHandlerAdapter(null) {
                override fun onBeforeCommandLineProcessing(
                    process: String?,
                    line: CefCommandLine?,
                ) {
                    CefApp.getInstanceIfAny()?.onBeforeCommandLineProcessing(process, line)
                    if (process.isNullOrEmpty()) {
                        line?.appendSwitchWithValue("proxy-server", relay)
                        // A sign-in, such as the relay's, is asked of `getAuthCredentials`, not of a window nobody sees.
                        line?.appendSwitch("disable-chrome-login-prompt")
                        // What Chromium asks of its makers on its own account.
                        line?.appendSwitch("disable-background-networking")
                        // What it says there is about itself, a line for each thing a container does not have.
                        line?.appendSwitch("disable-logging")
                        line?.appendSwitchWithValue("proxy-bypass-list", "<-loopback>")
                        line?.appendSwitchWithValue("force-webrtc-ip-handling-policy", "disable_non_proxied_udp")
                    }
                }
            },
        )
    }

    fun of(browser: CefBrowser?): WebPage? = open.values.firstOrNull { it.browser === browser }
}

/** What the browser tells of its pages, passed on to the web view each is in. */
private object Listening {
    fun to(client: CefClient) {
        client.addLifeSpanHandler(
            object : CefLifeSpanHandlerAdapter() {
                override fun onAfterCreated(browser: CefBrowser?) {
                    WebViews.of(browser)?.born()
                }

                // A new window opens in place of the page: there is one picture to show.
                override fun onBeforePopup(
                    browser: CefBrowser?,
                    frame: CefFrame?,
                    url: String?,
                    name: String?,
                ): Boolean {
                    if (url != null && url.startsWith("http")) browser?.loadURL(url)
                    return true
                }
            },
        )
        client.addLoadHandler(
            object : CefLoadHandlerAdapter() {
                override fun onLoadingStateChange(
                    browser: CefBrowser?,
                    loading: Boolean,
                    back: Boolean,
                    forward: Boolean,
                ) {
                    WebViews.of(browser)?.loading(loading, back)
                }

                override fun onLoadStart(
                    browser: CefBrowser?,
                    frame: CefFrame?,
                    by: CefRequest.TransitionType?,
                ) {
                    if (frame?.isMain == true) WebViews.of(browser)?.trouble(null)
                }

                override fun onLoadError(
                    browser: CefBrowser?,
                    frame: CefFrame?,
                    code: CefLoadHandler.ErrorCode?,
                    text: String?,
                    url: String?,
                ) {
                    // One page left for the next is not an error.
                    if (frame?.isMain == true && code != CefLoadHandler.ErrorCode.ERR_ABORTED) {
                        // The relay's own answer, for an address it did not reach or does not go to.
                        val unreached = code == CefLoadHandler.ErrorCode.ERR_TUNNEL_CONNECTION_FAILED || text == "ERR_HTTP_RESPONSE_CODE_FAILURE"
                        val why = if (unreached) "the site could not be reached" else text?.ifEmpty { null } ?: code.toString()
                        WebViews.of(browser)?.trouble("The page did not load: $why.")
                    }
                }
            },
        )
        client.addDisplayHandler(
            object : CefDisplayHandlerAdapter() {
                override fun onAddressChange(
                    browser: CefBrowser?,
                    frame: CefFrame?,
                    url: String?,
                ) {
                    if (frame?.isMain == true) WebViews.of(browser)?.address(url.orEmpty())
                }

                override fun onTitleChange(
                    browser: CefBrowser?,
                    title: String?,
                ) {
                    WebViews.of(browser)?.title(title.orEmpty())
                }
            },
        )
        client.addRequestHandler(
            object : CefRequestHandlerAdapter() {
                // Web pages only: no files, and none of the browser's own pages.
                override fun onBeforeBrowse(
                    browser: CefBrowser?,
                    frame: CefFrame?,
                    request: CefRequest?,
                    gesture: Boolean,
                    redirect: Boolean,
                ): Boolean = frame?.isMain == true && !Regex("(?i)(https?:|about:blank).*").matches(request?.url.orEmpty())

                override fun onRenderProcessTerminated(
                    browser: CefBrowser?,
                    status: CefRequestHandler.TerminationStatus?,
                    code: Int,
                    text: String?,
                ) {
                    WebViews.of(browser)?.trouble("The page stopped working. Load it again.")
                }

                override fun getAuthCredentials(
                    browser: CefBrowser?,
                    origin: String?,
                    proxy: Boolean,
                    host: String?,
                    port: Int,
                    realm: String?,
                    scheme: String?,
                    answer: CefAuthCallback?,
                ): Boolean {
                    val key = WebViews.of(browser)?.key
                    if (!proxy || !Relay.asks(realm) || key == null || answer == null) return false
                    answer.Continue("page", key)
                    return true
                }
            },
        )
        // What would open a window of the browser's own, which nobody would see, does not.
        client.addJSDialogHandler(
            object : CefJSDialogHandlerAdapter() {
                override fun onJSDialog(
                    browser: CefBrowser?,
                    origin: String?,
                    type: CefJSDialogHandler.JSDialogType?,
                    text: String?,
                    preset: String?,
                    answer: CefJSDialogCallback?,
                    suppress: BoolRef?,
                ): Boolean {
                    suppress?.set(true)
                    return false
                }

                override fun onBeforeUnloadDialog(
                    browser: CefBrowser?,
                    text: String?,
                    reload: Boolean,
                    answer: CefJSDialogCallback?,
                ): Boolean {
                    answer?.Continue(true, null)
                    return true
                }
            },
        )
        client.addContextMenuHandler(
            object : CefContextMenuHandlerAdapter() {
                override fun onBeforeContextMenu(
                    browser: CefBrowser?,
                    frame: CefFrame?,
                    params: CefContextMenuParams?,
                    menu: CefMenuModel?,
                ) {
                    menu?.clear()
                }
            },
        )
        client.addDialogHandler(
            object : CefDialogHandler {
                override fun onFileDialog(
                    browser: CefBrowser?,
                    mode: CefDialogHandler.FileDialogMode?,
                    title: String?,
                    path: String?,
                    filters: Vector<String>?,
                    extensions: Vector<String>?,
                    descriptions: Vector<String>?,
                    answer: CefFileDialogCallback?,
                ): Boolean {
                    answer?.Cancel()
                    return true
                }
            },
        )
    }
}

/** The page as last painted, and which parts of it changed when. */
internal class Picture {
    private val lock = ReentrantLock()
    private val changed = lock.newCondition()
    private var image = BufferedImage(1, 1, BufferedImage.TYPE_INT_RGB)
    private val areas = ArrayDeque<Pair<Long, Rectangle>>()

    /** The list of a select box and the like, which the browser paints apart from the page. */
    private var popup: BufferedImage? = null
    private var popupAt = Rectangle()

    /** Counts paints. 0: nothing yet. */
    var at = 0L
        private set

    /** Counts what is told beside the picture. */
    var seen = 1L
        private set

    fun <T> locked(block: () -> T): T = lock.withLock(block)

    fun tell() =
        lock.withLock {
            seen++
            changed.signalAll()
        }

    fun paint(
        areas: Array<Rectangle>,
        from: ByteBuffer,
        width: Int,
        height: Int,
    ) = lock.withLock {
        if (image.width != width || image.height != height) {
            image = BufferedImage(width, height, BufferedImage.TYPE_INT_RGB)
            this.areas.clear()
            at++
            copy(from, image, Rectangle(0, 0, width, height))
            mark(Rectangle(0, 0, width, height))
        } else {
            at++
            val whole = Rectangle(0, 0, width, height)
            val dirty = areas.fold(Rectangle(0, 0, -1, -1)) { all, one -> all.union(one) }.intersection(whole)
            if (dirty.isEmpty) return@withLock
            for (area in areas) copy(from, image, area.intersection(whole))
            mark(dirty)
        }
    }

    fun paintPopup(
        from: ByteBuffer,
        width: Int,
        height: Int,
    ) = lock.withLock {
        popup = BufferedImage(width, height, BufferedImage.TYPE_INT_RGB).also { copy(from, it, Rectangle(0, 0, width, height)) }
        at++
        mark(Rectangle(popupAt.x, popupAt.y, width, height))
    }

    fun placePopup(at: Rectangle) = lock.withLock { popupAt = at }

    fun hidePopup() =
        lock.withLock {
            val gone = popup ?: return@withLock
            popup = null
            at++
            mark(Rectangle(popupAt.x, popupAt.y, gone.width, gone.height))
        }

    private fun mark(area: Rectangle) {
        areas.addLast(at to area)
        if (areas.size > AREAS) areas.removeFirst()
        changed.signalAll()
    }

    /** The browser paints blue, green, red and how opaque it is; what shows through is white. */
    private fun copy(
        from: ByteBuffer,
        to: BufferedImage,
        area: Rectangle,
    ) {
        val pixels = (to.raster.dataBuffer as DataBufferInt).data
        val ints = from.duplicate().order(ByteOrder.LITTLE_ENDIAN).asIntBuffer()
        for (y in area.y until area.y + area.height) {
            val start = y * to.width + area.x
            ints.get(start, pixels, start, area.width)
            for (i in start until start + area.width) {
                val clear = 255 - (pixels[i] ushr 24)
                if (clear != 0) pixels[i] += clear * 0x010101
            }
        }
    }

    /** Waits until there is something after [after] and [seen], or [patience] ms are over. */
    fun await(
        after: Long,
        seen: Long,
        patience: Long,
    ) = lock.withLock {
        var left = TimeUnit.MILLISECONDS.toNanos(patience)
        while (at <= after && this.seen <= seen && left > 0) left = changed.awaitNanos(left)
    }

    /** What changed after [after], and where; the whole picture when that is no longer known. */
    fun since(after: Long): Pair<Rectangle, ByteArray>? =
        lock.withLock {
            if (at == 0L || at <= after) return null
            val whole = Rectangle(0, 0, image.width, image.height)
            val area =
                if (after <= 0 || areas.isEmpty() || areas.first().first > after + 1) {
                    whole
                } else {
                    areas.filter { it.first > after }.fold(Rectangle(0, 0, -1, -1)) { all, one -> all.union(one.second) }.intersection(whole)
                }
            if (area.isEmpty) return null
            val part = BufferedImage(area.width, area.height, BufferedImage.TYPE_INT_RGB)
            val pen = part.createGraphics()
            pen.drawImage(image, -area.x, -area.y, null)
            popup?.let { pen.drawImage(it, popupAt.x - area.x, popupAt.y - area.y, null) }
            pen.dispose()
            area to part
        }?.let { (area, part) -> area to jpeg(part) }

    val size: Pair<Int, Int> get() = lock.withLock { image.width to image.height }

    private fun jpeg(part: BufferedImage): ByteArray {
        val out = ByteArrayOutputStream(32 shl 10)
        val writer = ImageIO.getImageWritersByFormatName("jpeg").next()
        try {
            writer.output = MemoryCacheImageOutputStream(out)
            val how = writer.defaultWriteParam
            how.compressionMode = ImageWriteParam.MODE_EXPLICIT
            how.compressionQuality = QUALITY
            writer.write(null, IIOImage(part, null, null), how)
            (writer.output as MemoryCacheImageOutputStream).close()
        } finally {
            writer.dispose()
        }
        return out.toByteArray()
    }
}

internal class WebPage(
    body: JsonObject,
    /** What its browser signs in to the relay with. */
    val key: String,
    shared: Boolean,
    private val gone: () -> Unit,
) {
    private val address = body.str("address")?.takeIf { it.startsWith("https://") || it.startsWith("http://") } ?: bad("address")

    /** A check stopped the source at this address, so a page without one is news. */
    private val expected = body.bool("checked", false)
    private val cookies = body["cookies"] as? JsonArray ?: JsonArray(emptyList())

    @Volatile var browser: CefBrowser? = null
        private set
    private val made = CompletableFuture<Unit>()
    private val picture = Picture()

    @Volatile private var closed = false

    @Volatile private var lastSeen = System.currentTimeMillis()

    @Volatile private var width = 0

    @Volatile private var height = 0

    @Volatile private var scale = 1.0

    // What is told beside the picture. Changed under the picture's lock.
    private var stage = "starting"
    private var url = address
    private var title = ""
    private var loading = true
    private var back = false
    private var check = false
    private var banned = false
    private var passed = false
    private var sawCheck = false
    private var trouble: String? = null
    private var agent = ""

    init {
        size(body)
        val own = body.str("ownHost")?.lowercase().takeUnless { shared }
        Relay.admit(key, address, Way({ it == own }, body.obj("proxy")?.let(::upstream), foreign = shared))
        thread(isDaemon = true, name = "mango-web-view") {
            try {
                start()
            } catch (e: Throwable) {
                if (!closed) {
                    System.err.println("a web view did not open: ${trace(e)}")
                    told {
                        stage = "failed"
                        trouble = "The browser did not start: ${causes(e).last().message ?: e.javaClass.simpleName}"
                    }
                }
            }
            while (!closed) {
                Thread.sleep(2_000)
                if (System.currentTimeMillis() - lastSeen > LEFT_MS) close()
            }
        }
    }

    private fun upstream(proxy: JsonObject): Upstream? {
        val at = proxy.str("url")?.ifEmpty { null } ?: return null
        val sites = (proxy["sites"] as? JsonArray).orEmpty().mapNotNull { (it as? JsonPrimitive)?.contentOrNull }
        return Upstream(at, sites, proxy.str("username").orEmpty(), proxy.str("password").orEmpty())
    }

    private fun size(o: JsonObject) {
        width = o.int("width", 1000).coerceIn(280, 1600)
        height = o.int("height", 700).coerceIn(280, 1600)
        scale = ((o["scale"] as? JsonPrimitive)?.doubleOrNull ?: 1.0).coerceIn(1.0, 2.0)
    }

    private fun told(change: () -> Unit) =
        picture.locked {
            change()
            picture.tell()
        }

    private fun start() {
        startBrowser()
        val client = WebViews.client()
        if (closed) return
        val profile = CefRequestContext.createContext(null)
        val how = CefBrowserSettings().apply { windowless_frame_rate = FRAMES_PER_SECOND }
        val started = client.createBrowser("about:blank", CefRendering.CefRenderingWithHandler(Screen(), JPanel()), false, profile, how)
        browser = started
        started.createImmediately()
        made.get(30, TimeUnit.SECONDS)
        if (cookies.isNotEmpty()) {
            runCatching {
                ask("Network.setCookies", buildJsonObject { put("cookies", JsonArray(cookies.map(::forBrowser))) }).get(5, TimeUnit.SECONDS)
            }.onFailure { System.err.println("the web view starts without the source's cookies: ${it.message}") }
        }
        if (closed) return
        told { stage = "open" }
        started.loadURL(address)
        started.setFocus(true)
    }

    private inner class Screen : CefRenderHandlerAdapter() {
        override fun getViewRect(browser: CefBrowser?) = Rectangle(0, 0, width, height)

        override fun getScreenInfo(
            browser: CefBrowser?,
            info: CefScreenInfo?,
        ): Boolean {
            val all = Rectangle(0, 0, width, height)
            info?.Set(scale, 32, 8, false, all, all)
            return info != null
        }

        override fun getDeviceScaleFactor(browser: CefBrowser?) = scale

        override fun getScreenPoint(
            browser: CefBrowser?,
            at: Point?,
        ) = Point(at ?: Point())

        override fun onPopupShow(
            browser: CefBrowser?,
            show: Boolean,
        ) {
            if (!show) picture.hidePopup()
        }

        override fun onPopupSize(
            browser: CefBrowser?,
            size: Rectangle?,
        ) {
            size?.let { picture.placePopup(Rectangle((it.x * scale).toInt(), (it.y * scale).toInt(), it.width, it.height)) }
        }

        override fun onPaint(
            browser: CefBrowser?,
            popup: Boolean,
            areas: Array<Rectangle>?,
            pixels: ByteBuffer?,
            width: Int,
            height: Int,
        ) {
            // A page that is closing keeps painting for a while.
            if (closed || pixels == null || stage != "open") return
            if (popup) picture.paintPopup(pixels, width, height) else picture.paint(areas ?: emptyArray(), pixels, width, height)
        }
    }

    // ---------- what the browser tells ----------

    fun born() {
        made.complete(Unit)
    }

    fun loading(
        now: Boolean,
        canGoBack: Boolean,
    ) {
        told {
            loading = now
            back = canGoBack
        }
        if (!now) look()
    }

    fun address(now: String) {
        if (now != "about:blank") told { url = now }
    }

    fun title(now: String) {
        told { title = now }
        look()
    }

    fun trouble(what: String?) {
        if (stage == "open" && what != trouble) told { trouble = what }
    }

    private val looking = AtomicBoolean()

    @Volatile private var lookAgain = false

    /** Asks the page what it is. One question at a time; what changes meanwhile is asked once more. */
    private fun look() {
        if (stage != "open") return
        if (!looking.compareAndSet(false, true)) {
            lookAgain = true
            return
        }
        lookAgain = false
        val question =
            buildJsonObject {
                put("expression", WHAT_IT_IS)
                put("returnByValue", true)
            }
        ask("Runtime.evaluate", question).orTimeout(5, TimeUnit.SECONDS).whenComplete { said, _ ->
            runCatching {
                val value = said.obj("result")?.str("value") ?: return@runCatching
                val page = Json.parseToJsonElement(value).jsonObject
                told {
                    agent = page.str("agent").orEmpty()
                    check = page.bool("check", false)
                    banned = page.bool("banned", false)
                    sawCheck = sawCheck || check
                    // A page still on its way may be the check's own next step.
                    if (!check && !banned && !loading && trouble == null && (expected || sawCheck)) passed = true
                    if (check) passed = false
                }
            }
            looking.set(false)
            if (lookAgain) look()
        }
    }

    private fun ask(
        method: String,
        what: JsonObject,
    ): CompletableFuture<JsonObject> {
        val tools = browser?.devToolsClient ?: return CompletableFuture.failedFuture(IllegalStateException("no browser"))
        return tools.executeDevToolsMethod(method, what.toString()).thenApply { Json.parseToJsonElement(it).jsonObject }
    }

    // ---------- what the core asks ----------

    /**
     * What is new since picture [after] and news [seen]: a length in four bytes, that much
     * JSON, and the changed part of the picture as a JPEG when there is one.
     */
    fun news(
        after: Long,
        seen: Long,
    ): ByteArray {
        lastSeen = System.currentTimeMillis()
        val opening = stage == "starting"
        picture.await(after, seen, if (opening) 1_000 else POLL_MS)
        lastSeen = System.currentTimeMillis()
        if (closed) throw ApiError(404, "web_view_closed", "The web view was closed. Open it again.")
        val at = picture.at
        val changed = picture.since(after)
        val (wide, high) = picture.size
        val head =
            picture.locked {
                buildJsonObject {
                    put("at", if (changed == null) after else at)
                    put("seen", picture.seen)
                    put("stage", stage)
                    if (stage == "starting") downloaded()?.let { put("downloaded", it) }
                    put("url", url)
                    put("title", title)
                    put("loading", loading)
                    put("back", back)
                    put("check", check)
                    put("banned", banned)
                    put("passed", passed)
                    put("trouble", trouble)
                    put("width", wide)
                    put("height", high)
                    changed?.first?.let {
                        put("x", it.x)
                        put("y", it.y)
                    }
                }
            }.toString().encodeToByteArray()
        val out = ByteArrayOutputStream(head.size + 4 + (changed?.second?.size ?: 0))
        DataOutputStream(out).writeInt(head.size)
        out.write(head)
        changed?.second?.let(out::write)
        return out.toByteArray()
    }

    /** The cookies of every site the page went through, and the browser they hold for. */
    fun cookies(): JsonObject {
        val all = if (stage != "open") null else ask("Network.getAllCookies", JsonObject(emptyMap())).get(10, TimeUnit.SECONDS)["cookies"] as? JsonArray
        return buildJsonObject {
            put("address", address)
            put("agent", agent)
            put(
                "cookies",
                JsonArray(
                    all.orEmpty().map { it.jsonObject }.map { c ->
                        buildJsonObject {
                            for (key in listOf("name", "value", "domain", "path", "secure", "httpOnly")) put(key, c[key] ?: JsonNull)
                            val until = (c["expires"] as? JsonPrimitive)?.doubleOrNull ?: -1.0
                            if (until > 0) put("expires", until.toLong())
                        }
                    },
                ),
            )
        }
    }

    fun does(events: List<JsonElement>) {
        lastSeen = System.currentTimeMillis()
        for (event in events) runCatching { does(event.jsonObject) }.onFailure { if (it is ApiError) throw it }
    }

    private fun does(e: JsonObject) {
        val page = browser?.takeIf { stage == "open" && !closed } ?: return
        val on = page.uiComponent

        fun number(key: String) = ((e[key] as? JsonPrimitive)?.doubleOrNull ?: 0.0).toInt()
        val x = number("x")
        val y = number("y")
        val now = System.currentTimeMillis()

        fun mouse(
            kind: Int,
            held: Int,
            button: Int,
        ) = page.sendMouseEvent(MouseEvent(on, kind, now, held, x, y, if (button == 0) 0 else 1, false, button))
        when (e.str("type")) {
            "move" -> mouse(MouseEvent.MOUSE_MOVED, 0, 0)
            "drag" -> mouse(MouseEvent.MOUSE_DRAGGED, InputEvent.BUTTON1_DOWN_MASK, MouseEvent.BUTTON1)
            "down" -> mouse(MouseEvent.MOUSE_PRESSED, InputEvent.BUTTON1_DOWN_MASK, MouseEvent.BUTTON1)
            "up" -> mouse(MouseEvent.MOUSE_RELEASED, 0, MouseEvent.BUTTON1)
            "wheel" -> {
                // The browser counts up and left; on Windows the library turns the first around by itself.
                val down = if (System.getProperty("os.name").startsWith("Windows")) number("dy") else -number("dy")
                for ((by, held) in listOf(down to 0, -number("dx") to InputEvent.SHIFT_DOWN_MASK)) {
                    if (by != 0) page.sendMouseWheelEvent(MouseWheelEvent(on, MouseEvent.MOUSE_WHEEL, now, held, x, y, 0, false, MouseWheelEvent.WHEEL_UNIT_SCROLL, 1, by))
                }
            }
            "text" -> e.str("text")?.take(4_000)?.let { ask("Input.insertText", buildJsonObject { put("text", it) }) }
            "key" -> {
                val (code, char) = KEYS[e.str("key")] ?: return
                page.sendKeyEvent(KeyEvent(on, KeyEvent.KEY_PRESSED, now, 0, code, char))
                if (char != KeyEvent.CHAR_UNDEFINED) page.sendKeyEvent(KeyEvent(on, KeyEvent.KEY_TYPED, now, 0, KeyEvent.VK_UNDEFINED, char))
                page.sendKeyEvent(KeyEvent(on, KeyEvent.KEY_RELEASED, now, 0, code, char))
            }
            "back" -> page.goBack()
            "reload" -> page.reload()
            "size" -> {
                size(e)
                page.notifyScreenInfoChanged()
                page.wasResized(width, height)
            }
        }
    }

    @Synchronized
    fun close() {
        if (closed) return
        closed = true
        gone()
        // Without all of it the page's process is left running.
        browser?.let {
            it.close(true)
            it.dispose()
        }
        Relay.dismiss(key)
        picture.tell()
    }

    private companion object {
        val KEYS =
            mapOf(
                "Enter" to (KeyEvent.VK_ENTER to '\r'),
                "Backspace" to (KeyEvent.VK_BACK_SPACE to '\b'),
                "Tab" to (KeyEvent.VK_TAB to '\t'),
                "Escape" to (KeyEvent.VK_ESCAPE to KeyEvent.CHAR_UNDEFINED),
                "Delete" to (KeyEvent.VK_DELETE to KeyEvent.CHAR_UNDEFINED),
                "ArrowLeft" to (KeyEvent.VK_LEFT to KeyEvent.CHAR_UNDEFINED),
                "ArrowRight" to (KeyEvent.VK_RIGHT to KeyEvent.CHAR_UNDEFINED),
                "ArrowUp" to (KeyEvent.VK_UP to KeyEvent.CHAR_UNDEFINED),
                "ArrowDown" to (KeyEvent.VK_DOWN to KeyEvent.CHAR_UNDEFINED),
                "Home" to (KeyEvent.VK_HOME to KeyEvent.CHAR_UNDEFINED),
                "End" to (KeyEvent.VK_END to KeyEvent.CHAR_UNDEFINED),
                "PageUp" to (KeyEvent.VK_PAGE_UP to KeyEvent.CHAR_UNDEFINED),
                "PageDown" to (KeyEvent.VK_PAGE_DOWN to KeyEvent.CHAR_UNDEFINED),
            )
    }
}

/** A cookie as the browser's own tools take it. */
private fun forBrowser(cookie: JsonElement): JsonObject {
    val c = cookie.jsonObject
    val domain = c["domain"]?.jsonPrimitive?.contentOrNull.orEmpty()
    return buildJsonObject {
        for (key in listOf("name", "value", "path", "secure", "httpOnly", "expires")) c[key]?.let { put(key, it) }
        // Only a cookie for a site and all under it names its domain; one host's own is told by the address.
        if (domain.startsWith(".")) put("domain", domain)
        put("url", "http${if (c["secure"]?.jsonPrimitive?.booleanOrNull == true) "s" else ""}://${domain.removePrefix(".")}/")
    }
}

/** How much of the browser has come down so far, in bytes. Null when it is not being downloaded. */
private fun downloaded(): Long? {
    if (File(Injekt.get<suwayomi.tachidesk.server.ApplicationDirs>().dataRoot, "bin/kcef/release").exists()) return null
    val under = File(System.getProperty("java.io.tmpdir")).listFiles { file -> file.isDirectory && file.name.startsWith("cef") }.orEmpty()
    return under.maxOfOrNull { File(it, "download.tar.gz").length() } ?: 0L
}
