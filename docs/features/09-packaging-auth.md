# 09 — Packaging and login

How Mango is shipped, configured, protected and kept up to date.

## MVP — packaging

- One Rust binary with the UI embedded.
- The extension host's jars in a folder beside it. The images have a trimmed Java to run them; anywhere else the machine's own does (21 or newer, feature 01). The light build has neither: Mango runs extensions itself there (feature 01, "Without Java").
- Config from a file and environment variables. One data directory: database, extensions, downloads, cache.
- Docker: multi-stage build, non-root user, health check, one volume.
  - Three images. The plain one has no way to give a source a web view. `full` adds the libraries Chromium links and `xvfb-run`; the browser itself is downloaded into the volume on first use. `light` leaves out Java. Where readers choose (the release page, `docs/install.md`, the README) the plain build is called Standard and the other Light, and the words stay free of terms such as "runtime" or "web view".
- Works behind a reverse proxy, including under a sub-path: the UI uses relative addresses, and the proxy strips the prefix.

## Config as built

`mango.toml` in the working directory, or the file `MANGO_CONFIG` names. Environment wins over the file. Unknown keys are an error.

| Key | Environment | Default |
|---|---|---|
| `listen` | `MANGO_LISTEN` | `127.0.0.1:8787`; the image sets `0.0.0.0:8787` |
| `data_dir` | `MANGO_DATA` | `data`; the image sets `/data` |
| `log` | `MANGO_LOG` | `info` |
| `cache_mb` | `MANGO_CACHE_MB` | `1024`: cap on cached pages and covers, for every account together |
| `keep_free_mb` | `MANGO_KEEP_FREE_MB` | `0`; above it, no chapter is downloaded while the disk has less free (Linux and macOS) |
| `local_dir` | `MANGO_LOCAL` | `local` in the data directory |
| `login` | `MANGO_LOGIN` | `true`; `off` lets everyone in |
| | `MANGO_PASSWORD` | none. Sets the password on a start that finds none |
| `hosts` | `MANGO_HOSTS` | none. Names Mango goes by, comma separated in the variable; see below |
| `proxied` | `MANGO_PROXIED` | `false`; `on` when a proxy in front writes each caller's address into `X-Forwarded-For` |
| `proxy_hops` | `MANGO_PROXY_HOPS` | `1`; how many proxies in a row stand in front with `proxied` on (a CDN and a proxy of your own are 2). Wrong passwords are counted by the address the first of them wrote down |
| `import_max_mb` | `MANGO_IMPORT_MAX_MB` | `768`; what an uploaded backup may unpack to. It is read as a stream, one backup at a time on the whole server (feature 10) |
| `signup` | `MANGO_SIGNUP` | `false`; `on` shows the main page to whoever is not signed in, and lets the holder of an admin's invitation make an account |
| `hold_file` | `MANGO_HOLD_FILE` | none. For whoever runs Mango for others: while this file has a line that reads `full`, the download queue waits, keeping what is queued; `GET /api/downloads` says `held`. A line `storage <used> <of>` in bytes keeps the queue within `<of>` (feature 06) |
| `account_url` | `MANGO_ACCOUNT_URL` | none. For whoever runs Mango for others: where a reader's plan and billing are kept, an `https://` address or a path on the same site. Shown as a link in Settings, Account and in the tour; see feature 15 |
| `oidc.issuer` | `MANGO_OIDC_ISSUER` | none. The address of an OpenID Connect provider that signs people in; see below |
| `oidc.client_id` | `MANGO_OIDC_CLIENT_ID` | none. Goes with the issuer |
| `oidc.client_secret` | `MANGO_OIDC_CLIENT_SECRET` | none, for a public client |
| `oidc.name` | `MANGO_OIDC_NAME` | `single sign-on`; what the button calls the provider |
| `oidc.signup` | `MANGO_OIDC_SIGNUP` | `false`; `on` makes a reader's account for whoever the provider signs in and no account is connected to |
| `host.runtime` | `MANGO_EXTENSIONS` | `java`, and `native` in a light build: extensions without Java (feature 01) |
| `host.dir` | `MANGO_HOST_DIR` | `host` beside the binary |
| `host.java` | `MANGO_JAVA` | `java`; an old one is told of (feature 01) |
| `host.idle_secs` | `MANGO_HOST_IDLE_SECS` | `300`; `0` never stops the host |
| `host.webview` | `MANGO_WEBVIEW` | `true`; `off` keeps sources, and people, from opening a web view |
| `host.webview_url`, `host.webview_token`, `host.webview_sessions` | `MANGO_WEBVIEW_URL`, `MANGO_WEBVIEW_TOKEN`, `MANGO_WEBVIEW_SESSIONS` | another Mango's browser in place of this one's own (feature 16) |
| `host.proxy_setting` | `MANGO_PROXY_SETTING` | `admin`; `anyone` lets every account set the proxy the sources reach sites through, `off` lets no one and leaves one set before unused (feature 01) |
| `stores.refresh_hours` | `MANGO_STORES_REFRESH_HOURS` | `12`; `0` turns the check off |
| `stores.local` | `MANGO_STORES_LOCAL` | `false`; `on` lets a store be on this machine or its network, and be fetched over plain HTTP |
| `stores.anyone_installs` | `MANGO_ANYONE_INSTALLS` | `false`; `on` lets every account bring extensions into the host, not only an admin |
| `stores.blocklist` | `MANGO_BLOCKLIST` | none. A file of extensions and stores no account may have; see feature 02 |
| `releases.repo` | `MANGO_RELEASES_REPO` | the repository the build came from, as `owner/name`; none in a build made by hand |
| `releases.token` | `MANGO_RELEASES_TOKEN` | none. Needed when that repository is not public |
| `releases.api` | `MANGO_RELEASES_API` | `https://api.github.com`; another address for a self-hosted forge |
| `releases.check_hours` | `MANGO_RELEASES_CHECK_HOURS` | `24`; `0` looks only when asked |

