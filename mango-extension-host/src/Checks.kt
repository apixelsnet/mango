// Sites that check who is asking before they answer.
//
// A check such as Cloudflare's wants a person with a browser. What a source gets in place
// of its answer is noticed here, told apart from a site that turns this server away for
// good, and its address is kept: a web view (WebView.kt) opens that very address, since a
// site's front page is often not checked. The cookies of a passed check come back here.

package mango.host

import eu.kanade.tachiyomi.network.NetworkHelper
import eu.kanade.tachiyomi.source.online.HttpSource
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.Cookie
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Interceptor
import okhttp3.Request
import okhttp3.Response
import uy.kohesive.injekt.Injekt
import uy.kohesive.injekt.api.get
import java.io.IOException
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption
import java.util.concurrent.ConcurrentHashMap

/** What a site answered in place of what was asked. */
internal enum class Barrier {
    /** A check a person can pass in a browser. */
    CHECK,

    /** This server, or what the source asks, is turned away; there is nothing to pass. */
    BANNED,
}

/** How long the address a check stopped is the one a web view opens. After it, the site's front page is. */
private const val CHECKED_FOR_MS = 6 * 3_600_000L

/** The cookie Cloudflare gives for a passed check. It holds for one address and one browser. */
internal const val CLEARANCE = "cf_clearance"

private const val CHECK_SAYS = "This site requires verification (Cloudflare). Open the web view to complete it."
private const val BANNED_SAYS = "This site blocks requests from this server (Cloudflare). The web view cannot resolve this; a proxy may restore access."
private const val STILL_BANNED_SAYS = "This site blocks this source’s requests (Cloudflare), even after verification. The web view cannot resolve this."

internal class BarrierException(
    val address: HttpUrl,
    val barrier: Barrier,
    /** Whether the request that was refused carried a passed check. */
    cleared: Boolean = false,
) : IOException(if (barrier == Barrier.CHECK) CHECK_SAYS else if (cleared) STILL_BANNED_SAYS else BANNED_SAYS)

/**
 * Reads the start of an answer Cloudflare gave with an error status. Null: it is the site's
 * own answer, passed on by Cloudflare, and the source knows best what it means.
 */
internal fun barrier(
    mitigated: String?,
    page: String,
): Barrier? =
    when {
        mitigated.equals("challenge", ignoreCase = true) || "_cf_chl_opt" in page || "/cdn-cgi/challenge-platform/h/" in page -> Barrier.CHECK
        "cf-error-details" in page || "Attention Required! | Cloudflare" in page || Regex("""error code: 1\d{3}""").containsMatchIn(page) -> Barrier.BANNED
        else -> null
    }

/** What Cloudflare's page says of a refusal: its number where it has one, or else its headline. */
internal fun refusal(page: String): String =
    Regex("""(?:error code: |cf-error-code">)(1\d{3})""").find(page)?.let { "error ${it.groupValues[1]}" }
        ?: Regex("<title>([^<]{1,80})").find(page)?.groupValues?.get(1)?.trim()
        ?: "no reason given"

/** The part of a host name that is one site: `example.org` of `api.example.org`. */
internal fun site(host: String): String =
    HttpUrl
        .Builder()
        .scheme("https")
        .host(host)
        .build()
        .topPrivateDomain() ?: host

/**
 * The runtime's own handling of Cloudflare, with [Checks.notice] right inside it. Bears the same
 * name: the code extensions share finds it by that and moves it, or takes it out.
 */
internal class CloudflareInterceptor(
    private val runtimes: Interceptor,
) : Interceptor {
    override fun intercept(chain: Interceptor.Chain): Response =
        runtimes.intercept(
            object : Interceptor.Chain by chain {
                override fun proceed(request: Request): Response = Checks.notice(chain.proceed(request))
            },
        )
}

internal object Checks {
    private class Stopped(
        val address: HttpUrl,
        val at: Long,
    )

    /** The last address of each site a check stopped, by [site]. */
    private val stopped = ConcurrentHashMap<String, Stopped>()

    /** The browser each site's check was passed in: the clearance holds with its user agent only. */
    private val agents = ConcurrentHashMap<String, String>()
    private lateinit var file: Path

    /** Whether a solver is set: a check is then handed to it by the runtime, as before. */
    private var solved = false

    fun prepare(
        dataDir: Path,
        solver: Boolean,
    ) {
        solved = solver
        file = dataDir.resolve("web-view-agents.json")
        runCatching {
            if (Files.exists(file)) {
                Json.parseToJsonElement(Files.readString(file)).jsonObject.forEach { (site, agent) -> agents[site] = (agent as JsonPrimitive).content }
            }
        }.onFailure { System.err.println("the browsers that passed checks cannot be read, so those checks come again: ${it.message}") }
    }

