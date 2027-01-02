#!/usr/bin/env python3
"""Smoke test for a running extension host.

    python3 smoke.py http://127.0.0.1:<port> <token> [solver address]

Installs a real extension from an extension store, reads one page through it,
then loads more extensions and reports the host's memory.

The store and the extension are not named here. They come from the environment:

    MANGO_SMOKE_STORE  the address of a file in a Mihon-compatible extension store,
                       such as its repo.json or its index.pb
    MANGO_SMOKE_PKG    the package of an extension in that store
    MANGO_SMOKE_SERVER_PKG
                       the package of another in that store, for a server of one's own,
                       whose address is a setting; without it, nothing is checked about
                       a site that asks for fewer requests, nor with a solver

With MANGO_SMOKE_APK set, the host is the one without Java (`mango extensions`), which
takes an extension's Android package where the other takes its jar.

With a solver address, which must be the one the host was started with
(MANGO_HOST_SOLVER_URL) and on this machine, it stands in for that solver and for a
site behind a Cloudflare check, and has a source fetch a picture from the site.

With MANGO_SMOKE_PROXY_PORT set, the host must have been started with
MANGO_HOST_PROXY_URL=http://127.0.0.1:<that port> and
MANGO_HOST_PROXY_SITES=proxied.example: it stands in for that proxy and checks that
the named site goes through it and another does not.

With MANGO_SMOKE_SOCKS_PORT set, the host must have been started with
MANGO_HOST_PROXY_URL=socks5://127.0.0.1:<that port>, MANGO_HOST_PROXY_SITES=proxied.example,
MANGO_HOST_PROXY_USERNAME=smoke and MANGO_HOST_PROXY_PASSWORD=smoke-secret: it stands in
for that proxy, checks the host signs in to it, and that a refused sign-in is told.

With MANGO_SMOKE_WEB_VIEW set, the host must have been started with MANGO_HOST_WEBVIEW=1
and MANGO_SMOKE_SERVER_PKG be set, without a solver: a check is passed in a web view, in
the browser itself, which is downloaded if it is not there yet.
"""
import hashlib
import http.server
import json
import os
import sys
import threading
import time
import urllib.request

try:
    # The folder the store's files are in: the address given, without the file.
    STORE = os.environ["MANGO_SMOKE_STORE"].rsplit("/", 1)[0]
    TEST_PKG = os.environ["MANGO_SMOKE_PKG"]
except KeyError as missing:
    sys.exit(f"Set {missing.args[0]}: the top of this file says what goes in it.")

SERVER_PKG = os.environ.get("MANGO_SMOKE_SERVER_PKG")
FILE = "apkUrl" if os.environ.get("MANGO_SMOKE_APK") else "jarUrl"
base, token = sys.argv[1].rstrip("/"), sys.argv[2]
solver = sys.argv[3].rstrip("/") if len(sys.argv) > 3 else None


def call(method, path, body=None, raw=False):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(base + path, data=data, method=method)
    req.add_header("Authorization", "Bearer " + token)
    start = time.time()
    try:
        with urllib.request.urlopen(req, timeout=180) as res:
            payload = res.read()
    except urllib.error.HTTPError as err:
        payload = err.read()
        print(f"  {method} {path} -> HTTP {err.code}: {payload[:300].decode(errors='replace')}")
        raise
    ms = int((time.time() - start) * 1000)
    return (payload if raw else json.loads(payload)), ms


def fetch(url):
    with urllib.request.urlopen(url, timeout=60) as res:
        return json.loads(res.read())


def health(label):
    h, _ = call("GET", "/health")
    print(f"{label:<34} rss={h['rssMb']} MB  extensions={h['loadedExtensions']}  sources={h['loadedSources']}")
    return h


health("host up")

index = fetch(STORE + "/index.json")["extensionList"]["extensions"]
hashes = fetch(STORE + "/release-assets.json")
by_pkg = {e["packageName"]: e for e in index}


def install(pkg):
    url, listed = by_pkg[pkg]["resources"][FILE], hashes.get(pkg)
    if FILE == "jarUrl" and isinstance(listed, dict) and listed.get("jar"):
        sha256 = listed["jar"]["sha256"]
    else:
        # Not every store publishes the hashes of its files.
        with urllib.request.urlopen(url, timeout=60) as res:
            sha256 = hashlib.sha256(res.read()).hexdigest()
    return call("POST", "/extensions/install", {"url": url, "sha256": sha256})


