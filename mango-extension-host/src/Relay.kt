// The way out of the browser.
//
// Whoever uses a web view steers a browser that runs on this server. All it asks for goes
// through a relay on this machine, which connects to public addresses only: the name is
// looked up here and the address found is the one connected to, so a name cannot lead to
// the network the server is in. The relay also takes the sources' proxy, with its name and
// password, which the browser itself could not sign in to.
//
// The browser is told of the relay as it starts, so every web view goes through it, those
// the sources open by themselves too. One that a person uses signs in to the relay with a
// key of its own, and is held to what was agreed on for it.

package mango.host

import java.io.BufferedInputStream
import java.io.IOException
import java.io.InputStream
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.URI
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors

private const val CONNECT_MS = 15_000

/** The largest head of a request or an answer that is read, in bytes. */
private const val MAX_HEAD = 64 shl 10

/** A proxy the sources go through, for all sites or those named. */
internal class Upstream(
    address: String,
    private val sites: List<String>,
    private val username: String,
    private val password: String,
) {
    private val at = URI(address)
    val host: String = at.host ?: throw IOException("The proxy's address has no host")
    private val port = at.port.takeIf { it > 0 } ?: 80

    fun carries(name: String): Boolean = sites.isEmpty() || sites.any { name == it || name.endsWith(".$it") }

    fun connect(
        name: String,
        to: Int,
        publicOnly: Boolean,
    ): Socket {
        val found = InetAddress.getAllByName(host).firstOrNull { !publicOnly || isPublic(it) } ?: throw IOException("The proxy is not at a public address")
        val socket = Socket()
        try {
            socket.connect(InetSocketAddress(found, port), CONNECT_MS)
            socket.soTimeout = CONNECT_MS
            if (at.scheme == "http") tunnel(socket, name, to) else socks(socket, name, to)
            socket.soTimeout = 0
            return socket
        } catch (e: Throwable) {
            socket.close()
            throw e
        }
    }

    private fun tunnel(
        socket: Socket,
        name: String,
        to: Int,
    ) {
        socket.getOutputStream().write("CONNECT $name:$to HTTP/1.1\r\nHost: $name:$to\r\n\r\n".encodeToByteArray())
        val said = readHead(socket.getInputStream())?.lineSequence()?.first().orEmpty()
        if (said.split(' ').getOrNull(1) != "200") throw IOException("The proxy answered: $said")
    }

    /** RFC 1928, with the name and password of RFC 1929 when there are any. */
    private fun socks(
        socket: Socket,
        name: String,
        to: Int,
    ) {
        val out = socket.getOutputStream()
        val from = socket.getInputStream()

        fun read(n: Int): ByteArray = from.readNBytes(n).also { if (it.size < n) throw IOException("The proxy hung up") }
        val signsIn = username.isNotEmpty()
        out.write(byteArrayOf(5, 1, if (signsIn) 2 else 0))
        if (read(2)[1].toInt() != (if (signsIn) 2 else 0)) throw IOException("The proxy wants another way to sign in")
        if (signsIn) {
            val who = username.encodeToByteArray()
            val word = password.encodeToByteArray()
            out.write(byteArrayOf(1, who.size.toByte()) + who + byteArrayOf(word.size.toByte()) + word)
            if (read(2)[1].toInt() != 0) throw IOException("The proxy turned its name and password down")
        }
        val asked = name.encodeToByteArray()
        out.write(byteArrayOf(5, 1, 0, 3, asked.size.toByte()) + asked + byteArrayOf((to shr 8).toByte(), to.toByte()))
        val answer = read(4)
        if (answer[1].toInt() != 0) throw IOException("The proxy could not reach the site (${answer[1]})")
        // The address it goes out from, which is of no use here.
        when (answer[3].toInt()) {
            1 -> read(4)
            4 -> read(16)
            else -> read(read(1)[0].toInt() and 0xff)
        }
        read(2)
    }
}

/** Everything up to the empty line, byte by byte so that nothing after it is taken. Null when it ends before. */
private fun readHead(from: InputStream): String? {
    val head = StringBuilder()
    while (!head.endsWith("\r\n\r\n")) {
        val byte = from.read()
        if (byte < 0 || head.length >= MAX_HEAD) return null
        head.append(byte.toChar())
    }
    return head.toString()
}

/** The first line and headers of a plain request as the site itself is sent it, for one answer. */
internal fun forSite(head: String): String {
    val lines = head.trimEnd().split("\r\n")
    val (method, target, version) = lines[0].split(' ', limit = 3)
    val address = URI(target)
    val path = address.rawPath.orEmpty().ifEmpty { "/" } + (address.rawQuery?.let { "?$it" } ?: "")
    val kept = lines.drop(1).filterNot { it.startsWith("connection:", true) || it.startsWith("proxy-", true) }
    return (listOf("$method $path $version") + kept + "Connection: close").joinToString("\r\n", postfix = "\r\n\r\n")
}

