// Mango extension host.
//
// Runs Mihon-compatible extensions and exposes them to the Rust core over loopback
// HTTP. The contract is protocol/openapi.yaml. The runtime's classes (Android
// compatibility layer, source API, network stack, loaders) are used as a library from
// a stripped copy of its release jar; nothing of its server is started.

package mango.host

import android.os.Handler
import android.os.Looper
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.preference.EditTextPreference
import androidx.preference.ListPreference
import androidx.preference.MultiSelectListPreference
import androidx.preference.Preference
import androidx.preference.PreferenceScreen
import androidx.preference.TwoStatePreference
import ch.qos.logback.classic.Level
import com.sun.net.httpserver.HttpExchange
import com.sun.net.httpserver.HttpServer
import eu.kanade.tachiyomi.App
import eu.kanade.tachiyomi.createAppModule
import eu.kanade.tachiyomi.network.NetworkHelper
import eu.kanade.tachiyomi.source.ConfigurableSource
import eu.kanade.tachiyomi.source.Source
import eu.kanade.tachiyomi.source.SourceFactory
import eu.kanade.tachiyomi.source.model.Filter
import eu.kanade.tachiyomi.source.model.FilterList
import eu.kanade.tachiyomi.source.model.MangasPage
import eu.kanade.tachiyomi.source.model.Page
import eu.kanade.tachiyomi.source.model.SChapter
import eu.kanade.tachiyomi.source.model.SManga
import eu.kanade.tachiyomi.source.model.UpdateStrategy
import eu.kanade.tachiyomi.source.online.HttpSource
import eu.kanade.tachiyomi.source.sourcePreferences
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.floatOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import org.bouncycastle.jce.provider.BouncyCastleProvider
import org.cef.network.CefCookie
import org.cef.network.CefCookieManager
import org.koin.core.context.startKoin
import org.koin.dsl.module
import org.slf4j.Logger
import org.slf4j.LoggerFactory
import suwayomi.tachidesk.manga.impl.util.AndroidManifestParser
import suwayomi.tachidesk.manga.impl.util.PackageTools
import suwayomi.tachidesk.server.ApplicationDirs
import suwayomi.tachidesk.server.ServerConfig
import suwayomi.tachidesk.server.util.CEFManager
import suwayomi.tachidesk.server.util.ConfigTypeRegistration
import uy.kohesive.injekt.Injekt
import uy.kohesive.injekt.api.get
import xyz.nulldev.androidcompat.AndroidCompat
import xyz.nulldev.androidcompat.AndroidCompatInitializer
import xyz.nulldev.androidcompat.androidCompatModule
import xyz.nulldev.androidcompat.webkit.CefHelper
import xyz.nulldev.androidcompat.webkit.KcefWebViewProvider
import xyz.nulldev.ts.config.GlobalConfigManager
import xyz.nulldev.ts.config.configManagerModule
import java.io.File
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.Authenticator
import java.net.PasswordAuthentication
import java.net.ProxySelector
import java.net.SocketAddress
import java.net.URI
import java.net.http.HttpClient
import java.net.http.HttpRequest
import java.net.http.HttpResponse
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.security.Security
import java.time.Duration
import java.time.Instant
import java.time.format.DateTimeFormatter
import java.util.Date
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.locks.ReentrantLock
import java.util.concurrent.locks.ReentrantReadWriteLock
import java.util.zip.ZipFile
import kotlin.concurrent.read
import kotlin.concurrent.thread
import kotlin.concurrent.withLock
import kotlin.io.path.absolutePathString
import kotlin.system.exitProcess

private const val PROTOCOL = 8

/** The largest picture passed on, in bytes. The core reads no more than this either. */
private const val MAX_IMAGE = 64 shl 20

/** How long a page that needs the memory for itself waits for the others to finish. */
private const val ALONE_WAIT_SECONDS = 15L
private const val HOST_VERSION = "0.10.0"
private val PKG_NAME = Regex("[A-Za-z0-9_.]+")

/** Whether an address is on the public internet: not this machine, nor a private or shared network. */
internal fun isPublic(address: InetAddress): Boolean {
    if (address.isLoopbackAddress || address.isSiteLocalAddress || address.isLinkLocalAddress || address.isAnyLocalAddress || address.isMulticastAddress) return false
    val b = address.address.map { it.toInt() and 0xff }
    return when (b.size) {
        // 0.0.0.0/8, and 100.64.0.0/10, which carriers share.
        4 -> b[0] != 0 && !(b[0] == 100 && b[1] in 64..127)
        // fc00::/7, the private networks of IPv6.
        else -> (b[0] and 0xfe) != 0xfc
    }
}

/**
 * Sockets that refuse to connect to an address that is not public, before anything is sent:
 * every connection a cover's fetch makes goes through one, after each redirect too, whether
 * the address was written out or a name resolved to it. Let through: the source's own site
 * (`ownHost`), since a source that reads a server on the owner's own network has its covers
 * there, and the proxy the owner set.
 */
private class PublicSockets(private val ownHost: String?) : javax.net.SocketFactory() {
    private val allowed: Set<InetAddress> by lazy {
        val names = listOfNotNull(ownHost, proxyAddress?.first)
        names.flatMap { runCatching { InetAddress.getAllByName(it).toList() }.getOrDefault(emptyList()) }.toSet()
    }

    private fun checked(to: InetAddress?) {
        if (to != null && !isPublic(to) && to !in allowed) throw IOException("Not a public address: ${to.hostAddress}")
    }

    override fun createSocket(): java.net.Socket =
        object : java.net.Socket() {
            override fun connect(endpoint: SocketAddress?, timeout: Int) {
                checked((endpoint as? InetSocketAddress)?.address)
                super.connect(endpoint, timeout)
            }
        }

    override fun createSocket(host: String, port: Int) = createSocket().apply { connect(InetSocketAddress(host, port)) }

    override fun createSocket(host: String, port: Int, local: InetAddress, localPort: Int) =
        createSocket().apply { bind(InetSocketAddress(local, localPort)); connect(InetSocketAddress(host, port)) }

    override fun createSocket(host: InetAddress, port: Int) = createSocket().apply { connect(InetSocketAddress(host, port)) }

    override fun createSocket(host: InetAddress, port: Int, local: InetAddress, localPort: Int) =
        createSocket().apply { bind(InetSocketAddress(local, localPort)); connect(InetSocketAddress(host, port)) }
}

internal class ApiError(
    val status: Int,
    val code: String,
    message: String,
    /** Seconds the site asked to be left alone for, when it said. */
    val retryAfter: Long? = null,
    /** The host ran out of memory over it. */
    val outOfMemory: Boolean = false,
) : Exception(message)

private data class Installed(
    val pkg: String,
    val jar: String,
    val className: String,
    val name: String,
    val versionName: String,
    val versionCode: Int,
    val lib: String,
    val contentWarning: Int,
    val sources: JsonArray,
) {
    val sourceIds: List<Long> get() = sources.mapNotNull { it.jsonObject.str("id")?.toLongOrNull() }

    fun toJson(full: Boolean): JsonObject =
        buildJsonObject {
            put("pkg", pkg)
            if (full) {
                put("jar", jar)
                put("className", className)
            }
            put("name", name)
            put("versionName", versionName)
            put("versionCode", versionCode)
            put("lib", lib)
            put("contentWarning", contentWarning)
            put("sources", sources)
        }
}