ext, ms = install(TEST_PKG)
print(f"installed {ext['name']} {ext['versionName']} ({len(ext['sources'])} sources) in {ms} ms")
source = next((s for s in ext["sources"] if s["lang"] == "en"), ext["sources"][0])
sid = source["id"]

popular, ms = call("POST", f"/sources/{sid}/popular", {"page": 1})
print(f"popular: {len(popular['mangas'])} titles in {ms} ms")

cover, ms = call("POST", f"/sources/{sid}/image", {"cover": popular["mangas"][0]["thumbnailUrl"]}, raw=True)
print(f"cover: {len(cover)} bytes in {ms} ms")

update, ms = call("POST", f"/sources/{sid}/manga", {"manga": popular["mangas"][0]})
print(f"title: {len(update['chapters'])} chapters in {ms} ms")

pages = []
for chapter in update["chapters"][-5:]:
    result, ms = call("POST", f"/sources/{sid}/pages", {"chapter": chapter})
    pages = result["pages"]
    if pages:
        print(f"pages: {len(pages)} in {ms} ms")
        break

if pages:
    image, ms = call("POST", f"/sources/{sid}/image", {"page": pages[0]}, raw=True)
    print(f"image: {len(image)} bytes in {ms} ms")

found, ms = call("POST", f"/sources/{sid}/search", {"page": 1, "query": "one"})
print(f"search: {len(found['mangas'])} titles in {ms} ms")

# What the search can be narrowed by: read the list, set one filter of each kind it has,
# search by them alone, and see that a change for a place that is not there is refused.
filters, ms = call("GET", f"/sources/{sid}/filters")
filters = filters["filters"]


def kinds(items):
    return {f["type"] for f in items} | {k for f in items if f["type"] == "group" for k in kinds(f["filters"])}


def changes(items, done):
    out = []
    for position, f in enumerate(items):
        kind = f["type"]
        if kind == "group":
            inner = changes(f["filters"], done)
            if inner:
                out.append({"position": position, "state": inner})
            continue
        if kind in done or kind in ("header", "separator") or (kind in ("select", "sort") and len(f["values"]) < 2):
            continue
        done.add(kind)
        state = {
            "checkbox": lambda: not f["state"],
            "tristate": lambda: 1,
            "text": lambda: "",
            "select": lambda: (f["state"] + 1) % len(f["values"]),
            "sort": lambda: {"index": len(f["values"]) - 1, "ascending": not (f["state"] or {}).get("ascending", False)},
        }[kind]()
        out.append({"position": position, "state": state})
    return out


print(f"filters: {len(filters)} in {ms} ms ({', '.join(sorted(kinds(filters)))})")
if filters:
    tried = set()
    narrowed, ms = call("POST", f"/sources/{sid}/search", {"page": 1, "query": "", "filters": changes(filters, tried)})
    plain, _ = call("POST", f"/sources/{sid}/search", {"page": 1, "query": ""})
    same = [m["url"] for m in narrowed["mangas"]] == [m["url"] for m in plain["mangas"]]
    print(f"search by filters ({', '.join(sorted(tried))}): {len(narrowed['mangas'])} titles in {ms} ms, {'the same list as' if same else 'another list than'} without them")
    try:
        call("POST", f"/sources/{sid}/search", {"page": 1, "query": "", "filters": [{"position": len(filters), "state": True}]})
        sys.exit("FAIL: a filter that is not there was taken")
    except urllib.error.HTTPError:
        print("a filter that is not there is refused, as expected")
else:
    print("no filters on this source to try")

health("after one full read")

# An update replaces an extension that is loaded. Its sources must answer afterwards.
again, ms = install(TEST_PKG)
popular, _ = call("POST", f"/sources/{sid}/popular", {"page": 1})
print(f"installed again over itself in {ms} ms, popular: {len(popular['mangas'])} titles")