File only, under `[host]`: `jvm_args`, `start_timeout_secs`, `call_timeout_secs`, `source_timeout_secs`, `per_source`. The image also sets `MANGO_DOCKER`, by which Settings knows to show the Docker command for an update.

The data directory holds `mango.db`, `host/` (extension files, the host's own state), `extensions/` (the same without Java), `cache/` (pages and covers, swept to stay under the cap), `covers/` (covers of library titles, kept), `downloads/` (CBZ files) and `local/` (the owner's own files). While Mango runs there is also `instance`, a mark made anew at each start, and until the first password is set `setup-code`. On Linux and macOS the databases, those two files, `host/`, `extensions/` and `users/` are closed to every user but the one Mango runs as; the rest keeps the permissions the system gives.

Commands: `mango` runs the server, `mango health` asks a running one whether it answers and has it show that it is the Mango of this data folder, `mango address` prints where a browser on the same machine finds it, `mango reset-password` removes the first account's password, `mango newer` prints the newest release when it is newer than this one, `mango web-view` lends this machine's browser to other Mangos (feature 16), `mango version` prints the version.

## MVP — login

- Passwords hashed with Argon2, session cookie.
- Login can be switched off for a trusted network; off is never the default.
- The host's port is loopback-only and token-protected; it is never published by the container.

## Login as built