private lateinit var extDir: Path
private var callTimeoutMs = 60_000L
private val installed = ConcurrentHashMap<String, Installed>()
private val sources = ConcurrentHashMap<Long, Source>()
private val loadedPkgs = ConcurrentHashMap.newKeySet<String>()
private val lastRequest = AtomicLong(System.currentTimeMillis())
private val downloader = HttpClient.newBuilder().followRedirects(HttpClient.Redirect.ALWAYS).build()
internal val webViewWanted = System.getenv("MANGO_HOST_WEBVIEW") == "1"

/** Host and port of the proxy the core named, so a failure to reach it can be told apart. */
@Volatile private var proxyAddress: Pair<String, Int>? = null

/** Whether the core gave a name to sign in to that proxy with. */
@Volatile private var proxySignsIn = false
private val browserAsked = AtomicBoolean(false)
private lateinit var application: App

// ---------- JSON helpers ----------

internal fun JsonObject.str(key: String): String? = (this[key] as? JsonPrimitive)?.contentOrNull

internal fun JsonObject.int(
    key: String,
    default: Int,
): Int = (this[key] as? JsonPrimitive)?.intOrNull ?: default

internal fun JsonObject.bool(
    key: String,
    default: Boolean,
): Boolean = (this[key] as? JsonPrimitive)?.booleanOrNull ?: default

internal fun JsonObject.obj(key: String): JsonObject? = this[key] as? JsonObject

internal fun bad(what: String): Nothing = throw ApiError(400, "bad_request", "Missing or invalid field: $what")

private fun mangaJson(m: SManga): JsonObject =
    buildJsonObject {
        put("url", runCatching { m.url }.getOrDefault(""))
        put("title", runCatching { m.title }.getOrDefault(""))
        put("artist", m.artist)
        put("author", m.author)
        put("description", m.description)
        put("genre", m.genre)
        put("status", m.status)
        put("thumbnailUrl", m.thumbnail_url)
        put("updateStrategy", m.update_strategy.name)
        put("initialized", m.initialized)
        put("memo", runCatching { m.memo }.getOrDefault(JsonObject(emptyMap())))
    }

private fun mangaFrom(o: JsonObject): SManga =
    SManga.create().apply {
        url = o.str("url") ?: bad("manga.url")
        title = o.str("title") ?: ""
        artist = o.str("artist")
        author = o.str("author")
        description = o.str("description")
        genre = o.str("genre")
        status = o.int("status", 0)
        thumbnail_url = o.str("thumbnailUrl")
        update_strategy = runCatching { UpdateStrategy.valueOf(o.str("updateStrategy")!!) }.getOrDefault(UpdateStrategy.ALWAYS_UPDATE)
        initialized = o.bool("initialized", false)
        o.obj("memo")?.let { memo = it }
    }

private fun chapterJson(c: SChapter): JsonObject =
    buildJsonObject {
        put("url", runCatching { c.url }.getOrDefault(""))
        put("name", runCatching { c.name }.getOrDefault(""))
        put("dateUpload", c.date_upload)
        put("chapterNumber", c.chapter_number)
        put("scanlator", c.scanlator)
        put("memo", runCatching { c.memo }.getOrDefault(JsonObject(emptyMap())))
    }

private fun chapterFrom(o: JsonObject): SChapter =
    SChapter.create().apply {
        url = o.str("url") ?: bad("chapter.url")
        name = o.str("name") ?: ""
        date_upload = (o["dateUpload"] as? JsonPrimitive)?.longOrNull ?: 0L
        chapter_number = (o["chapterNumber"] as? JsonPrimitive)?.floatOrNull ?: -1f
        scanlator = o.str("scanlator")
        o.obj("memo")?.let { memo = it }
    }

private fun pageJson(p: Page): JsonObject =
    buildJsonObject {
        put("index", p.index)
        put("url", p.url)
        put("imageUrl", p.imageUrl)
    }

private fun pageFrom(o: JsonObject): Page = Page(o.int("index", 0), o.str("url") ?: "", o.str("imageUrl"))

private fun mangasPageJson(page: MangasPage): JsonObject =
    buildJsonObject {
        put("mangas", JsonArray(page.mangas.map(::mangaJson)))
        put("hasNextPage", page.hasNextPage)
    }

private fun sourceJson(s: Source): JsonObject =
    buildJsonObject {
        put("id", s.id.toString())
        put("name", s.name)
        put("lang", s.lang)
        (s as? HttpSource)?.let { put("baseUrl", runCatching { it.baseUrl }.getOrDefault("")) }
        put("supportsLatest", s.supportsLatest)
    }

// ---------- runtime ----------

/**
 * Sends requests to the named sites and their subdomains through [proxy], or to every site
 * when none is named. This machine itself and the solver are always reached directly.
 */
private class SiteProxy(
    private val proxy: Proxy,
    private val sites: List<String>,
    private val direct: Set<String>,
) : ProxySelector() {
    override fun select(uri: URI): List<Proxy> {
        val host = uri.host?.lowercase()?.trim('[', ']')?.trimEnd('.') ?: return listOf(Proxy.NO_PROXY)
        val local = host == "localhost" || host.startsWith("127.") || host == "::1" || host in direct
        val named = sites.isEmpty() || sites.any { host == it || host.endsWith(".$it") }
        return listOf(if (named && !local) proxy else Proxy.NO_PROXY)
    }

    override fun connectFailed(
        uri: URI?,
        address: SocketAddress?,
        failure: IOException?,
    ) = Unit
}

/** The selector for the proxy the core names, or null when it names none. */
private fun siteProxy(
    url: String?,
    sites: String?,
    username: String?,
    password: String?,
    solver: String,
): ProxySelector? {
    val address = url?.trim().orEmpty().ifEmpty { return null }.let(::URI)
    val type =
        when (address.scheme) {
            "http" -> Proxy.Type.HTTP
            "socks5" -> Proxy.Type.SOCKS
            else -> error("MANGO_HOST_PROXY_URL starts with http:// or socks5://")
        }
    val port = address.port.takeIf { it > 0 } ?: 80
    val proxy = Proxy(type, InetSocketAddress.createUnresolved(address.host, port))
    proxyAddress = address.host to port
    if (!username.isNullOrEmpty()) {
        check(type == Proxy.Type.SOCKS) { "MANGO_HOST_PROXY_USERNAME needs a socks5:// proxy" }
        proxySignsIn = true
        // Java's SOCKS client asks the default authenticator; it answers that proxy and nothing else.
        val signIn = PasswordAuthentication(username, password.orEmpty().toCharArray())
        Authenticator.setDefault(
            object : Authenticator() {
                override fun getPasswordAuthentication(): PasswordAuthentication? =
                    signIn.takeIf {
                        requestingProtocol == "SOCKS5" && requestingHost.equals(address.host, ignoreCase = true) && requestingPort == port
                    }
            },
        )
    }
    val named = sites.orEmpty().split(',').map { it.trim().lowercase() }.filter { it.isNotEmpty() }
    val direct = setOfNotNull(address.host.lowercase(), runCatching { URI(solver).host?.lowercase() }.getOrNull())
    return SiteProxy(proxy, named, direct)
}