# What a source lets its user set: read it, change one entry, see that it stuck and
# that the source still answers, then put it back.
prefs, ms = call("GET", f"/sources/{sid}/preferences")
prefs = prefs["preferences"]
print(f"preferences: {len(prefs)} in {ms} ms ({', '.join(sorted({p['type'] for p in prefs}))})")
pick = next((p for p in prefs if p["enabled"] and p["visible"] and p["key"] and p["type"] == "switch"), None)
if pick:
    change = {"position": pick["position"], "key": pick["key"]}
    after, ms = call("PUT", f"/sources/{sid}/preferences", {**change, "value": not pick["value"]})
    got = after["preferences"][pick["position"]]["value"]
    popular, _ = call("POST", f"/sources/{sid}/popular", {"page": 1})
    print(f"preference {pick['key']}: {pick['value']} -> {got} in {ms} ms, popular: {len(popular['mangas'])} titles")
    if got == pick["value"]:
        sys.exit("FAIL: the preference did not change")
    back, _ = call("PUT", f"/sources/{sid}/preferences", {**change, "value": pick["value"]})
    if back["preferences"][pick["position"]]["value"] != pick["value"]:
        sys.exit("FAIL: the preference did not change back")
    try:
        call("PUT", f"/sources/{sid}/preferences", {**change, "key": "not-" + pick["key"], "value": True})
        sys.exit("FAIL: a change meant for another entry was taken")
    except urllib.error.HTTPError:
        print("a change for an entry that moved is refused, as expected")
else:
    print("no switch among them to try a change on")


class Busy(http.server.BaseHTTPRequestHandler):
    """A site that asks for fewer requests, and says for how long at one address."""

    waits = {"/90": "90"}

    def log_message(self, *args):
        pass

    def do_GET(self):
        self.send_response(429)
        if self.path in self.waits:
            self.send_header("Retry-After", self.waits[self.path])
        self.send_header("Content-Length", "0")
        self.end_headers()