    /**
     * Heard before the runtime's own handling of Cloudflare, which takes every 403 and 503
     * that passed through it for a check. A site's own answer is let through to the source.
     */
    fun notice(answer: Response): Response {
        if (answer.code != 403 && answer.code != 503) return answer
        if (answer.header("Server")?.startsWith("cloudflare", ignoreCase = true) != true) return answer
        val page = runCatching { answer.peekBody(PEEK).string() }.getOrDefault("")
        val barrier = barrier(answer.header("cf-mitigated"), page)
        // Without the name the runtime no longer takes it for a check.
        if (barrier == null) return answer.newBuilder().removeHeader("Server").build()
        val address = answer.request.url
        if (barrier == Barrier.CHECK) stopped[site(address.host)] = Stopped(address, System.currentTimeMillis())
        if (barrier == Barrier.CHECK && solved) return answer
        val cleared = answer.networkResponse?.request?.headers("Cookie").orEmpty().any { "$CLEARANCE=" in it }
        if (barrier == Barrier.BANNED) {
            System.err.println("Cloudflare refused a request to ${address.host}: ${refusal(page)}, ${if (cleared) "with" else "without"} a passed check")
        }
        answer.close()
        throw BarrierException(address, barrier, cleared)
    }

    /** The clearance of a passed check is sent with the user agent of the browser it was passed in. */
    fun dress(chain: Interceptor.Chain): Response {
        val asked = chain.request()
        val agent = if (agents.isEmpty()) null else agents[site(asked.url.host)]
        val clears = agent != null && asked.headers("Cookie").any { "$CLEARANCE=" in it }
        return chain.proceed(if (clears) asked.newBuilder().header("User-Agent", agent!!).build() else asked)
    }

    /** What a web view opens for [src]: the address a check stopped lately, or else its site. */
    fun opening(src: HttpSource): JsonObject {
        val home = src.baseUrl.toHttpUrlOrNull() ?: throw ApiError(422, "no_site", "This source has no site to open")
        val last = stopped[site(home.host)]?.takeIf { System.currentTimeMillis() - it.at < CHECKED_FOR_MS }
        val address = last?.address ?: home
        val agent = agents[site(address.host)]
        val held =
            Injekt.get<NetworkHelper>().cookieStore.getStoredCookies().filter {
                // A clearance of another browser, such as a solver's, would only be turned down.
                site(it.domain) == site(address.host) && (it.name != CLEARANCE || agent != null)
            }
        return buildJsonObject {
            put("address", address.toString())
            put("checked", last != null)
            put("ownHost", home.host)
            put("cookies", JsonArray(held.map(::cookieJson)))
        }
    }

    /** Takes what a web view brought back: the cookies of the source's site, and the browser they hold for. */
    fun handOver(
        src: HttpSource,
        body: JsonObject,
    ) {
        val home = src.baseUrl.toHttpUrlOrNull() ?: throw ApiError(422, "no_site", "This source has no site to open")
        val opened = body.str("address")?.toHttpUrlOrNull() ?: bad("address")
        val agent = body.str("agent") ?: bad("agent")
        // The page may have led elsewhere, to a sign-in for one. Only the source's own sites are kept.
        val sites = setOf(site(home.host), site(opened.host))
        val store = Injekt.get<NetworkHelper>().cookieStore
        val brought = (body["cookies"] as? JsonArray ?: bad("cookies")).mapNotNull { cookieFrom(it.jsonObject) }.filter { site(it.domain) in sites }
        brought.groupBy { it.domain }.forEach { (domain, cookies) ->
            store.addAll(HttpUrl.Builder().scheme("https").host(domain).build(), cookies)
        }
        val cleared = brought.filter { it.name == CLEARANCE }.map { site(it.domain) }.toSet()
        if (agent.isNotEmpty()) for (site in cleared) agents[site] = agent
        for (site in sites) stopped.remove(site)
        if (cleared.isNotEmpty()) save()
    }

    @Synchronized
    private fun save() {
        val part = file.resolveSibling("${file.fileName}.part")
        Files.writeString(part, buildJsonObject { agents.forEach { (site, agent) -> put(site, agent) } }.toString())
        Files.move(part, file, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
    }

    private const val PEEK = 64L shl 10
}

private fun cookieJson(c: Cookie): JsonObject =
    buildJsonObject {
        put("name", c.name)
        put("value", c.value)
        put("domain", if (c.hostOnly) c.domain else ".${c.domain}")
        put("path", c.path)
        put("secure", c.secure)
        put("httpOnly", c.httpOnly)
        // Seconds. Left out for a cookie that goes with the browser.
        if (c.persistent) put("expires", c.expiresAt / 1000)
    }

/** Null for a cookie the network stack has no form for. */
private fun cookieFrom(o: JsonObject): Cookie? =
    runCatching {
        val domain = o.str("domain")!!
        Cookie
            .Builder()
            .name(o.str("name")!!)
            .value(o.str("value")!!)
            .path(o.str("path") ?: "/")
            .apply {
                if (domain.startsWith(".")) domain(domain.drop(1)) else hostOnlyDomain(domain)
                (o["expires"] as? JsonPrimitive)?.longOrNull?.let { expiresAt(it * 1000) }
                if (o.bool("secure", false)) secure()
                if (o.bool("httpOnly", false)) httpOnly()
            }.build()
    }.getOrNull()