- A new Mango has its password set on the first visit (8 characters or more), unless `MANGO_PASSWORD` set it at the start. Until one exists, the API answers only the call that sets it.
- From another machine, setting it takes the setup code (2026-10-11): sixteen characters Mango writes to its log at the start and into `setup-code` in the data folder (`docker exec mango cat /data/setup-code`). So the first to reach a new Mango on the network is not its owner by that alone. A browser on Mango's own machine, with no proxy on the way, is not asked: that covers the desktop shell. A wrong code is answered 403 `setup_code`. Checked in a browser against a published port: the page asks for the code, shows the refusal for a wrong one and signs in with the right one.
- The password is stored as an Argon2id hash in a table the settings API cannot reach.
- Signing in gives the browser a random token in a cookie that scripts cannot read and other sites do not send (`HttpOnly`, `SameSite=Lax`, and `Secure` when a proxy says the request came over HTTPS). The database keeps only the token's hash. A session ends 30 days after it was last used.
- Five wrong passwords from one address, then that address waits: 1 second, doubling to 5 minutes. An IPv6 address counts as its /64, which one holder has whole. Behind a reverse proxy every visitor shares the proxy's address, and so the wait, unless `MANGO_PROXIED=on`: then the last address in `X-Forwarded-For` counts. Switch it on only where every request comes through the proxy, since anyone else could write that header.
- Answers of the API carry `Cache-Control: no-store` unless they say otherwise themselves, as pictures do.
- Text of a kilobyte or more (the page's script and styles, JSON, the OPDS feeds) goes out gzipped to a caller that says it reads gzip (2026-10-12). An answer marked `no-cache` (the page, the manifest and icons, a cover asked for without its version, an OPDS feed) carries an `ETag` made from its content, and a caller that shows the same one is answered 304 with nothing after it. Both are in `api.rs`, around every route. Checked on Linux and Windows by `smoke.py`: the page's script went out as 77 KB instead of 226 KB and unpacked to the same bytes, and the page asked for again with its mark was answered 304. Not checked: behind a reverse proxy, and a reading app that sends the mark back.
- A session cookie is for a host name, not a port: another web service under the same name is sent it. Give Mango a name of its own where that matters.
- Changing the password signs every other browser of that account out. `mango reset-password`, then a restart, opens the first-visit step again; other accounts are left as they are.
- Everything under `/api` needs a session except `/api/auth`: `GET` for who is asking, `POST /setup`, `/login`, `/signup`, `/logout`, `PUT /password`, and signing in with a passkey or through the provider. The page and its files are served to anyone, since they are what shows the sign-in.

## Requests from other sites (2026-10-11)

A page on another site can make the owner's browser send requests to Mango. Two checks stand in the way.

- A change (anything but `GET`) sent by another site's page is answered 403 `cross_site`. Browsers label such requests (`Sec-Fetch-Site`), but only where the address is HTTPS or the machine's own. Without the label, the `Origin` the request carries has to be the `Host` it was sent to, or the `X-Forwarded-Host` a proxy put beside it. A request with neither, as a reading app or a script sends, is let through: it is not a page.
- While a request can act without signing in (login switched off, or no password set yet), Mango answers only under names such a page cannot point at it: an address, `localhost`, a name without a dot, a name ending in `.local`, `.lan`, `.internal`, `.home.arpa` or `.localhost`, and the names in `hosts`. Anything else is answered 403 `unknown_host`, the page included. Once a password is set and login is on, every name is answered: the session cookie is not sent under a name of someone else's.
- So a Mango behind a proxy under a name of its own needs that name in `MANGO_HOSTS` only with login off, or for the first-visit step; `MANGO_PASSWORD` spares it the step. The proxy has to pass the browser's `Host` on, or refuse names it does not know.

Checked on Linux, in a container with no network: before the change, a `POST` with another site's `Origin` and no label reached the import and the update run, with login off and with a session from another port of the same host; a request under a made-up host listed and added stores with login off, and set the first password. After it, each is refused, and the same calls under the machine's address, `localhost`, a one-word name, and with no `Origin` at all go through. The smoke test has the unlabelled request.

## Accounts (2026-10-10)

- The first account is the owner's: an admin that cannot be removed. Its name is `owner`. An admin adds accounts, sets their passwords, makes them admins or readers, and removes them: `GET | POST /api/users`, `PUT | DELETE /api/users/{id}`.
- While there is one account, signing in takes the password alone, as before. With more it takes a name too; names ignore case.
- Each account has everything of its own: its stores and their catalogs, its installed extensions and pinned sources, titles, chapters and progress, categories, history, downloads, cache, tracker sign-ins and settings. The owner's is the data directory, as it was. Every other account has `users/<id>/` in it, with a `mango.db`, `cache/`, `covers/` and `downloads/` of its own, and its own download queue and update schedule. One thing is shared: the local source's folder (`MANGO_LOCAL`), which every account reads; each keeps its own reading of it (feature 08).
- Only the extension host is shared, and it holds one copy of each extension. The cookies sources keep live in the host, so they are shared too. An extension two accounts installed stays in the host until both removed it. When one account installs another version, the other account has that version too. What a store offers is checked against that store's key in the account that installs.
- The accounts themselves, the solver and the proxy are for an admin; a reader is answered 403 `admin_only`.
- Removing an account deletes its folder, and takes its extensions out of the host where no other account has them. A database from before accounts is moved on by itself: its password becomes the owner's.
- An account's number is never given to another (2026-10-11). The number names the folder, and the folder goes a moment after the account, or at the next start when something still holds it. Before, an account added right after the newest one was removed got that number, and with it the removed account's library and tracker sign-ins. A new account whose folder is already there is refused. At start, a folder under `users/` whose account is not in the database is deleted only when removing the account marked it (a `removed` file written before the delete). Any other such folder is moved aside to `users/<id>.unknown-<time>` and kept, with a warning in the log: an older `mango.db` put back, or a new one beside an old `users/`, no longer deletes those libraries (2026-11-14).
- Every account's library is opened at start, with its own download queue, update and backup schedules and store upkeep: six tasks that wait between rounds, and two database connections. They are not opened when first visited instead, since an account nobody opens would then miss its scheduled updates and backups. The page cache is not per account (2026-11-15): one cap (`MANGO_CACHE_MB`) holds for every account together, kept by one sweep, so ten accounts no longer take ten times the cap.
- With login switched off, every request is the owner's.
- A title that two accounts read is fetched and stored once for each. That is the price of keeping accounts apart without touching every query.
- Extensions are code that runs in the one host, as the user Mango runs as. Bringing one in is for an admin (2026-10-11): a reader adds stores and installs what the host already holds at that version, which an admin put there; an extension or a version no account has yet is answered 403 `admin_only`. A source's settings are kept once for all accounts and may hold a sign-in, so a reader gets an empty list and cannot change them. `MANGO_ANYONE_INSTALLS=on` gives every account what an admin has here; then give accounts only to people you would let run code on the server.
- The host is not a wall between an admin and the server: whoever may bring in an extension can read every account's library through it.

An admin does not see into another account's library, and nothing shows one account what another reads.

## Passkeys (2026-12-23)

- An account adds passkeys under Settings, Account, up to 20, each with a name. Adding one takes the password. The sign-in form shows **Use a passkey** once any account has one; the device says whose account it opens, so no name is typed.
- A passkey stands in for the password and the authenticator's code: the device has to have checked who holds it. It works only under the host name it was made for, in a browser that reaches Mango over HTTPS or as `localhost`, never under an IP address. That is the browsers' rule; Settings says which part is missing.
- A challenge is random, dated and sealed with a key made at each start, so nothing is stored for one that is never answered. It holds 5 minutes and opens once. The answer has to name the page it was asked from, and its signature (ES256 or RS256) has to be the stored key's. A device's count of uses that does not go up is refused, as a copy's would be. Wrong passkeys count as wrong passwords do. The maker of the device is not asked about.
- A change of password leaves passkeys as they are. `mango reset-password` removes the first account's, and its connection to the provider.
- The code is `src/auth/passkeys.rs`; the browser's half is `ui/src/lib/passkey.ts`.

## Signing in through a provider (2026-12-23)

- Whoever runs the server names one OpenID Connect provider: `MANGO_OIDC_ISSUER` and `MANGO_OIDC_CLIENT_ID`, most often with `MANGO_OIDC_CLIENT_SECRET`. No account can. The address to allow at the provider is Mango's own followed by `/api/auth/provider/back`.
- The sign-in form then has a button for it. It opens the account that is connected to that person there. An account's holder connects it under Settings, Account, with the password. A name or an email address that matches connects nothing: a stranger at the provider could pick either.
- With `MANGO_OIDC_SIGNUP=on`, someone no account is connected to gets a new one: a reader, never an admin, without a password. Everyone the provider lets in to Mango gets one, so say there who that is. Such an account may set a password. Its last way in cannot be removed (409 `last_way_in`).
- Mango's own two-factor code is not asked for on this way in; what the provider asks for is its own matter. An account that is taken away at the provider keeps its session here until it runs out or an admin removes the account.
- It is the authorization code flow with PKCE, a state and a nonce. All three follow from a sealed cookie in the browser that left, which holds 15 minutes, so only that browser comes back and nothing is stored meanwhile. The ID token is read straight from the provider over HTTPS, which vouches for it; its issuer, audience, end and nonce are checked. A provider at an `http://` address works, with a warning in the log.
- What goes wrong is told on the sign-in form, and in full in the log.

Both were checked on Linux in a browser: a virtual device that adds a passkey, is refused as a second one, and signs in; and a real provider in a container, with an account that is not connected, one that connects and signs in, and one made by signing in. Not checked: a physical security key, and a Mango under a sub-path (the address sent to the provider is covered by a test).

## Main page and invitations (2026-10-11)

Closed unless the owner opens it: `MANGO_SIGNUP=on`. Without it nothing here exists, and a browser that is not signed in sees the sign-in form alone, as before.

- With it, that browser sees the main page: what Mango does, and beside it Sign in and Create account. Either one ends in the library.
- Making an account takes an invitation. An admin makes one under Settings, Account, with a note on who it is for: `GET | POST /api/invites`, `DELETE /api/invites/{id}`. The answer that makes it carries its code, sixteen characters, and a link that opens the main page with the code filled in. The code sits after the `#` of that link, which a browser sends to no server. Mango keeps the code's hash only, so it is shown once.
- `POST /api/auth/signup` takes a name, a password and the code. It makes a reader, never an admin, with an empty library, and signs the caller in. So what an invited person can bring into the host is what an admin already put there.
- A code opens once and holds a week (`days` on the call that makes it: 1 to 90). Spending it and making the account are one step in the database, so two callers with one code make one account. A name that is taken or a password too short leaves it open.
- A code that never was, one that was used and one that ran out are answered alike: 403 `invite_code`. Each counts against its sender as a wrong password does, and the same wait follows the fifth.
- Taking an invitation back leaves the account that was made with it. Invitations that ran out unused are cleared at the next start.
- Until the owner has a password there is no main page and no sign-up: the first visit stays what it was.

The main page is for a Mango that people are invited to. Every account still shares the one extension host and the cookies sources keep there, and has no limit on what it downloads: invite people you know.

Checked on Linux, in a container behind a published port:

- With the switch off, the smoke test (173 checks) passes: sign-up is answered 403 `signup_off`, and so is making an invitation.
- With it on, by script, 29 checks: nothing before the owner's password; an invitation whose code is in no answer but the first and not in the database; a short password, a taken name, a wrong code and a request from another site's page each refused, the first two leaving the code open; the code typed in capitals with spaces making a reader with an empty library in `users/2`; that reader refused the invitations and the accounts; the code refused a second time; one taken back refused; the sixth wrong try answered 429 and the right code working after the wait.
- In a browser: the main page at 1440 pixels wide, light and dark, and at 400 with no sideways scroll; a wrong password refused on the page; the owner signing in there and making an invitation; its link switching an open main page to Create account with the code filled in; two passwords that differ caught; the account made and landing in the library; that account's settings without Accounts and Invitations; the same link refused afterwards.
- 75 unit tests, one of them this.

Not checked: Windows and macOS were not run; nothing here is particular to a system. No proxy stood in front, so the per-caller wait behind one rests on the test of `caller`. Two callers spending one code at the same moment were not raced; that rests on the single statement that spends it.

Checked by the smoke test on Linux and Windows, with two accounts on one store and one extension:

- A second account starts with no store, no extension and an empty library. It adds the store, installs the extension the first account has and browses with it. Both browse the same source at the same moment, and neither's titles show up in the other's library.
- An account whose store names another signing key is refused the extension, though the host has it.
- When both accounts' lists say an older version than the host has, one account's update takes the host's version, the other account's list shows it too, and both go on working. A list that fell behind is put right when the host next starts.
- A reader is refused an extension no account has, gets no source settings and cannot change one; an account made an admin installs it (2026-10-11).
- The second account removes the extension and the store, and the first account's still work.
- An account that is removed with two extensions installed takes the one only it had out of the host and leaves the one the first account has.

The older version in these checks is a pretended one: the test changes version numbers in the databases. Two accounts on two really different versions were not tried, and neither was an update that replaces the file in the host.

## Desktop shell (2026-10-10)

`mango-desktop/` is a small program (about 1 MB) beside the binary: a window with the system's own web view, and a tray icon.

- It asks `mango address` where Mango is, shows a Mango that already answers, and otherwise starts `mango` and waits for `mango health`.
- Closing the window leaves Mango running behind the tray icon. The icon's menu opens the window, opens the system's browser, or quits.
- The shell holds a pipe to Mango's input (`MANGO_WATCH_STDIN=1`); Mango stops when it closes, so it stops on Quit and when the shell dies.
- Data goes where the system keeps an app's data (`%APPDATA%\Mango`, `~/Library/Application Support/Mango`, `~/.local/share/mango`), with the web view's own data and `mango.log` beside it, unless `MANGO_DATA`, `MANGO_CONFIG` or a `mango.toml` beside the program says otherwise.
- Login stays as configured: a desktop Mango asks for a password too.
- On Linux it links GTK 3 and WebKitGTK 4.1 and is built for x86_64 only (`--target shell` in the `Dockerfile`). A release archive carries it for Linux x86_64, macOS and Windows.

Checked: on Windows it opened the first-visit page in its window, started the core as its child, kept both alive when the window was closed, and the core stopped within seconds of the shell being ended. On Linux, under a virtual display, it started the core, and the core stopped with it.

With the window libraries of 2027-01-01 it was started again on Windows and on Linux (on a virtual screen): the window shows the page, and `mango` runs under it.

Not checked: the tray icon's menu was never clicked, on any system. The macOS build comes from the release workflow and was not run.

The shell opens what `mango health` vouches for. Since 2026-10-11 that is more than a port that answers: the server writes a mark into its data folder at each start, `mango health` sends a random challenge, and only an answer made with that mark counts. Something else that took the port first, as another user of a shared machine could, is reported as not being this Mango. The container's health check goes the same way. Checked on Windows: the shell started its core and showed the first-visit page; with another program answering on the port it showed "Mango could not start" and not that program's page.

## Versions and releases

- A release's version is its tag. The build is told it (`MANGO_VERSION`, with `MANGO_COMMIT` and `MANGO_REPO`); any other build goes by `Cargo.toml` and does not know where releases are listed.
- Mango asks the repository's release list once a day and keeps the answer: `GET /api/version`, `POST /api/version/check`. Settings shows the running version, the newest release, its notes, and the file for this platform or the Docker command; a light build is offered the light file. A mark on the settings button says a newer one is out. A pre-release is offered only to someone already on one.
- Mango does not replace itself.
- `.github/workflows/release.yml` makes a release: run it from the Actions tab (it works out the next version, or takes one, and tags the tip of the main branch) or push a `v1.2.3` tag. It builds `mango-<version>-<os>-<arch>` archives for Linux (x86_64, aarch64), macOS (aarch64, x86_64) and Windows (x86_64), each with the host's jars, `LICENSE`, `NOTICE`, `THIRD-PARTY-LICENSES.txt` and `HOW-TO-START.txt` (a copy of `docs/install.md`, the step-by-step guide for people new to this, 2026-10-24) beside the binary, and pushes an amd64 and arm64 image to `ghcr.io` as `<version>`, `<major.minor>` and `latest`.
- Each archive is made a second time without the jars, as `mango-<version>-<os>-<arch>-light` (2027-01-02). `-light` has to come after the platform: an older Mango looks for its update by the platform with a dot after it, and would take the light file for its own.
- The release's Linux job runs on GitHub's machine unless the repository variable `RELEASE_RUNNER` names another (`self-hosted`): a machine of the owner's keeps the build cache between releases. The job takes a builder that is already there, tries the image under a name and a port of the run's own, and removes both afterwards.
  - The variable alone is not what makes this safe. For a public repository to reach a runner, its runner group has to allow public repositories, and then every workflow in the repository reaches it. A pull request is run with the workflow files of its own branch, so a stranger's pull request can ask for that runner whatever `ci.yml` says here, and run its code on the owner's machine, which also builds the next release.
  - So, before the variable is set, one of two things: the runner group's workflow access is limited to `release.yml` on the main branch (then releases are started from the Actions tab; a tag pushed by hand does not match), or the repository asks for approval before any workflow of an outside contributor's pull request runs, and nobody approves one that touches `.github/workflows` unread. Without either, leave the variable unset: GitHub's machines cost a public repository nothing but time.
- `.github/workflows/ci.yml` runs on every push to the main branch and every pull request: the UI's check and build, the browser suite, the core's tests with clippy and rustfmt, the extension host's build with its own check, the desktop shell, and the advisories for the UI's packages and the crates (`npm audit`, `cargo audit`, without exceptions since 2027-01-01). On the main branch the plain and the light image are also built, started and tried on amd64 and arm64. What a change cannot touch is left out.

## Docker image as built

One `Dockerfile` at the repository root builds everything: the host's jars, the UI, the core (cross-compiled for arm64), a Java runtime linked with only the modules the host uses, on `debian:bookworm-slim`. It runs as uid 10001, writes only to the `/data` volume, reads `mango.toml` from there, and reports its health through `mango health`. `docker-compose.yml` beside it builds and runs it.

The `full` image (`--target full`, published as `<version>-full` and `full`) is the same with one more layer: the libraries Chromium links and `xvfb-run`, 252 MB. That makes about 665 MB against about 415 MB for the plain one (2027-01-02: Java 143, host jars 149, base 85, binary 28). The browser is not in either; it goes into the volume when a source first opens a web view.

The `light` image (`--target light`, published as `<version>-light` and `light`, 2027-01-02) is the first of the three in the `Dockerfile`: Debian, the binary and the licenses. The plain one is that with Java, the jars and the fonts on top, so taking Java out for good one day is taking that stage out. 129 MB unpacked, 46 MB to pull, against 429 and 233 MB. It is the same program in all three: what it finds beside it decides.

Checked (2027-01-02): the smoke test on Linux against the light image (215 checks) and the plain one (216), and on Windows from a folder with the program alone (214). One volume taken from the plain image to the light one, back and there again, and another from light to plain and back: the extensions, a title and its pages were there each time. The release workflow's packing, tagging and notes ran with stand-in files; the archives hold what they should. Settings on Windows, against a stand-in release list, offered each build its own file. The light image for arm64 was built, not run. Not checked: macOS, and the release workflow as a whole.

## License and notices (2026-10-11)

- Mango's own code is under the Apache License 2.0 (`LICENSE`). `NOTICE` names what it ships of other people's.
- The `Dockerfile`'s `notices` stage runs `cargo about` over the manifests of the server and the desktop shell and adds the licenses of Svelte and the two fonts from the UI's packages: one text file, `THIRD-PARTY-LICENSES.txt`. `mango-reader/about.toml` lists the licenses a crate may come under; a crate under any other fails the build, so a new dependency's license gets looked at.
- A release archive carries `LICENSE`, `NOTICE` and that file beside the binary. The image has them in `/usr/share/doc/mango`.
- `.dockerignore` names what the build reads and leaves out everything else, instead of listing what to leave out.
- The smoke tests no longer name a store or an extension: they take them from `MANGO_SMOKE_STORE`, `MANGO_SMOKE_STORE_LINK` and `MANGO_SMOKE_PKG`, and say so when one is missing.
- The pictures in the README show a library of made-up titles with drawn covers, read from the local source.

Checked on Linux: the image built with the new `.dockerignore`; the three files are in it, and `--target dist` gives the same license file (764 KB: 557 crate entries under seven licenses, then Svelte and the fonts). The core's 74 unit tests pass, its smoke test passed against that image (171 checks) and the host's against the same jars. `actionlint` passes on both workflows.

Checked with release 1.0.3: the release workflow's changed steps ran, on GitHub's machines. The Windows archive holds the three files beside the two programs and `host/`, its checksum matches `SHA256SUMS`, and every tag of the image pulls without a login; the pulled image has the three files too.

Not checked: the other four archives were not opened. The release's Linux job has not run on a machine of the owner's yet. Windows was not run: nothing a program does changed. What `runtime.jar` carries is not in the license file.

## Build rules

- Builds are incremental; the cache is cleared occasionally and only for this project. Release and measured builds are always clean.
- Tested on Linux in Docker first, then on Windows, then macOS.
- What a build downloads is pinned (2026-10-11): the runtime jar and the Kotlin compiler by sha256 in the `Dockerfile`, `cargo-about` by version, the workflows' actions by commit, the emulation image by digest. A checkout leaves no token behind. Base images go by tag, so that a rebuild picks up their fixes.

## Done when

`docker compose up` on a clean machine gives a working, password-protected Mango that meets the size and memory targets below.

## Result (2026-10-10)

`docker compose up -d` from a checkout gave a healthy container in 3 seconds that asked for a password and answered 401 to everything else.

| | Target | Measured, Linux x86_64 |
|---|---|---|
| Image, unpacked | under 400 MB | 359 MB (179 MB to pull): Java runtime 156, host jars 99, base 85, binary 11 |
| Core memory, host asleep | under 100 MB | 10 MB after start, 22 MB after the whole smoke test |
| Host memory, awake | under 400 MB | 181 MB with 61 sources loaded |

- The smoke test (`mango-reader/smoke.py`, now 90 checks with login and the version check) passes against the image on Linux and against the binary on Windows with Java 24. 46 unit tests.
- In a browser: first-visit password, sign-in, a wrong password, changing the password, signing out, the version panel and the mark on the settings button.
- By hand: `reset-password`, `MANGO_LOGIN=off`, `MANGO_PASSWORD`, and the sixth wrong password answering 429.
- The version check ran against a stand-in for the release list: a newer release, a pre-release, a draft and the file for the platform were each handled as written above.
- Found on the way: glibc kept every 19 MB block a password hash had used, one per thread, and the core sat at 190 MB after seven sign-ins. Mango now tells it to hand big blocks back.

Not checked:
- The macOS and Windows archives of the release were built, not run: Windows was run with a GNU-toolchain binary, the release builds with MSVC.
- The arm64 image was built, not run, and the pushed image was not pulled back.
- A reverse proxy and a sub-path were not set up; only the `Secure` cookie rule has a test.

## Release 1.0.0 (2026-10-10)

Both workflows ran on GitHub. The release workflow, from the tag `v1.0.0`, made the five archives with `SHA256SUMS`, tried the amd64 image, and pushed the image for both platforms.

Its first run failed: amd64 and arm64 are built side by side, and both unpacked crates into one shared cargo cache. Each platform now has its own.

## Performance optimizations (2026-10-25)

- **Class data sharing for the extension host.** The host JVM writes the classes it has loaded to `host/host.jsa` when it stops and maps them at the next start (`-XX:+AutoCreateSharedArchive`). The JVM validates the archive against the JAR files and regenerates it when they change. Measured on the Linux server from process start to the ready line: 371, 379 and 382 ms without the archive; 219, 220 and 234 ms with it, after an initial run of 415 ms that created it.
- **On-demand loading of screens.** Screens that are not needed on every visit are loaded when first opened: the reader, Settings, extensions, import, migration, statistics and the welcome page. Initial load, as reported by Vite: 246 KB of JavaScript (83 KB gzipped) and 47 KB of CSS before the change; 166 KB (58 KB gzipped) and 27 KB after, including the screens added in this release.
- **Page cache.** A cache hit no longer writes to disk: a file accessed within the last hour keeps its modification time. The sorted page list of the 32 most recently read downloaded chapters is kept in memory, so turning a page does not re-read and sort the archive index. Images are shared between the cache, the disk writer and the response rather than copied.

## Categorized release notes (2026-10-25)

Release notes are divided into Added, Changed and Fixed sections (`.github/release.yml`) according to the label on each pull request: `changelog: added`, `changelog: changed` or `changelog: fixed`; `changelog: skip` excludes a pull request. The Changelog workflow assigns a label from the pull request title when the pull request is merged into main (`feat` to Added, `fix` to Fixed, all others to Changed) and does not override a label set manually. It runs on the push to main rather than on `pull_request_target`, which GitHub no longer allows on public repositories by default; a label set by hand before the merge still stands. Pull requests merged before this change carry no label and appear under Other.

Since 1.5.2 (2026-11-15) that list comes last. The notes open with a table of the downloads and then the version's section of `CHANGELOG.md`, which says in plain words what changed for readers. The Release workflow takes the section headed with the version, or else what is under `## Unreleased`. When neither has any text, it stops before tagging or building anything. So before a release, write its notes under `## Unreleased` (or under the version's own heading), then rename that heading to the version with the date.