/** The part of the runtime's start-up that extensions depend on, and nothing else. */
private fun initRuntime(dataDir: Path) {
    (LoggerFactory.getLogger(Logger.ROOT_LOGGER_NAME) as ch.qos.logback.classic.Logger).level = Level.WARN
    System.setProperty("suwayomi.tachidesk.config.server.rootDir", dataDir.absolutePathString())

    // A source that meets a Cloudflare check hands it to a FlareSolverr, when the core
    // names one. The runtime's own network stack does the rest.
    val solver = System.getenv("MANGO_HOST_SOLVER_URL")?.trim().orEmpty()
    System.setProperty("suwayomi.tachidesk.config.server.flareSolverrEnabled", solver.isNotEmpty().toString())
    if (solver.isNotEmpty()) {
        System.setProperty("suwayomi.tachidesk.config.server.flareSolverrUrl", solver)
        System.setProperty("suwayomi.tachidesk.config.server.flareSolverrSessionName", "mango")
        System.getenv("MANGO_HOST_SOLVER_TIMEOUT_SECONDS")?.toIntOrNull()?.let {
            System.setProperty("suwayomi.tachidesk.config.server.flareSolverrTimeout", it.toString())
        }
    }

    // Sites that turn away the address this machine goes out from are reached through a
    // proxy, when the core names one. The runtime's network stack asks Java's default
    // selector for every request it makes, so the choice is made there.
    siteProxy(
        System.getenv("MANGO_HOST_PROXY_URL"),
        System.getenv("MANGO_HOST_PROXY_SITES"),
        System.getenv("MANGO_HOST_PROXY_USERNAME"),
        System.getenv("MANGO_HOST_PROXY_PASSWORD"),
        solver,
    )?.let(ProxySelector::setDefault)

    // Android ships BouncyCastle's ciphers; some sources ask for ones the JVM lacks, such as AES/CBC/ZEROBYTEPADDING.
    Security.addProvider(BouncyCastleProvider())
    // The JS engine runs interpreted on a stock JVM, which is enough for the short scripts sources run.
    System.setProperty("polyglot.engine.WarnInterpreterOnly", "false")

    thread(name = "android-main-looper") {
        @Suppress("DEPRECATION")
        Looper.prepareMainLooper()
        Looper.loop()
    }

    System.setProperty("suwayomi.tachidesk.config.server.kcefEnabled", webViewWanted.toString())

    ConfigTypeRegistration.registerCustomTypes()
    GlobalConfigManager.registerModule(ServerConfig.register { GlobalConfigManager.config })

    val dirs = ApplicationDirs()
    listOf(dirs.dataRoot, dirs.extensionsRoot).forEach { File(it).mkdirs() }
    extDir = Path.of(dirs.extensionsRoot)

    val app = App()
    startKoin {
        modules(
            createAppModule(app),
            androidCompatModule(),
            configManagerModule(),
            module {
                single { dirs }
                single<KcefWebViewProvider.InitBrowserHandler> { CookieHandOver }
            },
        )
    }
    AndroidCompatInitializer().init()
    AndroidCompat().startApp(app)
    application = app
    Checks.prepare(dataDir, solver.isNotEmpty())
    listen()
    prepareWebView()
}

/** A site that asked for fewer requests and said for how long: when it did, and the seconds. */
private class SlowDown(
    val at: Long,
    val seconds: Long,
)

/** The last such answer of each site, by host name. */
private val slowDowns = ConcurrentHashMap<String, SlowDown>()

/**
 * Listens to every answer the sources get, for `Retry-After` and for checks (Checks.kt). A
 * source learns only the status of a failed answer: the runtime closes it and drops its
 * headers. Every source builds its client from the runtime's, so the listeners go in there,
 * before the first source is made.
 */
private fun listen() {
    val network = Injekt.get<NetworkHelper>()
    val listening: OkHttpClient =
        network.client
            .newBuilder()
            .addNetworkInterceptor { chain ->
                val answer = chain.proceed(chain.request())
                if (answer.code == 429 || answer.code == 503) {
                    retryAfter(answer.header("Retry-After"), Instant.now())?.let {
                        slowDowns[answer.request.url.host] = SlowDown(System.currentTimeMillis(), it)
                    }
                }
                answer
            }.addNetworkInterceptor(Checks::dress)
            .apply {
                val runtimes = interceptors().indexOfFirst { it.javaClass.simpleName == "CloudflareInterceptor" }
                if (runtimes >= 0) interceptors()[runtimes] = CloudflareInterceptor(interceptors()[runtimes])
            }.build()
    // The client is made once, on first use, and has no setter.
    runCatching {
        NetworkHelper::class.java.getDeclaredField("client\$delegate").apply { isAccessible = true }.set(network, lazyOf(listening))
    }.onFailure { System.err.println("sites that say how long to wait, or that check who asks, will not be heard: ${it.message}") }
}

/** The seconds a `Retry-After` header names, as a number or as a date. */
internal fun retryAfter(
    header: String?,
    now: Instant,
): Long? {
    val text = header?.trim().orEmpty()
    val seconds =
        text.toLongOrNull()
            ?: runCatching { Duration.between(now, Instant.from(DateTimeFormatter.RFC_1123_DATE_TIME.parse(text))).seconds + 1 }.getOrNull()
    return seconds?.takeIf { it > 0 }
}

/** What the site of [src], or a part of it such as `api.` before its name, asked for since [since]. */
private fun askedToWait(
    src: Source,
    since: Long,
): Long? {
    val site = runCatching { URI((src as HttpSource).baseUrl).host.lowercase().removePrefix("www.") }.getOrNull() ?: return null
    return slowDowns.entries.firstOrNull { (host, asked) -> asked.at >= since && (host == site || host.endsWith(".$site")) }?.value?.seconds
}

/** A web view starts with the cookies the sources already hold. */
private object CookieHandOver : KcefWebViewProvider.InitBrowserHandler {
    override fun init(provider: KcefWebViewProvider) {
        val browser = CefCookieManager.getGlobalManager()
        for (cookie in Injekt.get<NetworkHelper>().cookieStore.getStoredCookies()) {
            runCatching {
                val kept = CefCookie(cookie.name, cookie.value, cookie.domain, cookie.path, cookie.secure, cookie.httpOnly, Date(), Date(), cookie.persistent, Date(cookie.expiresAt))
                browser.setCookie("https://" + cookie.domain, kept)
            }
        }
    }
}

/**
 * Some sources open a web view. Theirs is a Chromium the runtime downloads once and runs
 * without a window. It starts with the first web view, not with the host: most sources
 * never ask for one.
 */
private fun prepareWebView() {
    WebView.setProviderFactory { view ->
        startBrowser()
        KcefWebViewProvider(view)
    }
}

/** Starts the browser the first time it is called, and again after a start that failed. Does not wait for it. */
@Synchronized
internal fun startBrowser() {
    if (!browserAsked.compareAndSet(false, true) && !(webViewWanted && CefHelper.cefApp.value.isFailure)) return
    if (!webViewWanted) {
        CefHelper.cefApp.value = Result.failure(IllegalStateException("This source needs the web view, which is switched off"))
        return
    }
    System.err.println("starting the browser for a web view; the first time it is downloaded, which takes a while")
    // A browser that was cut short leaves its lock behind, and the next one would refuse its profile.
    runCatching {
        File(Injekt.get<ApplicationDirs>().cacheDir, "kcef").listFiles { file -> file.name.startsWith("Singleton") }?.forEach { it.delete() }
    }
    CefHelper.cefApp.value = Result.success(null)
    WebViews.prepare()
    CEFManager.init()
}