if SERVER_PKG:
    busy = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Busy)
    threading.Thread(target=busy.serve_forever, daemon=True).start()
    # A cover may only come from a public address or from the source's own server, so that is what the stand-ins are.
    own = install(SERVER_PKG)[0]["sources"][0]["id"]
    prefs, _ = call("GET", f"/sources/{own}/preferences")
    at = next(n for n, p in enumerate(prefs["preferences"]) if "address" in (p.get("title") or "").lower())
    change = {"position": at, "key": prefs["preferences"][at]["key"], "value": f"http://127.0.0.1:{busy.server_port}"}
    call("PUT", f"/sources/{own}/preferences", change)
    for wait in ("90", "unsaid"):
        req = urllib.request.Request(base + f"/sources/{own}/image", data=json.dumps({"cover": f"http://127.0.0.1:{busy.server_port}/{wait}"}).encode(), method="POST")
        req.add_header("Authorization", "Bearer " + token)
        try:
            urllib.request.urlopen(req, timeout=60)
            sys.exit("FAIL: a picture came from a site that answered 429")
        except urllib.error.HTTPError as err:
            said = json.loads(err.read())["error"]
            if err.code != 502 or "429" not in said["message"] or said.get("retryAfter") != (90 if wait == "90" else None):
                sys.exit(f"FAIL: a site that asks for fewer requests answered HTTP {err.code}: {said}")
    print("a site that asks for fewer requests is told as one, with how long it wants")

    PNG = b"\x89PNG\r\n\x1a\n" + bytes(48)

    class Guarded(http.server.BaseHTTPRequestHandler):
        """A site behind Cloudflare: a check on one part of it, a ban on another, a refusal of its own on a third."""

        def log_message(self, *args):
            pass

        def version_string(self):
            return "cloudflare"

        def do_GET(self):
            passed = "cf_clearance=person" in self.headers.get("Cookie", "") and self.headers.get("User-Agent") == Guarded.agent
            status, kind, body = 403, "text/html", b"<title>Members only</title>"
            if self.path.startswith("/checked"):
                body = b"""<title>Just a moment...</title><script>window._cf_chl_opt={}</script>
                    <button style="position:fixed;inset:0" onclick="document.cookie='cf_clearance=person;path=/';location.reload()">I am a person</button>"""
                if passed or "Chrome/" in self.headers.get("User-Agent", "") and "cf_clearance=person" in self.headers.get("Cookie", ""):
                    status, kind, body = (200, "image/png", PNG) if self.path.endswith(".png") else (200, "text/html", b"<title>Welcome</title>")
                    if kind == "text/html" and "second=passed" not in self.headers.get("Cookie", ""):
                        body = b"""<title>Verifying browser</title>Verifying browser session...<div class="cf-turnstile"></div>
                            <button style="position:fixed;inset:0" onclick="document.cookie='second=passed;path=/';location.reload()">Again</button>"""
            elif self.path.startswith("/banned") or self.path.startswith("/refused"):
                body = b'<title>Attention Required! | Cloudflare</title><div id="cf-error-details">Sorry, you have been blocked</div>'
            self.send_response(status)
            if status == 403 and self.path.startswith("/checked"):
                self.send_header("cf-mitigated", "challenge")
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    Guarded.agent = "Mozilla/5.0 (Smoke) Chrome/1"
    guarded = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Guarded)
    threading.Thread(target=guarded.serve_forever, daemon=True).start()
    home = f"http://127.0.0.1:{guarded.server_port}"
    call("PUT", f"/sources/{own}/preferences", {**change, "value": home})

    def picture(path):
        """A picture of the guarded site, or the code and words it was refused with."""
        req = urllib.request.Request(base + f"/sources/{own}/image", data=json.dumps({"cover": home + path}).encode(), method="POST")
        req.add_header("Authorization", "Bearer " + token)
        try:
            return urllib.request.urlopen(req, timeout=60).read()
        except urllib.error.HTTPError as err:
            said = json.loads(err.read())["error"]
            return said["code"], said["message"]

    if not solver:
        for path, code in (("/checked.png", "site_check"), ("/banned.png", "site_refuses"), ("/own.png", "source_error")):
            said = picture(path)
            if said[0] != code or (code == "source_error") != ("403" in said[1]):
                sys.exit(f"FAIL: {path} of a site behind Cloudflare answered {said}")
        print("a check, a ban and a site's own refusal are told apart")
        page, _ = call("GET", f"/sources/{own}/web-view")
        if page["address"] != home + "/checked.png" or not page["checked"] or page["ownHost"] != "127.0.0.1":
            sys.exit(f"FAIL: the web view would not open where the check was: {page}")
        cookie = {"name": "cf_clearance", "value": "person", "domain": "127.0.0.1", "path": "/", "secure": False, "httpOnly": True}
        call("POST", f"/sources/{own}/web-view", {"address": home, "agent": Guarded.agent, "cookies": [cookie]})
        if picture("/checked.png") != PNG:
            sys.exit("FAIL: a check passed in a web view did not hold for the source")
        print("a check passed in a web view holds for the source, which then speaks as that browser")
        said = picture("/refused.png")
        if said[0] != "site_refuses" or "even after verification" not in said[1]:
            sys.exit(f"FAIL: a request refused with a passed check was told as {said}")
        print("a site that refuses the source's requests after a passed check is told of as such")

        if os.environ.get("MANGO_SMOKE_WEB_VIEW"):
            Guarded.agent = None
            start = time.time()
            opened, _ = call("POST", "/web-views", {"address": home + "/checked", "checked": True, "ownHost": "127.0.0.1", "cookies": [], "width": 600, "height": 400})
            at = seen = 0
            pressed, last = set(), 0
            pictures = 0
            while True:
                news, _ = call("GET", f"/web-views/{opened['id']}?after={at}&seen={seen}", raw=True)
                size = int.from_bytes(news[:4], "big")
                told = json.loads(news[4 : 4 + size])
                at, seen = told["at"], told["seen"]
                pictures += news[4 + size : 6 + size] == b"\xff\xd8"
                if told["passed"]:
                    break
                if told["stage"] == "failed" or time.time() - start > 600:
                    sys.exit(f"FAIL: the web view did not get through the check: {told}")
                # The site has a check of its own behind the first, and is not passed before both are.
                # A press made before the page is drawn is lost, so it is made again.
                if told["check"] and pictures and time.time() - last > 1:
                    pressed.add(told["title"])
                    last = time.time()
                    call("POST", f"/web-views/{opened['id']}", {"events": [{"type": kind, "x": 300, "y": 200} for kind in ("move", "down", "up")]})
            brought, _ = call("GET", f"/web-views/{opened['id']}/cookies")
            call("DELETE", f"/web-views/{opened['id']}")
            if "Chrome/" not in brought["agent"] or [c["value"] for c in brought["cookies"] if c["name"] == "cf_clearance"] != ["person"]:
                sys.exit(f"FAIL: the web view brought back {brought}")
            if len(pressed) != 2:
                sys.exit(f"FAIL: the web view took the site for passed after {pressed}")
            print(f"web view: two checks were passed in the browser in {time.time() - start:.1f} s, {pictures} pictures")
