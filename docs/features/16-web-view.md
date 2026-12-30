# 16 — Web view

A source's site, opened in a browser on Mango's server and shown in Mango. For a site that checks that a person is asking before it answers (Cloudflare), and for one that wants a sign-in. What the site gives the browser, the source uses until the site asks again.

## What it does

- **Where it is.** The globe button on a source's page. Wherever a source fails because its site checks who asks, the failure has an **Open web view** button and says where to find it later: on the source's page, in a search's row, on a title's page, in the reader (a chapter or a single page), in the filters, when moving a title, and in the problem list on Updates.
- **What it shows.** The page as the server's browser draws it. A press, a drag, the wheel, a finger and typing go to it; a finger moves the page, and held still it takes hold of what is under it. On a phone the keyboard button brings up the keyboard. Escape gives the keyboard back to Mango.
- **What it says.** That verification is required; that it is complete, with a button back; or that the site has blocked this server's address, which no web view changes and a proxy may. A source that was stopped is asked again on the way back, and titles its site kept from being checked are asked again at the next look. Some sites have a check of their own behind the first; it is complete only after both.
- **Mango never passes a check by itself.** It shows it to a person. A solver (feature 01) stays what it was: with one set, a check goes to it first.
- **Who may.** Whoever may change a source's settings, since what the site gives is the source's for every account: an admin, or everyone with `MANGO_ANYONE_INSTALLS`. Not an account with limits. Others read that an admin can open it. On a hosted Mango whose plan leaves it out (`webView: false` in `/api/plan`), a reader is shown the plans instead.

## How it is built

- **Host** (`WebViews.kt`, `Relay.kt`, `Checks.kt`). A page is a tab of the browser that sources' own web views use too, with a profile of its own that is gone when it closes. It draws without a window; only the part that changed since the last question goes out, as a JPEG, and the question waits up to 20 seconds for something to change. An open page that rests costs nothing on the way.
- **What a page can reach.** All of its traffic goes through a relay inside the host, which looks names up itself and lets through public addresses only, and the source's own server when that is at home. The relay also takes the page the way the source goes: through the proxy that is set. A check is passed for one address, so another way out would be of no use.
- **How a passed check holds.** The site decides for how long; Cloudflare's default is 30 minutes. After that the check comes back, also in the middle of a download, whatever the cookie says of its own age. It holds for the browser it was passed in, so the source's requests to that site carry the browser's name as well as the cookie. Kept over a restart in `web-view-agents.json`, beside the cookies.
- **Telling checks from refusals.** The runtime took every 403 and 503 of a site behind Cloudflare for a check. The host now looks first: a check is `site_check`, an address turned away is `site_refuses`, and a refusal of the site's own goes to the source, which often knows what to make of it. Some sites refuse a source's requests even with a passed check, while the browser reads them. The failure says that, and the log has Cloudflare's reason and whether a passed check was sent.
- **Core** (`web_view.rs`). An account has one web view at a time, and only it can see or steer it. The address is the host's to say, never the caller's. The cookies reach the source before the screen hears that the check was passed.
- **Screen** (`routes/WebView.svelte`). One request for news and one for what the reader did are under way at most, so a slow connection gets fewer pictures, not later ones.
- A web view closes two minutes after the last question, and the browser a minute after the last web view.

## A browser for several Mangos

A browser takes about 550 MB of disk, and 300 to 650 MB of memory while a page is open, more than a small Mango has. One Mango can lend its browser to others:

```sh
# The one with the browser: the `full` image, with nothing but the web view in it.
docker run -e MANGO_WEBVIEW_TOKEN=<token> -v browser:/data ghcr.io/apixelsnet/mango:full web-view

# Each of the others.
MANGO_WEBVIEW_URL=http://<host>:8787
MANGO_WEBVIEW_TOKEN=<token>
```

- `mango web-view` has no library, no accounts and no screens. It answers whoever has the token (16 characters or more), and shows three pages at once unless `MANGO_WEBVIEW_SESSIONS` says otherwise; one more is told to try again later.
- `mango health` answers for it as for a whole Mango, so the image's own health check holds.
- It has to leave through the same public address as the others, or a passed check is of no use to them.
- Its pages reach public addresses only. Each has a profile of its own: one Mango's cookies are never another's.
- Sources that open a web view of their own still need a browser in their own Mango.
- Give it to nobody outside: whoever has the token browses from that machine. Between machines, put HTTPS in front.

| Setting | Variable | Default |
| --- | --- | --- |
| `host.webview_url` | `MANGO_WEBVIEW_URL` | unset: this Mango's own browser |
| `host.webview_token` | `MANGO_WEBVIEW_TOKEN` | unset; 16 characters or more |
| `host.webview_sessions` | `MANGO_WEBVIEW_SESSIONS` | `1`; `3` for `mango web-view` |

## Not covered

- macOS: there is no browser for it.
- Files: a page cannot take or give one.
- What lies between two pictures: a video plays as a few pictures a second, without sound.

## Checked

On Linux, in the `full` image:

- **Host** (`smoke.py`, with and without a solver). A check, a ban and a site's own 403 are told apart; a check passed elsewhere holds for the source, which then speaks as that browser; with `MANGO_SMOKE_WEB_VIEW`, a stand-in check is passed in the real browser, by a press sent the way a reader's is, and its cookie comes back. `check-webview` still passes.
- **By hand against a stand-in site**: typing with accents, keys, the wheel, a select's list, a link that opens a window, back, another size and sharpness, two pages at once, one too many told to wait, a private address refused as a page, behind a link and after a redirect.
- **Core**: the unit tests, and `smoke.py` against the image.
- **Live sites**: of 45 English sources asked, 9 were told as a check and offered the web view, one as a ban without it. Of the 36 sources that open a web view of their own, 26 answer through the relay, as many as before it: one that failed now answers, and one that answered now times out, which it does with the host from before the relay too.
- **Real checks, pressed by a person in Mango**: three sites. Two sources then listed titles and opened chapters. The third site has a second check, and refuses the source even after both.
- **Weight**, on a real check page at 1200 x 460: the page's title after 0.8 s, 233 KB in the first 14 seconds. The container held 3 MB with the host asleep, 124 MB with it awake, 636 MB with the page open, 292 MB right after closing it, and 72 MB once the host had stopped a minute later.
- **Lent to another Mango**: one limited to 512 MB, read-only, with its own web view off, opened pages in the browser of a `mango web-view` beside it. It held 133 MB, the other 318 MB, and 22 MB after a minute's rest. A call without the token is refused.
- **Windows 11**, with the jars of the image and an installed Java: `smoke.py`, and a source's site opened five times in a row. The page showed 14 seconds after the first press, the browser's download included, and at once after that. Nothing was left running when Mango was stopped.
- **Screens** (`e2e/web-view.spec.ts`, in three browsers at desktop and phone size): the way in from a source, the reader, a title and Updates; a press lands where it was made; typing, keys and the wheel; one that closed opens again; a ban; an account that may not. By eye in both designs, light and dark, from 390 to 2400 pixels, and with the size setting at its largest.

Found on the way: the host could crash while the browser started, once in a day of trying it, since the browser adds two environment variables while its other threads read them; the core now sets both beforehand; extensions of the newer kind move the runtime's handling of Cloudflare to the end of their chain, past a listener placed beside it, so the two are now one; in Firefox a character put together from several keys was lost; Escape did not leave the page while its Back button was switched off.

Not checked: arm64, a real check passed on Windows, and a page left open for hours.
