# API reference

Every screen of Mango talks to the server through `/api`, and scripts can use the same routes.

**Signing in from a script.** In Settings › Account, make an app password "For scripts (API)", and send it as `Authorization: Bearer <token>`. The token can do whatever the account can, unless it is made **Read only**: then it may `GET` the library, categories, titles with their covers and notes, chapters with their pages and files, history, updates and the version, and everything else answers 403 `read_only`. Revoking it takes effect at once. A wrong token makes its sender wait, as a wrong password does; a right one opens even while its address waits. Plain app passwords open only the reading-app catalog (`/opds`) and reading sync (`/opds/kosync`).

**Versions.** `GET /api/version` says which version of the API this is, as `api`; it is `1`. Within a version, routes and fields are only added: ignore a field you do not know. Taking one away, renaming it or changing what it means makes the number higher, and the changelog says so.

**Shape.** Bodies are JSON unless a route says otherwise. Changes are `POST`, `PUT` or `DELETE`. A failure answers `{"error": {"code", "message"}}` with an HTTP status that fits; `webView` beside them names a source whose web view may help, because its site checks who asks or wants a sign-in. Ids are numbers, except source ids, which are 64-bit and travel as strings. Times are seconds since 1970 unless a field says otherwise. Field names are camelCase.

**Admins.** Accounts, invitations and the solver need an admin. Who may set the proxy depends on `MANGO_PROXY_SETTING`. Bringing in an extension that no account has yet needs an admin unless `MANGO_ANYONE_INSTALLS` is on. Feature doc 09 has the details.

A test in `api.rs` checks that every route the server answers is listed here.

For tools, [`openapi.yaml`](openapi.yaml) describes the same routes in OpenAPI 3.1, with what each one takes and answers. Another test checks that it has every route the server answers, and no other.

## Account and sign-in

| Route | What it does |
|---|---|
| `GET /api/auth` | Whether login is on, who is signed in, and whether a password is set yet |
| `POST /api/auth/setup` | Sets the first password |
| `POST /api/auth/login` | Signs in: `{name, password, code}`; sets the session cookie |
| `POST /api/auth/signup` | Makes an account from an invitation and signs it in |
| `POST /api/auth/logout` | Ends this session |
| `PUT /api/auth/password` | Changes the password: `{current, password}` |
| `GET /api/auth/two-step` | Whether two-step sign-in is on |
| `POST /api/auth/two-step` | Starts turning it on: answers the secret to scan |
| `PUT /api/auth/two-step` | Confirms it with a code from the app |
| `DELETE /api/auth/two-step` | Turns it off |
| `POST /api/auth/two-step/codes` | New one-time recovery codes |
| `GET /api/auth/apps` | App passwords and API tokens |
| `POST /api/auth/apps` | Makes one: `{name, api, readOnly}`; the answer carries it, this once |
| `DELETE /api/auth/apps/{id}` | Revokes one |
| `GET /api/auth/passkeys` | This account's passkeys |
| `POST /api/auth/passkeys/new` | Starts adding one: `{password}`; answers what the browser needs to make it |
| `POST /api/auth/passkeys` | Adds what the browser made: `{name, clientData, authenticatorData, publicKey, algorithm}`, the byte fields in base64url |
| `DELETE /api/auth/passkeys/{id}` | Removes one |
| `POST /api/auth/passkeys/challenge` | A challenge for signing in with a passkey |
| `POST /api/auth/passkeys/login` | Signs in with the answer: `{id, clientData, authenticatorData, signature}`; sets the session cookie |
| `GET /api/auth/provider` | Who this account is at the sign-in provider: `{joined}`, a name or null |
| `POST /api/auth/provider` | Leaves for the provider: `{join, password, folder}`; answers the `url` to open. `join` connects the signed-in account and takes its password |
| `DELETE /api/auth/provider` | Disconnects this account from the provider: `{password}` |
| `GET /api/auth/provider/back` | Where the provider sends the browser back to |
| `GET /api/auth/devices` | Browsers signed in to this account |
| `DELETE /api/auth/devices/{id}` | Signs one of them out |
| `GET /api/users` | Accounts (admin) |
| `POST /api/users` | Adds an account: `{name, password, admin}` (admin) |
| `PUT /api/users/{id}` | Changes an account (admin) |
| `DELETE /api/users/{id}` | Removes an account with its library (admin) |
| `GET /api/users/{id}/limits` | What is kept from an account, and the sources to pick from (admin) |
| `PUT /api/users/{id}/limits` | Sets it: `{content, sources}`, `content` being `everything`, `mixed` or `safe`, `sources` a list of ids or null for any (admin) |
| `GET /api/invites` | Invitations (admin) |
| `POST /api/invites` | Makes an invitation; the answer carries its code, this once (admin) |
| `DELETE /api/invites/{id}` | Withdraws one (admin) |