/** How the web views the sources open reach the web: as the sources do, and no further than public addresses and the sources' own. */
internal fun sourcesWay(): Way {
    val url = System.getenv("MANGO_HOST_PROXY_URL")?.trim().orEmpty()
    val sites = System.getenv("MANGO_HOST_PROXY_SITES").orEmpty().split(',').map { it.trim().lowercase() }.filter { it.isNotEmpty() }
    val proxy = if (url.isEmpty()) null else Upstream(url, sites, System.getenv("MANGO_HOST_PROXY_USERNAME").orEmpty(), System.getenv("MANGO_HOST_PROXY_PASSWORD").orEmpty())
    return Way(::isOfASource, proxy)
}

/** Whether a source reads this very host: one that reads a server on the owner's network has its web view there too. */
private fun isOfASource(host: String): Boolean {
    val named = installed.values.asSequence().flatMap { it.sources }.mapNotNull { it.jsonObject.str("baseUrl") }
    val set = sources.values.asSequence().mapNotNull { runCatching { (it as? HttpSource)?.baseUrl }.getOrNull() }
    return (named + set).any { runCatching { URI(it).host?.lowercase() }.getOrNull() == host }
}

/** Opens a page in a web view and runs a script in it. Prints what came of it; for `check-webview`. */
private fun checkWebView(): Int {
    val answer = CompletableFuture<String>()
    Handler(Looper.getMainLooper()).post {
        runCatching {
            val view = WebView(application)
            view.settings.javaScriptEnabled = true
            view.webViewClient =
                object : WebViewClient() {
                    override fun onPageFinished(
                        view: WebView,
                        url: String,
                    ) {
                        view.evaluateJavascript("document.title + (6 * 7)") { answer.complete(it) }
                    }
                }
            view.loadUrl("data:text/html,<title>mango</title>")
        }.onFailure { answer.completeExceptionally(it) }
    }
    return try {
        // Long enough to download the browser on a slow line.
        println("MANGO_WEBVIEW_OK ${answer.get(20, TimeUnit.MINUTES)}")
        0
    } catch (e: Throwable) {
        val why = generateSequence(e) { it.cause }.last()
        println("MANGO_WEBVIEW_FAILED ${why.javaClass.simpleName}: ${why.message}")
        1
    }
}

private fun registryFile(): Path = extDir.resolve("installed.json")