## Two-factor authentication (2FA) and app passwords (2026-10-28)

- **Two-factor authentication.** Settings › Account › Two-factor authentication (2FA): Mango shows a secret as a QR code, a link and a key; the first code from the authenticator app turns it on (RFC 6238: SHA-1, six digits, 30 s, one step either way) and answers with ten recovery codes, shown once, hidden until asked for, with Copy and Download (a text file). Turning it on signs out every other browser of the account. Signing in then takes a code after the password: `POST /api/auth/login` answers 401 `code_required` until `code` is sent along. A code opens once (`users.totp_step`), and a recovery code opens once. Wrong codes count against the account, not the address, so a right password does not buy more tries. New recovery codes and turning it off take the password. An admin can only take it away from an account (`twoStep: false`), for a holder who lost both phone and codes; `mango reset-password` takes the owner's away as well.
- **App passwords.** Settings › Account › App passwords: a 16-letter password made for one reading app, shown once (hidden until asked for, with Copy), and revoked on its own (Revoke), which signs that app out. Mango keeps SHA-256 of it and of its MD5 (what KOReader sends). OPDS takes it in place of the account's password; an account with two-factor authentication takes nothing else there (401 `app_password_required`). An app password opens no browser session.
- Hosted Mango shows two-factor authentication too (2026-10-28, later the same day): the hosted sign-in page asks for the code when `code_required` comes back, and the account pages never sign in with a password. A reset of a forgotten password keeps the authenticator: only the owner of the hosting takes it away.