## Server

| Route | What it does |
|---|---|
| `GET /api/health` | Answers when the server is up |
| `GET /api/metrics` | The account's and the server's numbers in the Prometheus text format, for a monitoring tool; an API token works |
| `GET /api/version` | This Mango's version, the API's (`api`), and the newest release when one was found |
| `POST /api/version/check` | Asks the release list now |
| `GET /api/settings` | The account's settings, as one object |
| `PUT /api/settings` | Sets the keys given; `null` removes one; keys not named stay |
| `GET /api/solver` | The address Cloudflare checks are sent to (admin) |
| `PUT /api/solver` | Sets it (admin) |
| `GET /api/proxy` | The proxy sources reach sites through; the password is never sent back |
| `PUT /api/proxy` | Sets it |
| `GET /api/stats` | What the reading adds up to; `?tz=` is minutes the reader's clock is ahead of UTC |

## Stores, extensions and sources

| Route | What it does |
|---|---|
| `GET /api/stores` | The account's stores |
| `POST /api/stores` | Adds one: `{url}` |
| `POST /api/stores/refresh` | Reads every store's list again |
| `DELETE /api/stores/{id}` | Removes a store |
| `POST /api/stores/{id}/refresh` | Reads one store's list again |
| `POST /api/stores/{id}/accept-key` | Accepts a store's new signing key |
| `GET /api/catalog` | Extensions the stores offer; `?q=`, `?lang=`, `?content=`, `?state=`. The first page also lists the `languages` there are |
| `GET /api/catalog/{store}/{pkg}` | One extension in a store's list |
| `GET /api/extensions` | Installed extensions |
| `POST /api/extensions/update-all` | Updates every extension with a newer version |
| `POST /api/extensions/{pkg}/install` | Installs, or updates to the store's version; `?store=` when several list it |
| `DELETE /api/extensions/{pkg}` | Removes an extension |
| `GET /api/sources` | Installed sources |
| `PUT /api/sources/{id}` | Pins, hides or files a source: `{pinned, hidden, folder}` |
| `GET /api/sources/{id}/preferences` | What a source lets its user set |
| `PUT /api/sources/{id}/preferences` | Changes one: `{position, key, value}` (admin where only admins bring in extensions) |
| `POST /api/sources/{id}/web-view` | Opens the source's site in a browser on the server: `{width, height, scale}`, answers `{id}`. For whoever may change the source's preferences, without limits; an account has one open at a time |
| `GET /api/web-views/{view}` | What is new on the page since `?after=` and `?seen=`, waiting up to 20 seconds for it: a length in four bytes, that much JSON, and the changed part of the picture as a JPEG |
| `POST /api/web-views/{view}` | What the reader did: `{events: [{type, x, y, …}]}`; the types are in the host's `openapi.yaml` |
| `DELETE /api/web-views/{view}` | Closes it; the source keeps the site's cookies |
| `GET /api/sources/{id}/filters` | What a source's search can be narrowed by |
| `GET /api/sources/{id}/{kind}` | `popular`, `latest` or `search`; `?page=`, `?q=`, `?filters=` |

## Titles and chapters