/** What one web view, or all those of the sources, may reach, and how. */
internal class Way(
    /** Reached wherever it is: a source may read a server on the owner's own network. */
    val own: (String) -> Boolean,
    val upstream: Upstream?,
    /** The proxy must be at a public address too: it was named by someone else than this server's owner. */
    val foreign: Boolean = false,
)

internal object Relay {
    private const val REALM = "mango"
    private val ways = ConcurrentHashMap<String, Way>()

    /** The sites web views are about to open. The first call for one is asked for its key; the browser then sends it along each time. */
    private val expected = ConcurrentHashMap<String, String>()

    /** The way of the web views the sources open. Null where there are none: then everyone needs a key. */
    @Volatile private var sources: Way? = null
    private lateinit var door: ServerSocket

    // Threads that cost next to nothing: a page opens dozens of connections, which mostly wait.
    private val workers = Executors.newVirtualThreadPerTaskExecutor()

    /** Opens the relay, once, and says what the browser is to be told: its address. */
    @Synchronized
    fun start(sources: Way?): String {
        this.sources = sources
        if (!::door.isInitialized) {
            door = ServerSocket(0, 128, InetAddress.getLoopbackAddress())
            workers.execute {
                while (true) {
                    val caller = runCatching { door.accept() }.getOrNull() ?: break
                    workers.execute { caller.use { runCatching { serve(it) } } }
                }
            }
        }
        return "http://127.0.0.1:${door.localPort}"
    }

    /** Lets a web view through that is about to open [address]. */
    fun admit(
        key: String,
        address: String,
        way: Way,
    ) {
        ways[key] = way
        expected[key] = hostOf(URI(address))
    }

    fun dismiss(key: String) {
        ways.remove(key)
        expected.remove(key)
    }

    fun asks(realm: String?) = realm == REALM

    private fun hostOf(address: URI) = address.host.orEmpty().trim('[', ']').trimEnd('.').lowercase()

    private fun serve(caller: Socket) {
        caller.tcpNoDelay = true
        val from = BufferedInputStream(caller.getInputStream())
        val head = readHead(from) ?: return
        val (method, target) = head.substringBefore("\r\n").split(' ')
        val tunnel = method == "CONNECT"
        val address = URI(if (tunnel) "https://$target" else target)
        val host = hostOf(address).ifEmpty { return }
        val key = keyIn(head)
        val way =
            if (key != null) {
                expected.remove(key)
                ways[key] ?: return say(caller, "403 Forbidden")
            } else {
                sources?.takeUnless { host in expected.values } ?: return say(caller, "407 Proxy Authentication Required", "Proxy-Authenticate: Basic realm=\"$REALM\"\r\n")
            }
        val site =
            try {
                reach(way, host, address.port.takeIf { it > 0 } ?: if (tunnel) 443 else 80)
            } catch (e: IOException) {
                return say(caller, "502 Bad Gateway")
            }
        site.use {
            if (tunnel) {
                caller.getOutputStream().write("HTTP/1.1 200 OK\r\n\r\n".encodeToByteArray())
            } else {
                site.getOutputStream().write(forSite(head).toByteArray(Charsets.ISO_8859_1))
            }
            // Either side may be done sending while the other still is.
            val up = workers.submit { runCatching { from.transferTo(site.getOutputStream()) }.also { runCatching { site.shutdownOutput() } } }
            runCatching { site.getInputStream().transferTo(caller.getOutputStream()) }
            runCatching { caller.shutdownOutput() }
            // A plain request has one answer; the browser would keep the connection for the next.
            if (!tunnel) runCatching { caller.close() }
            up.get()
        }
    }

    private fun say(
        caller: Socket,
        status: String,
        more: String = "",
    ) = caller.getOutputStream().write("HTTP/1.1 $status\r\n${more}Content-Length: 0\r\nConnection: close\r\n\r\n".encodeToByteArray())

    private fun reach(
        way: Way,
        host: String,
        port: Int,
    ): Socket {
        val written = host.first().isDigit() || ':' in host
        if (way.upstream != null && way.upstream.carries(host)) {
            if (written && !isPublic(InetAddress.getByName(host))) throw IOException("Not a public address")
            return way.upstream.connect(host, port, way.foreign)
        }
        val own = way.own(host)
        val found = InetAddress.getAllByName(host).filter { own || isPublic(it) }
        var why = IOException("Not a public address")
        for (address in found.take(4)) {
            val socket = Socket()
            try {
                socket.tcpNoDelay = true
                socket.connect(InetSocketAddress(address, port), CONNECT_MS)
                return socket
            } catch (e: IOException) {
                socket.close()
                why = e
            }
        }
        throw why
    }
}

/** The key a web view signed in with: the password of its `Proxy-Authorization`. */
internal fun keyIn(head: String): String? =
    head
        .lineSequence()
        .firstOrNull { it.startsWith("proxy-authorization: basic ", ignoreCase = true) }
        ?.substring("proxy-authorization: basic ".length)
        ?.trim()
        ?.let { runCatching { Base64.getDecoder().decode(it).decodeToString().substringAfter(':') }.getOrNull() }