Routes, all under `/api/auth`: `two-step` (GET state, POST start, PUT confirm, DELETE turn off), `two-step/codes` (POST), `apps` (GET, POST) and `apps/{id}` (DELETE). Migration 015.

Checked by unit tests (the RFC's SHA-1 cases, base32, the whole flow) and end to end on Linux and Windows: setting up, a wrong first code, a spent code, a fresh code, a recovery code once, OPDS refusing the main password and taking an app password, taking it back; and in a browser, the QR code, the code step at sign-in and the recovery codes on a phone-wide screen.

Not checked: a real authenticator app scanning the picture.

## Signed-in devices, and API tokens (2026-11-14)

- **Signed-in devices** (Settings › Account): every browser signed in to the account, with when it signed in and was last used, and Sign out for each but the one asking. `GET /api/auth/devices`, `DELETE /api/auth/devices/<id>`; a device's id is a hash of its session's hash, so the list gives nothing away.
- **API tokens**: an app password made "For scripts (API)" is also a token for `/api`, sent as `Authorization: Bearer <token>`. It may do all the account can, or with **Read only** (2026-12-23, migration 020) only read: a list of `GET` routes in `auth.rs` (`READABLE`) says what, and a route not on it answers 403 `read_only`, so one added later is closed until it is named there. Settings, exports, backups, sources and accounts are not on it. Such a token opens no reading-app route either, since those move the reader's place. Plain app passwords still open only the reading-app routes. A wrong token slows its sender down, as a wrong password does; a right one opens even while its address waits. Revoking it takes effect at once. The routes are listed in `docs/api.md`, which a test keeps in step with the router.
- **Behind more than one proxy**: `MANGO_PROXY_HOPS` says how many stand in front (see the table above), so behind a CDN and a proxy of the owner's own, wrong passwords are counted by the address the CDN saw, not the CDN's own.

Checked by unit tests (`two_step` covers tokens, `callers_are_told_apart_by_network` the hops) and on Linux against a running Mango.

## The API's version, and updates in pages (2026-12-23)

- `GET /api/version` answers `api`, the version of `/api` (`API` in `version.rs`), now 1. Within one, routes and fields are only added.
- `GET /api/updates` takes `?after=`, `?unread=1` and `?limit=`. `next` holds the values the list is ordered by, of the last item given, so chapters found between two calls neither repeat nor skip one.

Checked by unit tests (pages of four add up to the whole list with chapters of one second; what a read-only token reaches and what not) and on Linux against a running Mango.

## Metrics, and the tray hears of new releases (2026-12-09)

- `GET /api/metrics` gives the account's and the server's numbers in the Prometheus text format: titles, chapters and unread chapters in the library, downloaded chapters, the download queue and its failures, titles whose last update failed, when the update and the backup last ran, whether the last backup copy worked, the page cache's size, whether the extension host runs and how often it started. A session or an API token reads it (`Authorization: Bearer`), so a monitoring tool needs no password. Checked with `promtool check metrics`.
- `mango newer` prints the newest release and its page when it is newer than the running one, from the release list Mango already keeps (Settings › About); nothing otherwise, and nothing with no database. It opens the database read-only.
- The desktop shell asks it once Mango is up and every six hours, and on a newer release puts "Mango 1.x.y is out" at the top of the tray menu, which opens the release page, and in the icon's tooltip. Only `https` pages are opened.
- Checked: `mango newer` on Linux in the container and on Windows, with and without a newer release. The shell was built for Windows and passed clippy; its tray was not run by hand.

## Limits for an account (2026-12-23)

**Settings › Account › Accounts › Limits** says what an admin keeps from an account that is not an admin's: 18+ extensions, or mixed ones too, and every source but those picked. The rating is the one an extension carries, not of each title; an extension that is not installed counts as unknown and is kept back.

- A limited account gets the extensions the admins have, as far as its limits allow, when they are set and whenever an extension is installed or updated. It has no say over repositories, extensions or a source's settings, since those would lead around the limits; those routes answer 403 `limited`.
- The limits are in the account's own database (`state`, which no route shows). Before every route of the API and of OPDS, `limits.rs` looks up the source behind the title, chapter or source asked for, and refuses what is past the limits. An id it cannot read is refused too.
- Titles past the limits are marked `barred` (migration 022): they leave the library, the history, the updates and the queue, and an import brings them in barred. When the limits are lifted they are back as they were, with their progress and files.
- Making the account an admin's lifts its limits.
- Not covered: chapters already kept on a device stay on it until the account signs out there, and backup files made earlier still name the titles in them.

Routes: `GET` and `PUT /api/users/{id}/limits`; `GET /api/auth` says `limited`.

Checked by unit tests (`limits.rs`), `e2e/limits.spec.ts`, and on Linux with a second account against a running Mango.

## Put right (2026-12-24)

- **An extension an admin removes goes from the limited accounts too.** They got it from the admins and cannot remove it themselves, so it stayed with them and in the host. One of their own, from before they had limits, stays.
- **`mango reset-password` also removes app passwords and API tokens**, as it does the other ways in.
- **An account is changed all at once or not at all.** A name that was taken used to leave 2FA already turned off.
- The last way in cannot be removed: a connection to a provider that is no longer set up does not count as one.
- **The proxy's password belongs to its address and name.** Changing either asks for it again; before, the kept password was sent to the new address.
- **One account's damaged library does not stop the others.** Mango logs it and starts; that account is answered with an error until its file is put right. The owner's still stops the start.
- `/index.html` asked for by name has the page's security headers too, and assets have `nosniff`.
- The library no longer offers a limited account to go on with a title its limits hide.

Decided, not changed: any admin may set the owner's password, and signing in through a provider does not ask for Mango's own 2FA code.

Checked by unit tests.