| Route | What it does |
|---|---|
| `GET /api/manga/{id}` | A title with its chapters, and how reading goes through them: `reading`, with the chapter last opened, the scanlation group followed, and each chapter's uploads, the one to read first |
| `POST /api/manga/{id}/refresh` | Asks the source for the title and its chapters again |
| `GET /api/manga/{id}/cover` | The cover image |
| `PUT /api/manga/{id}/cover` | Sets a cover by hand; the body is the image itself |
| `PUT /api/manga/{id}/details` | Edits the details; edited fields stop following the source |
| `DELETE /api/manga/{id}/details` | Lets the details follow the source again |
| `PUT /api/manga/{id}/scanlators` | `order` of groups, `dedupe` for one upload per chapter, and `groupOnly` for following one group |
| `PUT /api/manga/{id}/note` | The reader's own note and rating: `{note, rating}`, 1 to 10 or null; both are set |
| `PUT /api/manga/{id}/gaps` | Says that chapters the list passes over are not missing, or are after all: `{from, to, hidden}` |
| `DELETE /api/manga/{id}/removed` | Puts away the note of the chapters the source removed |
| `POST /api/manga/{id}/merge/{other}` | Merges another title into this one |
| `DELETE /api/manga/{id}/merge/{other}` | Takes a merged title out again |
| `GET /api/manga/{id}/namesakes` | Library titles by the same name |
| `GET /api/manga/{id}/marks` | The title's page notes |
| `PUT /api/manga/{id}/library` | Adds the title to the library or takes it out: `{inLibrary}` |
| `PUT /api/manga/{id}/reader` | The title's reading mode and fit |
| `PUT /api/manga/{id}/chapters` | Marks chapters read, unread or bookmarked, or deletes their saved files: `{ids, read, bookmark, downloaded}`, where `downloaded` can only be `false`; without `ids`, all of the title's |
| `PUT /api/manga/{id}/categories` | The title's categories: `{ids}` |
| `PUT /api/manga/{id}/auto-download` | Whether new chapters download by themselves |
| `GET /api/manga/{id}/migrate/{to}` | The title beside the one it would move to |
| `POST /api/manga/{id}/migrate/{to}` | Moves or copies the title's place, progress and links |
| `GET /api/chapters/{id}` | What the reader needs to open a chapter |
| `GET /api/chapters/{id}/pages` | How many pages it has. This route and the two below answer 429 `source_busy`, with how long to wait in the message, while the source's site asks for fewer requests |
| `POST /api/chapters/{id}/pages/reload` | Fetches the page list again from the source |
| `GET /api/chapters/{id}/pages/{index}` | One page image; `?light=1` for a smaller JPEG |
| `PUT /api/chapters/{id}/progress` | Saves where the reader is: `{page, read}` |
| `PUT /api/chapters/{id}/marks/{page}` | Sets a note on a page |
| `DELETE /api/chapters/{id}/marks/{page}` | Removes it |
| `GET /api/chapters/{id}/file` | The chapter as a CBZ file |
| `DELETE /api/chapters/{id}/download` | Deletes a downloaded chapter's file |

## Library, history and updates

| Route | What it does |
|---|---|
| `GET /api/library` | Every library title with its counts, the categories, and where to go on reading: `resume` for the title read last, `open` for up to six others in progress |
| `POST /api/library/bulk` | One change to many titles at once: `{action, ids}` |
| `GET /api/categories` | The categories |
| `POST /api/categories` | Adds one: `{name, parent}` |
| `PUT /api/categories` | Puts them in a new order |
| `PUT /api/categories/{id}` | Renames one |
| `DELETE /api/categories/{id}` | Removes one |
| `GET /api/history` | Chapters read, newest first |
| `DELETE /api/history` | Clears the history |
| `DELETE /api/history/{chapter}` | Forgets one entry |
| `GET /api/updates` | New chapters of library titles, each once for a title that shows one upload per chapter, the last run's state, and what could not be checked: by title (`errors`) and by source (`problems`). `?limit=` up to 1000 (200), `?unread=1`, and `?after=` with the `next` of the answer before for the ones after it; `next` is null at the end |
| `GET /api/updates/fresh` | Only the number of new chapters |
| `POST /api/updates/run` | Starts a library update; `?failed=all`, or a source's id, asks only about the titles that could not be checked |
| `DELETE /api/updates/run` | Stops the one going on |