elif solver:
    sys.exit("Set MANGO_SMOKE_SERVER_PKG as well: the top of this file says what goes in it.")

if solver:
    PICTURE = b"\x89PNG\r\n\x1a\n" + bytes(64)
    asked = []

    class Quiet(http.server.BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def answer(self, status, kind, body):
            self.send_response(status)
            if status == 403:
                self.send_header("cf-mitigated", "challenge")
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    class Site(Quiet):
        """Shows the check to everyone who does not carry the cookie a solver gets."""

        def version_string(self):
            return "cloudflare"

        def do_GET(self):
            passed = "cf_clearance=smoke" in self.headers.get("Cookie", "") and self.path not in ("/blocked.png", "/unseen.png")
            self.answer(200, "image/png", PICTURE) if passed else self.answer(403, "text/html", b"Just a moment...")

    class Solver(Quiet):
        def do_POST(self):
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            asked.append(request)
            if request["url"].endswith("/blocked.png"):
                # What a solver answers when the site bans its address.
                refused = {"status": "error", "message": "Error: Error solving the challenge. Cloudflare has blocked this request."}
                return self.answer(500, "application/json", json.dumps(refused).encode())
            cookie = {"name": "cf_clearance", "value": "smoke", "domain": "127.0.0.1", "path": "/"}
            # A site may check the source and not the solver, which then has no cookie to hand on.
            cookies = [] if request["url"].endswith("/unseen.png") else [cookie]
            solution = {"url": request["url"], "status": 200, "userAgent": "Smoke/1.0", "cookies": cookies}
            answer = {"status": "ok", "message": "Challenge solved!", "solution": solution, "startTimestamp": 0, "endTimestamp": 0, "version": "smoke"}
            self.answer(200, "application/json", json.dumps(answer).encode())

    site = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    stand_in = http.server.ThreadingHTTPServer(("127.0.0.1", int(solver.rsplit(":", 1)[1])), Solver)
    for server in (site, stand_in):
        threading.Thread(target=server.serve_forever, daemon=True).start()
    address = f"http://127.0.0.1:{site.server_port}/cover.png"
    got, ms = call("POST", f"/sources/{own}/image", {"cover": address}, raw=True)
    sent = asked[0] if asked else {}
    if got != PICTURE or len(asked) != 1 or (sent.get("cmd"), sent.get("url"), sent.get("session")) != ("request.get", address, "mango"):
        sys.exit(f"solver: the check was not passed: {len(got)} bytes, asked {asked}")
    print(f"solver: one check handed over and passed in {ms} ms")
    got, ms = call("POST", f"/sources/{own}/image", {"cover": address}, raw=True)
    if got != PICTURE or len(asked) != 1:
        sys.exit("solver: the cookie was not kept for the next call")
    print(f"solver: the next call went straight through in {ms} ms")
    for name, what in (("blocked", "turned down"), ("unseen", "was not shown")):
        req = urllib.request.Request(base + f"/sources/{own}/image", data=json.dumps({"cover": address.replace("cover", name)}).encode(), method="POST")
        req.add_header("Authorization", "Bearer " + token)
        try:
            urllib.request.urlopen(req, timeout=180)
            sys.exit(f"solver: a check the solver {what} came through")
        except urllib.error.HTTPError as err:
            said = json.loads(err.read())["error"]["message"]
            if err.code != 502 or "Cloudflare check" not in said:
                sys.exit(f"solver: a check the solver {what} answered HTTP {err.code}: {said}")
        print(f"solver: a check the solver {what} says so: {said}")

if os.environ.get("MANGO_SMOKE_PROXY_PORT"):
    PICTURE = b"\x89PNG\r\n\x1a\n" + bytes(32)
    through = []

    class StandIn(http.server.BaseHTTPRequestHandler):
        """Answers what is asked of it through a proxy by itself: the names it gets do not exist."""

        def log_message(self, *args):
            pass

        def do_GET(self):
            through.append(self.path)
            self.send_response(200)
            self.send_header("Content-Type", "image/png")
            self.send_header("Content-Length", str(len(PICTURE)))
            self.end_headers()
            self.wfile.write(PICTURE)

    stand_in = http.server.ThreadingHTTPServer(("127.0.0.1", int(os.environ["MANGO_SMOKE_PROXY_PORT"])), StandIn)
    threading.Thread(target=stand_in.serve_forever, daemon=True).start()
    got, ms = call("POST", f"/sources/{sid}/image", {"cover": "http://img.proxied.example/cover.png"}, raw=True)
    if got != PICTURE or through != ["http://img.proxied.example/cover.png"]:
        sys.exit(f"proxy: a named site did not go through it: {len(got)} bytes, it saw {through}")
    print(f"proxy: a named site went through it in {ms} ms")
    try:
        call("POST", f"/sources/{sid}/image", {"cover": "http://unnamed.example/cover.png"}, raw=True)
    except urllib.error.HTTPError:
        pass
    if len(through) != 1:
        sys.exit(f"proxy: a site not named went through it: {through}")
    print("proxy: a site not named went straight out")

if os.environ.get("MANGO_SMOKE_SOCKS_PORT"):
    import socketserver

    PICTURE = b"\x89PNG\r\n\x1a\n" + bytes(32)
    signed_in, asked, refuse = [], [], threading.Event()

    class Socks(socketserver.StreamRequestHandler):
        """A SOCKS5 proxy that wants a name and password, and answers the HTTP asked of it by itself."""

        def handle(self):
            read = self.rfile.read
            _, count = read(2)
            if 2 not in read(count):
                self.wfile.write(b"\x05\xff")
                return
            self.wfile.write(b"\x05\x02")
            _, size = read(2)
            name = read(size).decode()
            password = read(read(1)[0]).decode()
            signed_in.append((name, password))
            if refuse.is_set():
                self.wfile.write(b"\x01\x01")
                return
            self.wfile.write(b"\x01\x00")
            _, _, _, kind = read(4)
            target = read(read(1)[0]).decode() if kind == 3 else ".".join(map(str, read(4 if kind == 1 else 16)))
            target += f":{int.from_bytes(read(2), 'big')}"
            self.wfile.write(b"\x05\x00\x00\x01" + bytes(6))
            line = self.rfile.readline().decode()
            while self.rfile.readline() not in (b"\r\n", b""):
                pass
            asked.append(f"{target} {line.split()[1]}")
            self.wfile.write(b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nConnection: close\r\nContent-Length: %d\r\n\r\n" % len(PICTURE) + PICTURE)

    class SocksServer(socketserver.ThreadingTCPServer):
        daemon_threads = True
        allow_reuse_address = True

    threading.Thread(target=SocksServer(("127.0.0.1", int(os.environ["MANGO_SMOKE_SOCKS_PORT"])), Socks).serve_forever, daemon=True).start()
    got, ms = call("POST", f"/sources/{sid}/image", {"cover": "http://img.proxied.example/cover.png"}, raw=True)
    if got != PICTURE or asked != ["img.proxied.example:80 /cover.png"] or signed_in != [("smoke", "smoke-secret")]:
        sys.exit(f"socks: a named site did not go through it signed in: {len(got)} bytes, it saw {asked}, signed in as {signed_in}")
    print(f"socks: a named site went through it, signed in, in {ms} ms")
    refuse.set()
    req = urllib.request.Request(base + f"/sources/{sid}/image", data=json.dumps({"cover": "http://img.proxied.example/other.png"}).encode(), method="POST")
    req.add_header("Authorization", "Bearer " + token)
    try:
        urllib.request.urlopen(req, timeout=60)
        sys.exit("socks: a refused sign-in came through")
    except urllib.error.HTTPError as err:
        said = json.loads(err.read())["error"]["message"]
        if err.code != 502 or "turned its name and password down" not in said:
            sys.exit(f"socks: a refused sign-in answered HTTP {err.code}: {said}")
    print(f"socks: a refused sign-in says so: {said}")

loaded, failed = 1, []
for e in index:
    if loaded >= 20:
        break
    pkg = e["packageName"]
    if pkg == TEST_PKG or e["contentWarning"] != "CONTENT_WARNING_SAFE" or FILE not in e["resources"]:
        continue
    try:
        install(pkg)
        loaded += 1
    except Exception:
        failed.append(pkg)
    if loaded in (10, 20):
        health(f"{loaded} extensions installed")

if failed:
    print("failed to install:", ", ".join(failed))

listed, _ = call("GET", "/extensions")
print(f"registry lists {len(listed['extensions'])} extensions")

call("DELETE", f"/extensions/{TEST_PKG}")
health("after removing one")