/** Written beside the list and moved over it, so a stop or a full disk half way leaves the old one. */
private fun saveRegistry() {
    val json = buildJsonObject { installed.values.forEach { put(it.pkg, it.toJson(full = true)) } }
    val part = extDir.resolve("installed.json.part")
    Files.writeString(part, json.toString())
    Files.move(part, registryFile(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
}

private fun loadRegistry() {
    val file = registryFile()
    if (!Files.exists(file)) return
    val listed =
        try {
            Json.parseToJsonElement(Files.readString(file)).jsonObject
        } catch (e: IllegalArgumentException) {
            // A host that did not start would take every source with it. The jars were checked
            // when they were installed, and say themselves what is in them.
            System.err.println("the list of installed extensions cannot be read; it is made again from their files: ${e.message}")
            rebuildRegistry()
            return
        }
    for ((pkg, value) in listed) {
        val o = value.jsonObject
        val jar = o.str("jar") ?: continue
        if (!Files.exists(Path.of(jar))) continue
        installed[pkg] =
            Installed(
                pkg = pkg,
                jar = jar,
                className = o.str("className") ?: continue,
                name = o.str("name") ?: pkg,
                versionName = o.str("versionName") ?: "",
                versionCode = o.int("versionCode", 0),
                lib = o.str("lib") ?: "",
                contentWarning = o.int("contentWarning", 0),
                sources = o["sources"] as? JsonArray ?: JsonArray(emptyList()),
            )
    }
}

/** Makes the list of installed extensions from the jars in the folder, the latest of each. */
private fun rebuildRegistry() {
    val jars = Files.list(extDir).use { files -> files.filter { it.fileName.toString().endsWith(".jar") }.toList() }
    for (jar in jars.sortedBy { Files.getLastModifiedTime(it) }) {
        runCatching {
            val found = declared(jar)
            val ext = found.installed(jar, loadJar(jar.absolutePathString(), found.className))
            installed[ext.pkg] = ext
        }.onFailure { System.err.println("${jar.fileName} is left out: ${it.message}") }
    }
    saveRegistry()
}

/** Deletes the jars no installed extension owns: old versions that were still held when they were replaced. */
private fun sweepJars() {
    val owned = installed.values.map { Path.of(it.jar).fileName.toString() }.toSet()
    runCatching {
        Files.list(extDir).use { files ->
            files.filter { it.fileName.toString().endsWith(".jar") && it.fileName.toString() !in owned }.forEach { runCatching { Files.deleteIfExists(it) } }
        }
    }
}

private fun loadJar(
    jar: String,
    className: String,
): List<Source> =
    when (val instance = runBlocking { PackageTools.loadExtensionSources(Path.of(jar), className) }) {
        is Source -> listOf(instance)
        is SourceFactory -> instance.createSources()
        else -> throw ApiError(422, "bad_extension", "Unknown extension main class ${instance.javaClass.name}")
    }

private fun source(id: Long): HttpSource {
    (sources[id] as? HttpSource)?.let { return it }
    val ext =
        installed.values.firstOrNull { id in it.sourceIds }
            ?: throw ApiError(404, "unknown_source", "No installed extension provides source $id")
    synchronized(ext) {
        if (ext.pkg !in loadedPkgs) {
            loadJar(ext.jar, ext.className).forEach { sources[it.id] = it }
            loadedPkgs += ext.pkg
        }
    }
    return sources[id] as? HttpSource ?: throw ApiError(404, "unknown_source", "Source $id is gone from ${ext.pkg}")
}

@Synchronized
private fun unload(pkg: String) {
    val ext = installed.remove(pkg) ?: return
    ext.sourceIds.forEach { sources.remove(it) }
    loadedPkgs -= pkg
    runCatching { PackageTools.jarLoaderMap.remove(Path.of(ext.jar).absolutePathString())?.close() }
    runCatching { Files.deleteIfExists(Path.of(ext.jar)) }
    saveRegistry()
}

private fun sha256(file: Path): String =
    MessageDigest.getInstance("SHA-256").digest(Files.readAllBytes(file)).joinToString("") { "%02x".format(it) }

/** What a jar's manifest says of the extension in it. */
private class Declared(
    val pkg: String,
    val className: String,
    val versionName: String,
    val versionCode: Int,
    val name: String,
    val lib: String,
    val contentWarning: Int,
) {
    fun installed(
        jar: Path,
        loaded: List<Source>,
    ) = Installed(
        pkg = pkg,
        jar = jar.absolutePathString(),
        className = className,
        name = name,
        versionName = versionName,
        versionCode = versionCode,
        lib = lib,
        contentWarning = contentWarning,
        sources = JsonArray(loaded.map(::sourceJson)),
    )
}

private fun declared(jar: Path): Declared {
    val manifest =
        ZipFile(jar.toFile()).use { zip ->
            val entry = zip.getEntry("AndroidManifest.xml") ?: throw ApiError(422, "bad_extension", "No AndroidManifest.xml in the jar")
            zip.getInputStream(entry).use { AndroidManifestParser.parse(it) }
        }
    val pkg = manifest.packageName
    if (!PKG_NAME.matches(pkg)) throw ApiError(422, "bad_extension", "Unsafe package name")
    val meta = manifest.application?.metaData.orEmpty()

    fun meta(name: String): String? = meta.firstOrNull { it.name == name }?.value?.trim()
    val className = meta("tachiyomi.extension.class") ?: throw ApiError(422, "bad_extension", "No extension class declared")
    val versionName = manifest.versionName ?: throw ApiError(422, "bad_extension", "No version name")
    return Declared(
        pkg = pkg,
        className = if (className.startsWith(".")) pkg + className else className,
        versionName = versionName,
        versionCode = manifest.versionCode ?: 0,
        name = meta("tachiyomix.name") ?: manifest.application?.label?.substringAfter("Tachiyomi: ") ?: pkg,
        lib = meta("tachiyomix.extensionLib")?.takeUnless { it == "0" } ?: versionName.substringBeforeLast('.'),
        contentWarning = meta("tachiyomix.contentWarning")?.toIntOrNull() ?: meta("tachiyomi.extension.nsfw")?.toIntOrNull() ?: 0,
    )
}

@Synchronized
private fun install(body: JsonObject): JsonObject {
    // The core hands over the file it has just checked; a URL is downloaded here instead.
    val given = body.str("jar")
    val url = body.str("url")
    val expected = body.str("sha256")?.lowercase() ?: bad("sha256")
    if (given == null) {
        if (url == null) bad("jar or url")
        if (!url.substringBefore('?').endsWith(".jar")) {
            throw ApiError(501, "apk_not_supported", "This host version installs .jar extensions only")
        }
    }

    val tmp = Files.createTempFile(extDir, "download-", ".tmp")
    try {
        if (given != null) {
            val bytes = runCatching { java.util.Base64.getDecoder().decode(given) }.getOrElse { bad("jar is not base64") }
            Files.write(tmp, bytes)
        } else {
            val response =
                downloader.send(
                    HttpRequest.newBuilder(URI(url!!)).timeout(Duration.ofSeconds(120)).build(),
                    HttpResponse.BodyHandlers.ofFile(tmp),
                )
            if (response.statusCode() != 200) throw ApiError(502, "download_failed", "HTTP ${response.statusCode()} for the extension file")
        }
        if (sha256(tmp) != expected) throw ApiError(422, "sha256_mismatch", "The extension file does not match the expected sha256")

        val found = declared(tmp)
        val pkg = found.pkg

        // The core says which extension it asked the store for, and which version the store
        // lists. A file that is another extension would replace one it was never checked as;
        // an older version would bring back what an update had put right.
        val asked = body.str("pkg")
        if (asked != null && asked != pkg) throw ApiError(422, "bad_extension", "The file is $pkg, not the extension that was asked for")
        val listed = body.str("versionCode")?.toLongOrNull()
        if (listed != null && found.versionCode < listed) {
            throw ApiError(422, "bad_extension", "The file is an older version than the store lists")
        }

        // A file name of its own each time. Where a jar that was loaded cannot be replaced
        // or deleted yet, the old file stays behind until the host starts again.
        val jar = extDir.resolve("$pkg-v${found.versionName}-${System.currentTimeMillis().toString(36)}.jar")
        Files.move(tmp, jar, StandardCopyOption.REPLACE_EXISTING)

        // The new version is loaded before the installed one is let go: an update that does
        // not load leaves the extension as it was, with its sources, rather than gone.
        val loaded =
            try {
                loadJar(jar.absolutePathString(), found.className)
            } catch (e: Throwable) {
                runCatching { Files.deleteIfExists(jar) }
                throw e
            }
        unload(pkg)
        loaded.forEach { sources[it.id] = it }
        loadedPkgs += pkg

        val ext = found.installed(jar, loaded)
        installed[pkg] = ext
        saveRegistry()
        return ext.toJson(full = false)
    } finally {
        Files.deleteIfExists(tmp)
    }
}

/**
 * Runs a call into extension code with a time limit and maps its failures. [what] is asked of
 * [src]; the log names both, so that failures can be told apart and repeats counted.
 */
private fun <T> call(
    src: Source,
    what: String,
    block: suspend () -> T,
): T {
    val started = System.currentTimeMillis()

    // The reader gets a sentence; the log keeps where it failed, for a bug report.
    fun log(e: Throwable) = System.err.println("a source failed: ${src.name} (${src.lang}, ${src.id}), $what: ${trace(e)}")
    return try {
        runBlocking { withTimeout(callTimeoutMs) { block() } }
    } catch (e: ApiError) {
        throw e
    } catch (e: TimeoutCancellationException) {
        throw ApiError(504, "timeout", "The source did not answer in time")
    } catch (e: LinkageError) {
        log(e)
        throw ApiError(501, "needs_optional_module", "This source needs a module that is not installed: ${e.message}")
    } catch (e: Throwable) {
        log(e)
        val wait = if (status(e) in setOf(429, 503)) askedToWait(src, started) else null
        val barrier = causes(e).firstNotNullOfOrNull { it as? BarrierException }?.barrier
        val code =
            when (barrier) {
                Barrier.CHECK -> "site_check"
                Barrier.BANNED -> "site_refuses"
                null -> "source_error"
            }
        throw ApiError(502, code, told(e), wait, outOfMemory = causes(e).any { it is OutOfMemoryError })
    }
}

/** Pages are fetched side by side; one that needs the memory for itself holds the write side. */
private val pagesTogether = ReentrantReadWriteLock(true)

/** Sources with a page that did not fit in memory beside others. Theirs go one after another. */
private val largePages = ConcurrentHashMap.newKeySet<Long>()
private val largePage = ReentrantLock(true)

/**
 * Fetches a page of [src]. A source that draws on its pages, or puts their parts in order,
 * holds each of them unpacked, a few times over: a long strip takes 100 MB and more, and four
 * at once do not fit. A page that failed for that is fetched again when the others are done.
 */
private fun <T> readPage(
    src: Source,
    fetch: () -> T,
): T {
    try {
        return if (src.id in largePages) largePage.withLock { pagesTogether.read(fetch) } else pagesTogether.read(fetch)
    } catch (e: ApiError) {
        if (!e.outOfMemory) throw e
    }
    largePages += src.id
    // A page that hangs must not keep this one, and all behind it, waiting for long.
    val alone = pagesTogether.writeLock().tryLock(ALONE_WAIT_SECONDS, TimeUnit.SECONDS)
    try {
        return fetch()
    } finally {
        if (alone) pagesTogether.writeLock().unlock()
    }
}

/** What a source's failure goes back to, the failure itself first. */
internal fun causes(e: Throwable): List<Throwable> = generateSequence(e) { it.cause }.take(8).toList()

/**
 * Each of a failure's causes with its first frames, down to where the coroutines and Mango's
 * own calls start: those are the same every time, and would crowd out the cause that matters.
 */
internal fun trace(e: Throwable): String =
    causes(e).joinToString("\nCaused by: ") { cause ->
        val frames = cause.stackTrace.takeWhile { frame -> OWN_FRAMES.none { frame.className.startsWith(it) } }.take(12)
        (listOf(cause.toString()) + frames.map { "\tat $it" }).joinToString("\n")
    }

private val OWN_FRAMES = listOf("mango.host.", "kotlinx.coroutines.", "kotlin.coroutines.")

/** The error status a site answered with, as the runtime reports it. */
private fun status(e: Throwable): Int? =
    causes(e).firstOrNull { it.javaClass.simpleName == "HttpException" }?.message?.let { Regex("""\d{3}""").find(it)?.value?.toInt() }

/**
 * A source's failure in words for the reader. The runtime wraps a site's error status in
 * exceptions whose message is the class name and "HTTP error <n>", and when the solver turns
 * a check down it keeps only the solver's own status, dropping the reason.
 */
private fun told(e: Throwable): String {
    val chain = causes(e)
    chain.firstNotNullOfOrNull { it as? BarrierException }?.let { return it.message!! }
    proxyAddress?.let { (host, port) ->
        // OkHttp names the address it failed at as `name/ip:port`.
        val failed = chain.mapNotNull { it.message }.firstOrNull { it.startsWith("Failed to connect to") }
        if (failed != null && host in failed && failed.endsWith(":$port")) {
            return "Could not reach the proxy at $host:$port"
        }
        // A SOCKS proxy is reached inside Java's own SOCKS client, which OkHttp does not name.
        val socks = chain.filter { it.stackTrace.any { frame -> frame.className == "java.net.SocksSocketImpl" } }
        if (socks.any { it is java.net.ConnectException || it is java.net.NoRouteToHostException }) {
            return "Could not reach the proxy at $host:$port"
        }
        // With no name set, Java's SOCKS client still offers one: the system user's, with no password.
        if (socks.any { it.message == "SOCKS : authentication failed" }) {
            return if (proxySignsIn) "The proxy at $host:$port turned its name and password down" else "The proxy at $host:$port wants a name and password"
        }
    }
    // The solver saw the page without being checked, so there is nothing it could hand on. This one carries no message.
    if (chain.any { it.javaClass.simpleName == "CloudflareBypassException" }) {
        return "The site's Cloudflare check stopped this request, but the solver was not shown one, so it could not help."
    }
    if (chain.any { it is OutOfMemoryError }) return "This needs more memory than the extension host has."
    val http = chain.firstOrNull { it.javaClass.simpleName == "HttpException" }
        ?: return e.message ?: e.javaClass.simpleName
    if (http.stackTrace.any { it.className.endsWith(".CFClearance") }) {
        return "The site's Cloudflare check stopped this request and the solver could not get past it. The site may be blocking this server."
    }
    val status = status(http)
    return if (status != null) "The site answered HTTP $status" else "The site answered with an error"
}

// ---------- preferences ----------

/** What a source lets its user set, drawn the way it would draw it on a phone. */
private fun drawScreen(src: Source): PreferenceScreen =
    call(src, "preferences") {
        val screen = PreferenceScreen(application)
        if (src is ConfigurableSource) {
            screen.sharedPreferences = src.sourcePreferences()
            src.setupPreferenceScreen(screen)
        }
        screen
    }

private fun words(list: Array<CharSequence>?): JsonArray = JsonArray(list.orEmpty().map { JsonPrimitive(it.toString()) })

private fun preferenceJson(
    position: Int,
    p: Preference,
): JsonObject =
    buildJsonObject {
        val value = runCatching { p.currentValue }.getOrNull()
        put("position", position)
        put("key", p.key)
        put("title", p.title?.toString())
        put("summary", runCatching { p.summary?.toString() }.getOrNull())
        put("enabled", p.isEnabled)
        put("visible", p.visible)
        when (p) {
            is TwoStatePreference -> {
                put("type", "switch")
                put("value", value as? Boolean ?: false)
            }

            is ListPreference -> {
                put("type", "list")
                put("value", value as? String)
                put("entries", words(p.entries))
                put("entryValues", words(p.entryValues))
            }

            is MultiSelectListPreference -> {
                put("type", "multi")
                put("value", JsonArray((value as? Set<*>).orEmpty().map { JsonPrimitive(it.toString()) }))
                put("entries", words(p.entries))
                put("entryValues", words(p.entryValues))
            }

            is EditTextPreference -> {
                put("type", "text")
                put("value", value as? String ?: "")
                put("dialogTitle", p.dialogTitle?.toString())
                put("dialogMessage", p.dialogMessage?.toString())
            }

            else -> {
                put("type", "info")
            }
        }
    }

private fun preferencesJson(src: Source): JsonObject =
    buildJsonObject {
        put("preferences", JsonArray(drawScreen(src).preferences.mapIndexed(::preferenceJson)))
    }

private fun setPreference(
    src: Source,
    body: JsonObject,
) {
    val pref = drawScreen(src).preferences.getOrNull(body.int("position", -1)) ?: bad("position")
    // The screen is drawn anew for each call, and a source may draw it differently the second time.
    if (pref.key != body.str("key")) bad("key: the preferences changed, read them again")
    if (!pref.isEnabled) bad("position: this preference is switched off")
    val given = body["value"]
    val value: Any =
        when (pref) {
            is TwoStatePreference -> (given as? JsonPrimitive)?.booleanOrNull
            is ListPreference, is EditTextPreference -> (given as? JsonPrimitive)?.takeIf { it.isString }?.content
            is MultiSelectListPreference -> (given as? JsonArray)?.mapNotNull { (it as? JsonPrimitive)?.contentOrNull }?.toSet()
            else -> bad("position: nothing to set there")
        } ?: bad("value")
    call(src, "a preference") {
        // As on a phone: the source hears of the change first and may refuse it.
        val accepted = runCatching { pref.callChangeListener(value) }.getOrDefault(true)
        if (accepted && pref.key != null) pref.saveNewValue(value)
    }
    // Sources read their preferences when they are made: the extension's are made anew at the next call.
    val ext = installed.values.firstOrNull { src.id in it.sourceIds } ?: return
    synchronized(ext) {
        ext.sourceIds.forEach { sources.remove(it) }
        loadedPkgs -= ext.pkg
    }
}

// ---------- filters ----------

/** One of the things a source's search can be narrowed by. Its place in the list names it. */
private fun filterJson(f: Filter<*>): JsonObject =
    buildJsonObject {
        put("name", f.name)
        when (f) {
            is Filter.Select<*> -> {
                put("type", "select")
                put("state", f.state)
                put("values", JsonArray(f.values.map { JsonPrimitive(it.toString()) }))
            }

            is Filter.Text -> {
                put("type", "text")
                put("state", f.state)
            }

            is Filter.CheckBox -> {
                put("type", "checkbox")
                put("state", f.state)
            }

            is Filter.TriState -> {
                put("type", "tristate")
                put("state", f.state)
            }

            is Filter.Sort -> {
                put("type", "sort")
                put("values", JsonArray(f.values.map { JsonPrimitive(it) }))
                val picked = f.state
                put(
                    "state",
                    if (picked == null) {
                        JsonNull
                    } else {
                        buildJsonObject {
                            put("index", picked.index)
                            put("ascending", picked.ascending)
                        }
                    },
                )
            }

            is Filter.Group<*> -> {
                put("type", "group")
                put("filters", JsonArray(f.state.map { inner -> (inner as? Filter<*>)?.let(::filterJson) ?: headerJson(inner.toString()) }))
            }

            is Filter.Separator -> {
                put("type", "separator")
            }

            else -> {
                put("type", "header")
            }
        }
    }

private fun headerJson(name: String): JsonObject =
    buildJsonObject {
        put("name", name)
        put("type", "header")
    }

/**
 * Sets the filters a search names, `[{position, state}]`, on a list the source has just made.
 * A group's state is such a list again, for the filters inside it.
 */
private fun applyFilters(
    list: List<*>,
    changes: List<JsonElement>,
) {
    for (change in changes) {
        val o = change as? JsonObject ?: bad("filters")
        val at = o.int("position", -1)
        val filter = list.getOrNull(at) as? Filter<*> ?: bad("filters: nothing at $at, read the filters again")
        val given = o["state"]
        val plain = given as? JsonPrimitive

        fun wrong(): Nothing = bad("filters: the state for \"${filter.name}\" at $at is not one it takes, read the filters again")
        when (filter) {
            is Filter.Select<*> -> {
                filter.state = plain?.intOrNull?.takeIf { it in filter.values.indices } ?: wrong()
            }

            is Filter.Text -> {
                filter.state = plain?.takeIf { it.isString }?.content ?: wrong()
            }

            is Filter.CheckBox -> {
                filter.state = plain?.takeUnless { it.isString }?.booleanOrNull ?: wrong()
            }

            is Filter.TriState -> {
                filter.state = plain?.intOrNull?.takeIf { it in 0..2 } ?: wrong()
            }

            is Filter.Sort -> {
                filter.state =
                    if (given == null || given is JsonNull) {
                        null
                    } else {
                        val picked = given as? JsonObject ?: wrong()
                        val index = picked.int("index", -1).takeIf { it in filter.values.indices } ?: wrong()
                        Filter.Sort.Selection(index, picked.bool("ascending", false))
                    }
            }

            is Filter.Group<*> -> {
                applyFilters(filter.state, given as? JsonArray ?: wrong())
            }

            else -> {
                wrong()
            }
        }
    }
}

private fun rssMb(): Long =
    try {
        Files
            .readAllLines(Path.of("/proc/self/status"))
            .first { it.startsWith("VmRSS") }
            .filter { it.isDigit() }
            .toLong() / 1024
    } catch (_: Exception) {
        -1
    }

// ---------- HTTP ----------

private fun readBody(ex: HttpExchange): JsonObject {
    val text = ex.requestBody.use { it.readBytes().decodeToString() }
    if (text.isBlank()) return JsonObject(emptyMap())
    return runCatching { Json.parseToJsonElement(text).jsonObject }.getOrElse { bad("body is not a JSON object") }
}

private fun send(
    ex: HttpExchange,
    status: Int,
    body: JsonElement,
) {
    val bytes = body.toString().encodeToByteArray()
    ex.responseHeaders.add("Content-Type", "application/json; charset=utf-8")
    ex.sendResponseHeaders(status, bytes.size.toLong())
    ex.responseBody.use { it.write(bytes) }
}

private fun route(ex: HttpExchange) {
    val method = ex.requestMethod
    val parts = ex.requestURI.path.trim('/').split('/')
    val path = parts.joinToString("/")

    when {
        method == "GET" && path == "health" -> {
            send(
                ex,
                200,
                buildJsonObject {
                    put("protocol", PROTOCOL)
                    put("host", HOST_VERSION)
                    put("runtime", System.getenv("MANGO_RUNTIME_VERSION") ?: "unknown")
                    put("installedExtensions", installed.size)
                    put("loadedExtensions", loadedPkgs.size)
                    put("loadedSources", sources.size)
                    put("rssMb", rssMb())
                },
            )
        }

        method == "GET" && path == "extensions" -> {
            send(ex, 200, buildJsonObject { put("extensions", buildJsonArray { installed.values.sortedBy { it.pkg }.forEach { add(it.toJson(false)) } }) })
        }

        method == "POST" && path == "extensions/install" -> {
            send(ex, 200, install(readBody(ex)))
        }

        method == "DELETE" && parts.size == 2 && parts[0] == "extensions" -> {
            unload(parts[1])
            send(ex, 200, buildJsonObject { put("removed", true) })
        }

        method == "POST" && path == "web-views" -> {
            send(ex, 200, WebViews.open(readBody(ex)))
        }

        parts.size in 2..3 && parts[0] == "web-views" -> {
            routeWebView(ex, method, WebViews.get(parts[1]), parts.getOrNull(2))
        }

        parts.size == 3 && parts[0] == "sources" -> {
            val id = parts[1].toLongOrNull() ?: throw ApiError(404, "unknown_source", "Bad source id")
            routeSource(ex, method, id, parts[2])
        }

        else -> {
            throw ApiError(404, "not_found", "No such endpoint")
        }
    }
}

private fun routeWebView(
    ex: HttpExchange,
    method: String,
    view: WebPage,
    what: String?,
) {
    when {
        method == "GET" && what == null -> {
            val asked = ex.requestURI.query.orEmpty().split('&').associate { it.substringBefore('=') to it.substringAfter('=', "").toLongOrNull() }
            val news = view.news(asked["after"] ?: 0, asked["seen"] ?: 0)
            ex.responseHeaders.add("Content-Type", "application/octet-stream")
            ex.sendResponseHeaders(200, news.size.toLong())
            ex.responseBody.use { it.write(news) }
        }

        method == "POST" && what == null -> {
            view.does((readBody(ex)["events"] as? JsonArray ?: bad("events")).take(200))
            send(ex, 200, buildJsonObject { put("ok", true) })
        }

        method == "GET" && what == "cookies" -> {
            send(ex, 200, view.cookies())
        }

        method == "DELETE" && what == null -> {
            view.close()
            send(ex, 200, buildJsonObject { put("closed", true) })
        }

        else -> {
            throw ApiError(404, "not_found", "No such endpoint")
        }
    }
}

private fun routeSource(
    ex: HttpExchange,
    method: String,
    id: Long,
    action: String,
) {
    if (action == "filters" && method == "GET") {
        val src = source(id)
        send(ex, 200, buildJsonObject { put("filters", JsonArray(call(src, "filters") { src.getFilterList() }.map(::filterJson))) })
        return
    }
    if (action == "preferences" && (method == "GET" || method == "PUT")) {
        if (method == "PUT") setPreference(source(id), readBody(ex))
        send(ex, 200, preferencesJson(source(id)))
        return
    }
    if (action == "web-view" && method == "GET") {
        send(ex, 200, Checks.opening(source(id)))
        return
    }
    if (method != "POST") throw ApiError(404, "not_found", "No such endpoint")

    val src = source(id)
    val body = readBody(ex)
    val page = body.int("page", 1)

    when (action) {
        "web-view" -> {
            Checks.handOver(src, body)
            send(ex, 200, buildJsonObject { put("ok", true) })
        }

        "popular" -> {
            send(ex, 200, mangasPageJson(call(src, "popular titles, page $page") { src.getPopularManga(page) }))
        }

        "latest" -> {
            send(ex, 200, mangasPageJson(call(src, "latest titles, page $page") { src.getLatestUpdates(page) }))
        }

        "search" -> {
            val changes = body["filters"]?.let { it as? JsonArray ?: bad("filters") }.orEmpty()
            val found =
                call(src, "a search, page $page") {
                    // As on a phone: a search carries the source's own list, changed or not.
                    // A source that cannot make its list is searched without one, as before.
                    val filters = runCatching { src.getFilterList() }.getOrElse { if (changes.isEmpty()) FilterList() else throw it }
                    applyFilters(filters, changes)
                    src.getSearchManga(page, body.str("query") ?: "", filters)
                }
            send(ex, 200, mangasPageJson(found))
        }

        "manga" -> {
            val manga = mangaFrom(body.obj("manga") ?: bad("manga"))
            val known = (body["chapters"] as? JsonArray).orEmpty().map { chapterFrom(it.jsonObject) }
            val update = call(src, "title ${manga.url}") { src.getMangaUpdate(manga, known, body.bool("fetchDetails", true), body.bool("fetchChapters", true)) }
            send(
                ex,
                200,
                buildJsonObject {
                    put("manga", mangaJson(update.manga))
                    put("chapters", JsonArray(update.chapters.map(::chapterJson)))
                    // The title's page on the source's site, which only the source knows how to make.
                    put("webUrl", runCatching { src.getMangaUrl(update.manga) }.getOrNull())
                },
            )
        }

        "pages" -> {
            val chapter = chapterFrom(body.obj("chapter") ?: bad("chapter"))
            send(ex, 200, buildJsonObject { put("pages", JsonArray(call(src, "page list of ${chapter.url}") { src.getPageList(chapter) }.map(::pageJson))) })
        }

        "image" -> {
            val cover = body.str("cover")

            // Read whole before anything is answered: a source that breaks off half way is an
            // error then. Passed on as it comes, it would end as a complete, shorter picture.
            fun read(response: Response): Pair<String?, ByteArray> =
                response.use { r -> r.header("Content-Type") to call(src, "a picture") { r.body.byteStream().readNBytes(MAX_IMAGE + 1) } }
            val (type, bytes) =
                if (cover != null) {
                    // A cover is not a page: sources that build page requests their own
                    // way cannot make one from it. It is fetched the plain way, with
                    // the source's client and headers.
                    val address = if (cover.startsWith("/")) src.baseUrl.trimEnd('/') + cover else cover
                    // The address comes from the source's site, which could name one on the
                    // network Mango runs in: only public addresses are connected to, after
                    // each redirect too (`PublicSockets`).
                    val ownHost = runCatching { URI(src.baseUrl).host }.getOrNull()
                    val client = src.client.newBuilder().socketFactory(PublicSockets(ownHost)).build()
                    read(
                        call(src, "a cover") {
                            val answer = client.newCall(Request.Builder().url(address).headers(src.headers).build()).execute()
                            if (!answer.isSuccessful) {
                                answer.close()
                                val wait = answer.header("Retry-After").takeIf { answer.code == 429 || answer.code == 503 }
                                throw ApiError(502, "source_error", "HTTP ${answer.code} for the cover", retryAfter(wait, Instant.now()))
                            }
                            answer
                        },
                    )
                } else {
                    val target = pageFrom(body.obj("page") ?: bad("page or cover"))
                    readPage(src) {
                        read(
                            call(src, "page ${target.index + 1}") {
                                if (target.imageUrl.isNullOrEmpty()) target.imageUrl = src.getImageUrl(target)
                                src.getImage(target)
                            },
                        )
                    }
                }
            if (bytes.isEmpty()) throw ApiError(502, "source_error", "The source sent an empty picture")
            if (bytes.size > MAX_IMAGE) throw ApiError(502, "source_error", "The picture is larger than Mango reads")
            ex.responseHeaders.add("Content-Type", type ?: "application/octet-stream")
            ex.sendResponseHeaders(200, bytes.size.toLong())
            ex.responseBody.use { it.write(bytes) }
        }

        else -> {
            throw ApiError(404, "not_found", "No such endpoint")
        }
    }
}

private fun handle(
    ex: HttpExchange,
    token: ByteArray,
) {
    lastRequest.set(System.currentTimeMillis())
    ex.responseHeaders.add("X-Mango-Protocol", PROTOCOL.toString())
    try {
        val given = ex.requestHeaders.getFirst("Authorization")?.removePrefix("Bearer ")?.encodeToByteArray() ?: ByteArray(0)
        if (!MessageDigest.isEqual(given, token)) throw ApiError(401, "unauthorized", "Missing or wrong token")
        route(ex)
    } catch (e: Throwable) {
        val error = e as? ApiError ?: ApiError(500, "internal", e.message ?: e.javaClass.simpleName)
        runCatching {
            send(
                ex,
                error.status,
                buildJsonObject {
                    put(
                        "error",
                        buildJsonObject {
                            put("code", error.code)
                            put("message", error.message ?: "")
                            error.retryAfter?.let { put("retryAfter", it) }
                        },
                    )
                },
            )
        }
    } finally {
        ex.close()
    }
}

fun main(args: Array<String>) {
    val dataDir = Path.of(System.getenv("MANGO_HOST_DATA") ?: "data").toAbsolutePath()
    // `check-webview` tries the web view and nothing else: no token, no port.
    if (args.firstOrNull() == "check-webview") {
        Files.createDirectories(dataDir)
        initRuntime(dataDir)
        exitProcess(checkWebView())
    }
    val token = System.getenv("MANGO_HOST_TOKEN")?.takeIf { it.length >= 16 }
    if (token == null) {
        System.err.println("MANGO_HOST_TOKEN must be set to at least 16 characters")
        exitProcess(2)
    }
    // The core starts the host with a pipe on stdin and keeps the other end. When that
    // pipe closes the core has let go or died, and the host must not outlive it. A
    // kill alone does not always arrive: `java` can be a launcher that runs the JVM
    // as a child of its own.
    if (System.getenv("MANGO_HOST_WATCH_STDIN") == "1") {
        thread(isDaemon = true, name = "mango-stdin") {
            runCatching { while (System.`in`.read() != -1) Unit }
            exitProcess(0)
        }
    }
    val port = System.getenv("MANGO_HOST_PORT")?.toIntOrNull() ?: 0
    val idleSeconds = System.getenv("MANGO_HOST_IDLE_SECONDS")?.toLongOrNull() ?: 0
    System.getenv("MANGO_HOST_CALL_TIMEOUT_SECONDS")?.toLongOrNull()?.let { callTimeoutMs = it * 1000 }

    Files.createDirectories(dataDir)
    initRuntime(dataDir)
    loadRegistry()
    sweepJars()

    val server = HttpServer.create(InetSocketAddress(InetAddress.getLoopbackAddress(), port), 64)
    server.executor = Executors.newCachedThreadPool { r -> Thread(r, "mango-http").apply { isDaemon = true } }
    val tokenBytes = token.encodeToByteArray()
    server.createContext("/") { ex -> handle(ex, tokenBytes) }
    server.start()

    if (idleSeconds > 0) {
        thread(isDaemon = true, name = "mango-idle") {
            while (true) {
                Thread.sleep(1000)
                if (System.currentTimeMillis() - lastRequest.get() > idleSeconds * 1000) exitProcess(0)
            }
        }
    }

    // The core waits for this line.
    println("MANGO_HOST_READY port=${server.address.port} protocol=$PROTOCOL java=${System.getProperty("java.version")}")
}