## Downloads and storage

| Route | What it does |
|---|---|
| `GET /api/downloads` | The queue |
| `POST /api/downloads` | Queues chapters, or titles' unread chapters: `{chapters, titles}` |
| `DELETE /api/downloads` | Empties the queue |
| `PUT /api/downloads/order` | Puts the queue in a new order |
| `POST /api/downloads/pause` | Pauses the queue |
| `POST /api/downloads/resume` | Resumes it |
| `POST /api/downloads/retry` | Tries again every chapter that gave up, and at once the ones waiting for a source that is down |
| `DELETE /api/downloads/{chapter}` | Takes one chapter out of the queue |
| `POST /api/downloads/{chapter}/retry` | Tries one chapter again |
| `GET /api/downloads/orphans` | Titles outside the library with chapters saved |
| `DELETE /api/downloads/orphans` | Deletes those files |
| `GET /api/downloads/read` | Saved chapters already read, and their size |
| `DELETE /api/downloads/read` | Deletes those files |
| `GET /api/cache` | What the account's page cache takes |
| `DELETE /api/cache` | Empties it |

## Import, export and backups

| Route | What it does |
|---|---|
| `POST /api/import/preview` | What a backup holds; the body is the `.tachibk` file itself |
| `POST /api/import` | Starts importing the body, or with no body the file just previewed |
| `GET /api/import` | How the import is going, and its report |
| `GET /api/export` | The library as a `.tachibk` |
| `GET /api/export/files` | Every downloaded chapter as one zip |
| `GET /api/export/files/size` | How big that zip would be |
| `GET /api/backups` | Backups kept on the server, and why the last one could not be made (`failed`) |
| `POST /api/backups` | Makes one now |
| `GET /api/backups/{name}` | One backup file |
| `DELETE /api/backups/{name}` | Deletes one |
| `GET /api/backups/remote` | Where backups are copied off the server (the secret is never sent back) and how the last copy went |
| `PUT /api/backups/remote` | Sets it: `{kind: "webdav" \| "s3", url, bucket, region, prefix, user, secret}`, kept only once a test file could be written there; an empty `secret` keeps the one set; then the newest backup is sent |
| `DELETE /api/backups/remote` | Stops copying; what was sent stays there |

## Trackers and notifications

| Route | What it does |
|---|---|
| `GET /api/trackers` | The trackers and whether the account is signed in |
| `POST /api/trackers/{id}/authorize` | Starts a sign-in through the tracker's own page |
| `POST /api/trackers/{id}/login` | Signs in, or finishes a sign-in |
| `DELETE /api/trackers/{id}/login` | Signs out |
| `GET /api/trackers/{id}/search` | Searches the tracker: `?q=` |
| `GET /api/trackers/{id}/unlinked` | Library titles with no link to this tracker |
| `GET /api/manga/{id}/tracks` | A title's tracker links |
| `POST /api/manga/{id}/tracks/{tracker}` | Links the title to an entry |
| `PUT /api/manga/{id}/tracks/{tracker}` | Changes the entry's status, score or dates |
| `DELETE /api/manga/{id}/tracks/{tracker}` | Removes the link |
| `POST /api/manga/{id}/tracks/{tracker}/refresh` | Reads the entry from the tracker again |
| `POST /api/notify/test` | Sends a message to the notification address |
| `GET /api/notify/header` | Whether a header goes with notifications, and its name |
| `PUT /api/notify/header` | Sets it: `{header: "Name: value"}`; empty takes it away |
| `GET /api/push` | The key browsers subscribe with, and how many devices hear |
| `PUT /api/push` | Adds a device's subscription |
| `DELETE /api/push` | Removes it |
| `POST /api/push/test` | Sends a note to every device |
