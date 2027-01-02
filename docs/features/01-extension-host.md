# 01 — Extension host

Runs Mihon-compatible extensions for the Rust core. Lives in `mango-extension-host/`.

## Why a JVM

Extensions are compiled Kotlin. They call OkHttp, Jsoup, kotlinx.serialization and Android APIs. They cannot be parsed into data, and when this was built nothing in Rust could run them; now something does, see [Without Java](#without-java-2027-01-02). An existing open-source server already solved this with an Android compatibility layer; we take that part and nothing else.

## Facts (checked 2026-10)

- Store index is protobuf, `index.pb`, linked from the store's `repo.json` as `index_v2`.
  - Store: name=1, badgeLabel=2, signingKey=3, contact=4, extensionList=101, extensionListUrl=102.
  - Extension: name=1, packageName=2, resources=3, extensionLib=4, versionCode=5, versionName=6, contentWarning=7, sources=8.
  - Resources: apkUrl=1, iconUrl=2, jarUrl=501.
  - Source: id=1, name=2, language=3, homeUrl=4, mirrorUrls=5, message=7.
- The store tested against publishes a ready JVM `.jar` for each extension beside the APK, with a sha256 in `release-assets.json`. The Java host uses the JAR, and does not install an extension published as an APK alone.
- Extension API is `tachiyomix` 1.6, suspend-based: `getPopularManga`, `getLatestUpdates`, `getSearchManga`, `getMangaUpdate`, `getPageList`. Version 1.4 is still in use.
- Manifest keys: `tachiyomi.extension.class`, `tachiyomix.extensionLib`, `tachiyomix.contentWarning`, `tachiyomix.name`.
- Usage across 1,428 extensions (text search, approximate):

| Uses | Extensions |
|---|---|
| lib 1.6 / lib 1.4 | 1,381 / 47 |
| Own OkHttp interceptor | 279 |
| Preferences | 230 |
| Bitmap or Canvas (image descrambling) | 58, plus 3 shared themes |
| WebView | 39, plus 1 shared theme |
| JS engine | 10, plus 1 shared theme |

## How the runtime is taken

Not by copying source. The build downloads that server's release jar (named in the `Dockerfile` and `NOTICE`) at a pinned version and sha256, deletes the parts the host never touches, and ships the rest as `runtime.jar`. Our own code is one small jar beside it, with the Android classes the runtime leaves unfinished (see the last section). Apache PDFBox is a fourth jar, for sources whose chapters are PDFs.

- Removed: web server, GraphQL, databases, web UI, tray, Android framework resources. Of the embedded browser (JCEF) only the classes that drive it are in the jar. 183 MB becomes 135 MB. Until host 0.7.1 the JS engine (GraalVM) went too, and it was 99 MB. Bouncy Castle goes too, for its signed jar beside it (see below).
- Kept and used: Android compatibility layer, source API, network stack, extension loaders, config.
- Our code (`mango-extension-host/src/`) starts only that runtime and serves the protocol. It never starts that server.
- Upgrading the runtime is a version and hash bump in the `Dockerfile` (at the repository root since step 9; `--target host` builds the host alone, `--target jars` its jars), followed by the smoke test.
- Cost: our code calls the runtime's internals (`PackageTools`, `AndroidManifestParser`, `createAppModule`, `ServerConfig`). A new release of it can rename them; the smoke test catches that.
- The strip list is by trial: removing a package that something still references fails at start-up or on first use. Extend it only with the smoke test passing.

License: the runtime jar is MPL-2.0, some parts Apache-2.0. We ship it unmodified apart from deleted entries and point to its source tag. Twelve of its classes are in our own jar with methods added or replaced; `NOTICE` says which and where the additions are.

## Protocol (version 8, frozen)

The protocol is at version 8 (2026-12-30); each version after 3 has a section of its own below: 4 under "Install says what was asked for", 5 under "Filters", 6 under "A title's own address", 7 under "Install takes the checked file", 8 under "A site that asks for fewer requests". A change to it is a new version, made on both sides at once.

Version 3 (2026-10-11, host 0.5.0) changed one thing: preferences answer and take a change, where they were reserved; see below.

Version 2 (2026-10-10, host 0.2.0) changed one thing: the image call takes a cover address as well as a page. Version 1 had no way to ask for a cover, and a cover fetched as a page fails on sources that build page requests their own way (found with a real extension).

The contract is `mango-extension-host/protocol/openapi.yaml`. Changing a field or status code means a new protocol version. Summary:

Local HTTP, loopback only. The core passes a bearer token when it starts the host. JSON bodies; images are streamed raw. Source ids travel as strings.

The host implements everything below.

- `GET /health` — host version, protocol version, how many extensions and sources are loaded, memory
- `GET /extensions` · `POST /extensions/install` `{jar | url, sha256, pkg, versionCode}` · `DELETE /extensions/{pkg}`; a file that is an APK answers 501
- `GET /sources/{id}/filters` · `GET | PUT /sources/{id}/preferences`
- `POST /sources/{id}/popular | latest | search` `{page, query, filters}`
- `POST /sources/{id}/manga` `{manga, chapters, fetchDetails, fetchChapters}`
- `POST /sources/{id}/pages` `{chapter}`
- `POST /sources/{id}/image` `{page | cover}` — image bytes, fetched through the extension's own client
- `GET | POST /sources/{id}/web-view` · `POST /web-views` · `GET | POST | DELETE /web-views/{view}` · `GET /web-views/{view}/cookies` — a source's site in a browser (feature 16)

## Rules

- The host knows nothing about the library. It owns extension files, per-source preferences and the cookie jar.
- The core supervises it: start on first call, health ping, restart with backoff, per-call timeout, per-source concurrency cap, stop after an idle timeout.
- Verify sha256 and the store signing key before loading an extension.
- A web view's browser is not in the host: it is downloaded on first use; see below. The JS engine is in the jar and runs interpreted.
- JVM: class-data sharing and a capped heap; in the images a trimmed runtime (jlink), elsewhere the Java the machine has.

## Spike (first build step)

Bare JVM, vendored compat layer, one extension JAR. Call popular, manga and pages, then fetch one image.

Measure: cold start, time to first result, idle RSS, RSS with 10 and 20 sources loaded, size of jar plus runtime.

Pass: the host stays under 400 MB while awake, or we know exactly which part breaks that.

## Spike result (2026-10-10, Linux, in Docker) — passed

The spike's code is no longer in the repository; the host replaced it. It used the runtime's classes (release v2.4.2366) as a library and ran only the minimal start-up path (compat layer and dependency injection; no web server, database, GraphQL or WebView). One run per setting.

| Checkpoint | Default JVM | Tuned JVM |
|---|---|---|
| Host ready | 0.54 s, 110 MB | 0.33 s, 101 MB |
| 1 extension loaded (61 sources) | 172 MB | 154 MB |
| Popular, title, pages, one image read | works, 169 MB | works, 173 MB |
| 10 extensions (114 sources) | 182 MB | 175 MB |
| 20 extensions (262 sources) | 220 MB | 181 MB |

Tuned = `-XX:+UseSerialGC -Xmx256m -Xss512k -XX:TieredStopAtLevel=1`. Memory is resident set size.

Calls through a real extension: load 0.1 s, popular 0.4 s, details and chapters 0.9 s, one 7 MB image 0.5 s. The JAR's sha256 matched `release-assets.json`.

For comparison, the full server the runtime comes from sat at 1.05 GiB idle with 11 extensions.

What this settles:
- The "host awake under 400 MB" target holds with room to spare; about 180 MB is realistic.
- Start-up is fast enough to start the host on demand and stop it when idle.
- Extension JARs load directly. No dex2jar step was needed.

What it does not settle:
- Size of an extracted host jar. The spike ran against the full 183 MB server jar.
- WebView and JS-engine extensions; none were exercised.
- Windows and macOS. Not run yet.
- Long-running behavior: memory after hours of use, many concurrent calls.

## Host 0.1 result (2026-10-10) — passed on Linux and Windows

`smoke.py` against the real host over the protocol: install an extension from the store, popular, title, pages, image, search, then 20 extensions, then remove one.

| | Linux (Docker) | Windows (native Java) |
|---|---|---|
| Host up | 98 MB | not measured |
| After one full read | 163 MB | not measured |
| 20 extensions, 262 sources | 178 MB | 188 MB |
| Install (download, verify, load) | 1.0 s | 0.7 s |
| Popular / title / pages / 7 MB image | 0.5 / 1.0 / 0.2 / 0.5 s | 0.5 / 0.9 / 0.3 / 0.7 s |

No errors in the host log on either system.

What was open then has been done since, and is described below: filters, preferences, the web view, the JS engine, and a run through every extension of a public store. The image's size is in feature 09. Still open: macOS has not been run.

## Host 0.1.1 and the supervisor (2026-10-10)

The core's side is `mango-reader/src/host.rs`. It starts the host with a fresh token on a free port and waits for the line `MANGO_HOST_READY port=<n> protocol=<n> java=<version>`.

- Stop is by closing the host's stdin, not by a kill. The core sets `MANGO_HOST_WATCH_STDIN=1` and holds a pipe; the host exits when the pipe closes. Found on Windows: `java` on the PATH can be a launcher that runs the JVM as its own child, so a kill ends the launcher and leaves the JVM holding the extension files open. The pipe also ends the host when the core dies. A kill follows if the host has not gone after 5 s.
- Idle stop after 5 minutes by default. A ping every 15 s; two missed pings and the host is replaced.
- One crash is invisible to the caller, who gets a slower answer. A host that keeps dying is retried after 0.5, 1, 2 s and so on up to 30 s, and callers get `host_unavailable` meanwhile.
- The HTTP contract did not change. `smoke.py` passes on 0.1.1.

Still open:
- A failed update lost the old version: the host unloaded the installed jar before it had loaded the new one. Fixed 2026-11-14: the new jar is loaded first, and the installed one is let go only once it has loaded; a new jar that does not load is deleted and the installed version stays, with its sources.
- The host's `runtime` field reads `unknown` outside its own image.

## Cloudflare solver (2026-10-10, host 0.3.0)

A source that meets a Cloudflare check hands it to a FlareSolverr, or anything that answers like one. Mango does not run one: an admin gives its address under Settings, Sources (`GET | PUT /api/solver`, `{url, timeoutSecs}`; an empty address means none).

- The runtime already knows how: its network stack notices the check, asks the solver, keeps the cookie it gets and tries again. The host only switches that on.
- The core starts the host with `MANGO_HOST_SOLVER_URL` and `MANGO_HOST_SOLVER_TIMEOUT_SECONDS`. A change stops a running host, and the next call starts one that knows. The HTTP contract did not change: still protocol 2.
- Without a solver, such a source fails with the runtime's own message, as before.

Checked on Linux with `smoke.py`, which stands in for both a site that shows the check and the solver: the first call went through the solver once, the next went straight through on the kept cookie. The core's side (the setting is tidied, kept and taken away) is in the core's smoke test on Linux and Windows.

Not checked: a real FlareSolverr against a real Cloudflare check.

**When the solver is turned down (2026-10-29).** A site whose Cloudflare bans the solver's address made the solver answer 500, and the runtime kept only that status: the reader saw "HTTP error 500" under a Java class name. The host now finds that case in the failure's chain and says the site's Cloudflare check stopped the request and may be blocking the server. Any other error status a site answers reads "The site answered HTTP <n>". The protocol did not change.

**When the solver is shown no check (2026-12-30).** Some sites check the source and let the solver's browser in, which then has no cookie to hand on. The reader saw the name of a Java class; now it says what happened. A cover may only come from a public address or the source's own server, so the smoke test's stand-ins are the server of a second extension, `MANGO_SMOKE_SERVER_PKG`.

The core sends every 502 and 504 out as 503, same JSON body. A proxy in front (Cloudflare's, for one) replaced a 502's body with its own page, so a hosted reader saw only "Mango answered 502". The host still answers the core 502 and 504, as the protocol says.

Checked on Linux: the host's `smoke.py` has a third stand-in step where the solver turns a check down and the message is read back; the core's tests and `smoke.py` pass with the new status. Not checked: the answer through Cloudflare's proxy itself, until a hosted instance runs it.

## Proxy (2026-10-29)

Some sites turn away the address a server goes out from, a cloud host's for one, while they let others in. An admin can name a proxy the sources reach such sites through, under Settings, Sources (`GET | PUT /api/proxy`, `{url, sites, username, password}`).

- The address is `http://host:port` (CONNECT for HTTPS) or `socks5://host:port`. Empty: none.
- A SOCKS5 proxy can take a name and password (`username`, `password`), each one line of at most 255 bytes. An HTTP proxy cannot: the runtime's HTTP client answers no proxy's password question, while Java's SOCKS client asks the default authenticator, which the host sets to answer that proxy alone. A name or password in the address itself is refused. The password is kept in the settings as typed and never sent back: a read says `hasPassword`, and a password left empty keeps the one there for the same name. Until 2026-11-14 the general `GET /api/settings` still returned the stored proxy with its password (and `PUT /api/settings` could write `proxy` and `solver` past their checks); both keys are now left out of that read and refused by that write, so only their own routes handle them. No proxy keeps no name or password.
- `sites` are names such as `example.org`, each with its subdomains. The core tidies what is typed (a whole address, `*.`, capitals) down to the name. Empty: every site.
- The core starts the host with `MANGO_HOST_PROXY_URL`, `MANGO_HOST_PROXY_SITES` (comma-separated), `MANGO_HOST_PROXY_USERNAME` and `MANGO_HOST_PROXY_PASSWORD`. A change stops a running host, as the solver's does. The host sets Java's default proxy selector before the runtime builds its HTTP client, so every request a source makes asks it. This machine and the solver are always reached directly. Downloading an extension's file does not go through it.
- Who sets it is `MANGO_PROXY_SETTING`: `admin` (the default); `anyone`, every account, for whoever runs a Mango for each reader; or `off`, no one, and one set before stays saved but the host starts without it. `/api/health` says which as `proxySetting`, and the card in Settings shows for whoever may set it. Where a hosted reader's plan says `proxy: false` (`/api/plan`), the card is locked instead.
- Only a `socks5://` address brings up the name and password fields (or a name already kept, so it can be taken away).
- A proxy that does not answer reads "Could not reach the proxy at host:port".
- A SOCKS5 proxy that turns the name and password down reads "The proxy at host:port turned its name and password down"; one that wants them when none are set, "The proxy at host:port wants a name and password".
- The HTTP contract did not change.

Not covered: the solver keeps its own way out (the runtime sends it no proxy), so a site behind both a ban and a check still fails there. The web view's browser goes through the proxy since host 0.10.0 (feature 16).

Checked on Linux. Core tests check the tidying and what is refused; the core's `smoke.py` sets it, reads it back, has a bad one refused and a reader turned away. The host's `smoke.py` stands in for a proxy: a named site went through it, another went straight out. End to end, on a core with a real store and a real extension whose site turns the hosted instances away, behind a logging CONNECT proxy: popular, a cover, a title with its chapters, a chapter's pages and a page all came through, and every request went through the proxy (the site's API and its image host); a dead proxy answered 503 with the sentence above; a proxy for other sites left the source going out directly; taking it away worked. In a browser: the card loads the setting, shows why a value is refused, saves a tidied one that is still there after a reload, saves on Enter, and fits a phone; the source's page showed the proxy's sentence and, with the proxy taken away, its titles.

Name and password (2026-10-29), checked on Linux. Core tests check what is refused (an HTTP proxy with a name, a password with no name, too long, two lines) and that neither the debug form nor the answer holds the password; the core's `smoke.py` keeps one for a SOCKS proxy, keeps it for the same name when left empty and drops it for another. The host's `smoke.py` stands in for a SOCKS5 proxy that wants them: the host signed in with them, and a refused sign-in was told. End to end, the same extension behind a SOCKS5 proxy that wants a name and password: popular, a cover, a title, a chapter's pages and a page came through it, signed in each time; a wrong password, no name, and a SOCKS proxy that does not answer each gave 503 with their sentence. In a browser: an HTTP proxy with a name is refused with the reason; a SOCKS one is kept, the password field reads Kept after a reload, and saving other sites with it empty restarted the host, which signed in again; the card fits a phone.

## Web view (2026-10-11, host 0.4.0)

About 40 extensions open a web view. The runtime has one, built on a Chromium (JCEF from the JetBrains runtime) that draws without a window. The host keeps the classes that drive it (6 MB more in `runtime.jar`) and switches it on.

- The browser starts with the first web view a source opens, not with the host. The first time, the runtime downloads it into the host's data folder (`host/bin/kcef`, about 550 MB). A call that waits for the download runs into its time limit; the next one finds the browser there.
- It runs for as long as the host does, and stops with it. The host clears the lock a browser leaves behind when it was cut short, or the next one would refuse its profile.
- The core says whether to (`MANGO_HOST_WEBVIEW`), from `host.webview` / `MANGO_WEBVIEW`, on by default. The browser hangs without a display, so on Linux with no `DISPLAY` the core starts the host under `xvfb-run` when there is one, and otherwise leaves the web view off: such a source then answers that it is switched off. The runtime has none for macOS, so there it is off too. Without the web view Java runs headless, as before.
- The host, the browser and a lent display share a process group, so a host that has to be killed takes them along.
- `java -cp mango-host.jar:runtime.jar mango.host.MainKt check-webview` opens a page in a web view, runs a script in it and prints `MANGO_WEBVIEW_OK` or `MANGO_WEBVIEW_FAILED`. It serves nothing and needs no token.
- The HTTP contract did not change: still protocol 2.
- A person can open a source's site in it since host 0.10.0: feature 16.

Checked with `check-webview`: on Linux in a throwaway container with the libraries and a virtual display, inside the `full` image with its trimmed Java, and on Windows with Java 24. Each downloaded the browser (529 MB on Linux, 572 MB on Windows), loaded a page and got the script's answer back. A second start took 1.2 s on Linux. With the browser up, everything in the container together held about 920 MB, shared memory counted more than once. The whole smoke test of the core passes against the `full` image, where the host runs under `xvfb-run`.

Not checked: a real extension that opens a web view. None was looked for, so what such a source does with the page, its cookies and its script hooks is untried. The `full` image on arm64. The web view under a real desktop session on Linux.

Also in host 0.4.0: an installed extension's file gets a name of its own each time. Replacing the file of an extension that was loaded failed on Windows, where a loaded jar cannot be replaced, so an update there could not work. A file that could not be deleted yet is cleared at the next start.

## Preferences (2026-10-11, host 0.5.0, protocol 3)

`GET /sources/{id}/preferences` lists what a source lets its user set; `PUT` with `{position, key, value}` changes one entry and answers with the list as it is afterwards.

- The host has the source draw its preference screen, as it would on a phone, into the runtime's stand-in for Android's, and reads the entries off it: `switch`, `list`, `multi`, `text`, or `info` for one with nothing to set.
- The screen is drawn anew for each call, so nothing is kept between a read and a change. An entry is named by its place; the key goes along, and a change is refused when another entry is at that place by now.
- As on a phone, the source hears of a change first and may refuse it. Then the value is saved, and the extension's sources are made anew at their next call, because a source reads its preferences when it is made.
- The host keeps one set of preferences per source. Accounts that have the same extension share them.

Checked on Linux with `smoke.py` against a real extension: 12 entries of all four kinds read in 9 ms; a switch changed, the source still answered, the switch went back; a change with another entry's key was refused. Through the core on Linux and Windows by the core's smoke test, and each kind changed by hand in a browser.

Not checked: an extension whose screen changes between calls, and one that refuses a value.

## Install says what was asked for (2026-10-11, host 0.6.0, protocol 4)

`POST /extensions/install` takes `pkg` and `versionCode` beside `url` and `sha256`: the package the core asked the store for and the version the store lists. The host reads both from the file's manifest before it unloads anything, and answers 422 `bad_extension` when the file is another package or an older version. Both fields may be left out, as the host's own smoke test does.

## Filters (2026-10-12, host 0.7.0, protocol 5)

`GET /sources/{id}/filters` lists what a source's search can be narrowed by; `POST /sources/{id}/search` takes `filters`, a list of `{position, state}`.

- The kinds are those of the extension API: `header`, `separator`, `select`, `text`, `checkbox`, `tristate` (0 either way, 1 with it, 2 without it), `sort` (`{index, ascending}` or null) and `group`, which holds filters of its own.
- Nothing is kept between the read and the search, as the runtime's own server does it now: the source makes its list anew for each search, and the changes are set on that. A filter is named by its place; a group's state is the changes inside it. A place that is not there, or a state of the wrong kind, is refused with 400.
- A search without `filters` carries the source's list as the source makes it, where it carried an empty one. That is what Mihon-compatible apps hand a source, and what extensions are written against.

Checked on Linux with `smoke.py` against a real extension: 12 filters read in 4 ms, one of each kind it has set (checkbox, select, sort, tri-state) and searched by, with another list than without them; a change for a place that is not there was refused. Then one source from each of 19 extensions: 9 list filters, of every kind, and 10 have none. A search by filters answered on all but two, and those two are sources for a server of the reader's own, with no address set.

Not checked: a source whose list changes between the read and the search.

## BouncyCastle ciphers and the JS engine (2026-10-26, host 0.7.1)

Android ships BouncyCastle as a cipher provider, and some sources ask for ciphers only it has: Mangago decrypts its page list with `AES/CBC/ZEROBYTEPADDING`. Nothing registered the provider, so the call failed with "Cannot find any provider supporting …". The host now registers it in `initRuntime`.

Registering is not enough on Oracle's Java: it takes a cipher provider only from a jar signed for that, and the copy inside the runtime jar has lost its signature, so the same error stays. The host is therefore three jars: Bouncy Castle's own signed `bcprov.jar` (from Maven Central at a pinned version and sha256) sits beside the other two, `mango-host.jar` names it in its manifest's `Class-Path`, and the runtime jar's copy is removed. The core still passes two jars. The build stops unless every Bouncy Castle class in the runtime jar is in the signed jar byte for byte, so a runtime upgrade that brings another version says so.

Mangago then runs a script to find each scrambled page's key, so the JS engine is no longer stripped from the runtime jar. It runs interpreted on a stock JVM; its warning about that is switched off. Jars: 105 MB before, 145 MB now (135 MB runtime, 10 MB Bouncy Castle).

Checked, with the released 1.1.14 image failing the same way as the report: on Linux under Temurin, in the image under its own trimmed Java, and on Windows under Oracle Java 24 with the two jars the core passes, Mangago lists, reads chapters, gives a page list (50 pages, 40 of them scrambled) and serves the pages as JPEG, the same bytes everywhere. The tiles come back in order: the jump in pixel values at tile edges is 1.7 times that inside a tile, against 10.7 with the tiles shuffled. Oracle Java 24 refused the unsigned copy and takes the signed jar. The host smoke test and the core's smoke test against the image pass; a build with another Bouncy Castle version stops. Memory is as before for sources that run no script; after a Mangago read the host held 235 to 265 MB. The image is 632 MB.

Not checked: macOS, and arm64, which cannot be run here (its jars are the same files).

## Second class-data archive dropped (2026-10-26)

The trimmed Java carries two class-data archives, the second for heaps over 32 GB. The host's heap is capped at 256 MB, so the image now drops the second one (13 MB): 615 MB, from 632. Checked: Java in the image still starts with sharing on, the host builds its own archive on top, and the core's smoke test against the image passes.

## A title's own address (2026-10-28, host 0.8.0, protocol 6)

`/sources/{id}/manga` answers `webUrl` beside the title and its chapters: the title's page on the source's site, as the source itself makes it, or null when it cannot. The core keeps it in `manga.web_url` (migration 015) and the title page links to it. Before, the link was put together from the source's base address and the title's key, so it was missing where the key is not a path, and wrong where the key is a path other than the page's.

Checked: the smoke test against the real repository passes with the new jars; a MangaDex title got `https://mangadex.org/title/<id>/<slug>`, where the old link pointed at `/manga/<id>`.

## Done when

The core installs an extension from the store and reads a chapter through the host, on Linux and on Windows.

## Install takes the checked file (2026-11-15, host 0.9.0, protocol 7)

The core downloads an extension to check its hash and signature, and the host then downloaded it a second time. `/extensions/install` now takes `jar`, the file itself in base64, and the core sends the file it has just checked: one download, and the host loads exactly the bytes that were checked. The host still compares the file's sha256 with the one given. `url` is still taken when `jar` is left out, as the host's own smoke test does. Checked: the core's `smoke.py` against the real store on Linux (213 checks) and on Windows with Oracle's Java (212), and two accounts installing the same extension.

Since the same day the host writes the stack of a source call that failed in an unexpected way to its log, so a report says where it failed.

## Covers at public addresses only (2026-11-14)

A cover's address comes from the source's site and was fetched as given, with the source's client. It is now held to public addresses: the socket refuses to connect to this machine, a private network or a shared one, before anything is sent, after each redirect too, and for a name that resolves to such an address (`PublicSockets` in `Main.kt`). The source's own site is let through, since a source that reads a server on the owner's own network has its covers there, and so is the proxy the owner set. Checked on Linux: covers named at 127.0.0.1, 169.254.169.254 and 10.0.0.1 were refused with "Not a public address", and real covers still came.

## Whole pictures, and a list that survives (2026-12-24)

- **A picture is read in full before it is sent on**, up to 64 MB, and goes out with its length. It used to be passed on as it came in, and a source that broke off half way still ended as a complete answer: the core kept the cut page, in the page cache and in downloads, for good (reproduced on Java 24). Now such a page is an error and is asked for again.
- **`installed.json` is written beside its place and renamed into it.** If it cannot be read all the same, the host makes it anew from the jars it holds, rather than not starting. Installing and removing no longer write it at the same time.
- **A host that dies soon after it started counts as failed wherever that is noticed**, so the wait before the next start grows as it was meant to. Its child processes go with it.

Checked on Linux: `smoke.py` of the host and of the core; a picture cut off half way asked of eight sources, an error from each; and a list cut in half, after which the extension still answered.

## A site that asks for fewer requests (2026-12-30, host 0.10.0, protocol 8)

A site that answers 429 is left alone for a while. A reader reported a source that answered 429 for hours: Mango had not remembered the refused page list, so every picture of an open chapter asked for it again, 42 times in 21 seconds, which keeps a site's limit from ever running out.

- The host answers `retryAfter`, the seconds of the site's `Retry-After` header, as a number or a date. A source never sees that header: the runtime closes a failed answer and keeps only its status. The host listens in the runtime's own client, from which every source builds its own.
- The core (`host.rs`, `Rest`) leaves the source alone for that long, up to an hour; without the header for 30 seconds, then 1, 2 and 5 minutes when it is refused again. The wait is the site's, so all accounts share it. Calls made meanwhile are answered at once, with how long is left, and never reach the site. A success ends it, and 15 quiet minutes start the count again.
- Only page lists wait. A search, a list or a title someone asks for by hand still goes to the site.
- The last page list of a chapter is kept beside its pages (`list.json`), and used while the source cannot give a new one: the pictures are mostly on another server than the list.
- Downloads of a source at rest are held, and use up none of a chapter's tries.
- The log names the source and what was asked of it: `a source failed: <name> (<language>, <id>), page list of <chapter>: ...`, with every cause of the failure and without the frames that are the same each time.

Checked with a stand-in source that always answers 429, a chapter opened before and one never opened, and with the reported extension itself against its site.

## Android classes the runtime leaves unfinished (2026-12-30, host 0.10.0)

Some of the runtime's Android classes only throw, or lack methods. All 1,840 extensions of a public store were tried to find which ones matter: installed, then filters, settings, popular, latest, search, a title, its pages, one page and a cover, each in a shut-in container. Every extension's calls were also compared with what the runtime has, which finds the gaps no site can show.

- `mango-extension-host/android/add` holds whole classes: `RectF`, `Path`, `Matrix`, `Point`, color filters, `SpannableString` and its spans, `PdfRenderer`, `LocaleList`, and the text sorting and searching of `android.icu`, which the runtime carries under another name.
- `mango-extension-host/android/patch` holds methods merged into the runtime's own `Canvas`, `Paint`, `Bitmap`, `Typeface`, `Rect`, `TextLine` and two settings classes by `Merge.java` during the build. Nothing of the runtime's source is copied. Both kinds go into `mango-host.jar`, which comes first on the class path.
- Wrong before, not only missing: `Canvas.rotate` took degrees for radians, outlined text used another layout than the filled text, and font measures had the wrong sign.
- The web view, with the same kind of patch on the runtime's `KcefWebViewProvider` and two classes inside it:
  - A script given to a page got the word `return` before it, so one made of statements never ran, and one without a value never answered; the extension waited until its time was up. The browser's own `Runtime.evaluate` runs it now, and the answer is JSON, or `null`, as on a phone.
  - A page's start and end were told for every frame inside it too, and with no address when the browser had let go of the frame by then, which stopped the extension's own code. Only the page itself counts now, and its address is kept.
  - Every script and picture of a page was marked as a request for the page itself (`isForMainFrame`). Only the page's document is now.
- A script a source runs itself gets a thread with a 16 MB stack (`DeepScript`). The host's own threads have 512 KB, to spare memory, and some sites' scripts overflowed that.
- `Check.java` draws with them and compares pixels, and runs a few scripts; the build stops when one is wrong.
- After a runtime upgrade the build stops if a method a patch stands on is gone. A patch the runtime has made unnecessary can be deleted.

Fixed by it: sources that draw text on their pages, that turn or mirror the tiles of a scrambled page, whose chapters are PDFs, and that take a key or a page list from a web view. JPEG 2000 and JBIG2 pictures inside a PDF stay blank.

Not covered: what needs a real screen (dialogs, a view drawn to a picture), video frames, and Cronet, the browser's network library, which a few extensions load as a file of their own.

All 1,840 were then tried again through Mango itself, in the finished image, as a reader would: store, install with its signature check, search, title, chapter, page, cover, remove. Every one installs.

## Pages that need much memory (2026-12-30, host 0.10.0)

A source that draws on its pages, or puts their parts in order, holds each one unpacked a few times over. A long strip takes 100 MB and more that way, and the host's heap is 256 MB, so with four to six pages asked for at once some failed with "Java heap space".

- A page that failed for lack of memory is fetched again when the others are done, with new ones held back meanwhile. From then on that source's pages go one after another, until the host starts again. Other sources are not slowed.
- It waits 15 seconds at most for the others, so a page that hangs does not hold up the rest.
- A page too large even alone says so: "This needs more memory than the extension host has."

Checked against seven such sources with six pages at once and an empty page cache: 71 of 71 came, five of them on the second try. Before, with four at once, half the pages of two of them failed.

## The Java it runs on (2027-01-01)

The images carry a current Java. Everywhere else the host runs on the reader's own (`MANGO_JAVA`, or `java` on the `PATH`), 21 or newer, and nothing looked at how old that was. On 2026-11-17 Java fixed a hole that lets a prepared Base64 text write past its memory (CVE-2026-114938), on x86-64 processors with AVX-512 VBMI. Sources decode what sites send them, so this is for a site to use.

- **Mango did not reach it as shipped.** The faulty code is made by Java's second compiler, which the default `jvm_args` leave off (`-XX:TieredStopAtLevel=1`). Someone's own `jvm_args` may turn it on. So every start now ends with `-XX:-UseBASE64Intrinsics`, after those, whatever Java it is: decoding then takes the plain way.
- **An old Java is told of.** The host says its Java's version on the ready line, which is no part of the HTTP contract. The core (`outdated` in `host.rs`) compares it with the first release that has the fixes of that day: 21.0.13.1, 25.0.5.1 and 27.0.1.1. Java 22, 23, 24 and 26 get no fixes any more. What is wrong goes to the log once, to `GET /api/health` as `host.java` (`{version, outdated}`), and to an admin under Settings, About. Nothing is refused: the old Java goes on working.
- The same day's other fixes, in TLS for one, have no switch. Only the newer Java has them.

Checked by unit tests (versions of every line; a stand-in for Java that writes down what it was started with, after flags that ask for the faulty code) and `e2e/releases.spec.ts`. Both smoke tests pass on Linux, in the image and on Windows; Windows had Java 24, which was told of once in the log while extensions went on working. The real Java process had the flag last on its command line on both. The hole itself was not tried out.

## Without Java (2027-01-02)

`MANGO_EXTENSIONS=native` (`host.runtime`) runs extensions in Mango's own program, with no Java on the machine. Going back is the same setting, at any time.

Left out, the setting follows what Mango came with. Where the Java host lies beside the program, or `MANGO_HOST_DIR` names a folder for it, it is `java`. Where there is none, as in the light build ([09](09-packaging-auth.md)), it is `native`, and the log says so at the start.

**How it works**

- `mango extensions` is the host: a process of its own, started, watched and stopped as the Java one is, with the same contract (protocol 8). An extension is other people's code, and what goes wrong in it does not take Mango along. Code: `mango-reader/src/extensions/`.
- It reads the published APK as it is and runs its code in an interpreter. Nothing is built or converted per extension. The interpreter is a package of its own, [mango-ext-runtime](https://github.com/apixelsnet/mango-ext-runtime), pinned to a commit in `Cargo.toml`.
- The core checks the APK's signature (scheme v2) against the repository's key, as it checks a JAR's.
- An extension reaches files only in its own memory, and only public addresses or the host of the address in its own settings. One copy of it may hold 384 MB. Up to four run side by side; the spare ones close after 30 seconds, the last after five minutes.
- Its files are in `extensions/` in the data directory: `installed.json`, `files/` (the APKs), `settings/`, `cookies.json`.

**Changing over**

- What the other runtime has is installed again from its repository, in the background, and only when the same key signed it. What cannot be brought over stays in the list and is tried again later.
- Settings, sign-ins and cookies are taken from the Java host once, the first time. After that each runtime keeps its own: a setting changed under one is not changed under the other.
- Nothing is taken out of `host/`, so the way back finds everything as it was. Settings do not go from native to Java: who began with the light build gets the extensions there, with their settings as new.

**What it does not do**

- No web view of its own. Sources that open a browser by themselves (40 of 1,841) say "This source needs the web view". For a site that checks who is asking, another Mango's browser works (`MANGO_WEBVIEW_URL`, feature 16).
- A few sources keep lists so long that they need more than 384 MB (four found), load more code while they run, or call something that is still missing. The message says which.

**Measured** on Linux, 25 extensions used one after another, both hosts side by side

| | Java | Native |
|---|---|---|
| Memory of the host, 25 extensions in use | 309 MB | 85 MB |
| Memory right after 20 installs | | 100 MB |
| Install | 0.60 s | 0.34 s |
| Popular list | 0.94 s | 0.84 s |
| Search | 0.74 s | 1.18 s |
| Title with chapters | 0.90 s | 0.84 s |

The middle one of each, and mostly the site's own time. Interpreted code is slower, which shows in searches. A source with a very long list can take the host to 1 GB for a moment, with several copies at work.

**Checked**

- All 1,841 extensions of a public repository were installed and taken through a list, a title, a chapter and a page with the runtime alone. 97 in 100 of the page lists that came under Java came here too, before the last missing calls were added. Each of the 1,842 published APKs passes the signature check, and is refused after one changed bit.
- 47 of them through two Mangos at once, one on each runtime, comparing every answer. 39 gave the same on both, or failed on both for the site's sake. Two differ in line ends or an empty field of a title, two in the bytes or the format of a picture. The four with too long lists fail.
- The change over and back on a data folder with 48 extensions: the list, all settings of 104 sources, a title of the library and every cookie still valid came along (20 s), and Java found its own as it left them.
- Both smoke tests pass on Linux and on Windows. In a browser, at 1280 and 390 pixels: installing, removing, a source's settings, a source, a title, reading, and what a source that cannot work says.
