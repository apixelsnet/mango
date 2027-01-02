# 06 — Updates and downloads

Find new chapters, and keep chapters on disk.

## MVP — updates

- Scheduled library update with a configurable interval. Manual "update now".
- Options: skip completed titles, skip titles with unread chapters, include or exclude by category.
- Per-source concurrency cap and rate limit so sources are not hammered.
- Updates screen: new chapters grouped by day.
- Failures listed per title with the reason; one failing source never stops the run.

## MVP — downloads

- Queue: add, pause, resume, reorder, cancel. Progress per chapter.
- Retries with backoff. Survives a restart. A source whose site asks for fewer requests is waited for without using up a chapter's tries (see 01).
- Saved as CBZ with `ComicInfo.xml`, at `downloads/<source>/<title>/<chapter>.cbz`.
- Reader uses the CBZ when present, no network needed.
- Per title: auto-download new chapters. Global option: delete after reading.

## Notes

- Updates and downloads start the host; the host stops again when the queue is empty and idle.

## Result (2026-10-10) — built

Code: `mango-reader/src/updates.rs`, `downloads.rs`; the reader's side is in `images.rs`; UI in `routes/Updates.svelte`, `Downloads.svelte`.

Updates
- A run takes the library titles whose extension is installed, grouped by source. Four sources at a time; within a source one title after another, a second apart. Each title is one chapter-list call.
- A chapter counts as an update when Mango first saw it after its title joined the library. A title's back catalog is never news.
- Options, all in Settings: the interval (12 hours by default, or only when asked), skip completed titles, skip titles with unread chapters, only or never certain categories.
- A title that fails is listed with the reason until a later run succeeds. Titles whose extension is gone are skipped.

Downloads
- The queue is a table, so it survives a restart; a chapter that was half fetched starts over. One chapter at a time, two pages at a time, written straight into the CBZ so memory holds two pages at most.
- A failed chapter waits 30 s, 2 min, 10 min, then 30 min; after five tries it is parked until the owner asks again.
- Files: `<data>/downloads/<source>/<title>/<chapter>.cbz`, pages `001…` in order plus `ComicInfo.xml`. Names are made safe for Linux, macOS and Windows. A chapter with a scanlator is named `<chapter> [<scanlator>]`. Only when another saved chapter of the title already has that name does the chapter id go on the end (`<chapter> (<id>).cbz`); a file left there that no chapter owns (from an earlier database, or copied back by a sync) is replaced, and the name stays plain. At start, saved files that got their id only because of such a leftover are renamed back to the plain name (and the database with them), so they need not be downloaded again.
- A downloaded chapter is read from its file and the source is never asked.
- Per title: download new chapters as updates find them. In Settings: delete a chapter's file once it is read.

Checked on Linux and Windows by `smoke.py` (64 checks in all): a 58-page chapter saved in 19 s as one CBZ with its `ComicInfo.xml`; with its page cache deleted and the JVM asleep it still read; an update found a chapter that had been removed from the database and queued it because the title asked for it. By hand: the queue went on after a restart, and both screens in a browser.

Not checked: the timer itself (only the rule it applies), a real overnight run, and delete after reading. A source that fails was checked on 2026-12-23; see "What fails, and what then".

## Waiting for the day (2026-10-12)

An option in Settings, off until switched on: a run leaves out the titles no chapter is expected of yet. Code: `expected` and `plan` in `updates.rs`, `rhythm` in `titles.rs`.

- A title's rhythm is read from the upload dates of its chapters: the middle one of the gaps between its last ten release days, from 1 to 28 days. Fewer than three days known, and the title is asked every run as before. A date still to come is not counted.
- A title is asked from the day before a chapter is expected to the day after, counted from its latest chapter. It is also asked once when such days went by unasked, so a Mango that was switched off catches up.
- After ten expected days with nothing new the days move apart, doubling up to four weeks. A series on a break is still looked at, only less often.
- It applies to "Update now" as well as to the timer. The Updates screen says how many titles were left out. A title's own refresh always asks.
- The title page shows the rhythm beside the status: Daily, Weekly, Every N days.

Checked by unit tests of the rule and the plan, and on Linux and Windows by `smoke.py`: a run with the option on asks the title or counts it as not due, without failures. By hand on Linux: a weekly title whose latest chapter was three days old was left out and counted.

Not checked: weeks of real runs. A series that changes its rhythm is found late by up to one of its old gaps.

## Keeping room

`MANGO_KEEP_FREE_MB` (off by default, 2026-10-18): while the disk under the data directory has less free than that, nothing is fetched and the queue is held (since 2026-12-24; before, each chapter used up its tries on it). `GET /api/downloads` says why in `stopped`, and it goes on by itself once there is room. A full disk would take the database's next write with it. Linux and macOS only. Checked on Linux with a real chapter: it was held back with that message and nothing was written.

## Keeping within the storage (2026-12-23)

Whoever runs Mango for others may name a file with `MANGO_HOLD_FILE`. Its line `storage <used> <of>` (bytes) says what the reader's files may take, and `full` that they take it. Both come from outside and minutes late, and a quick source can fill a good part of a small plan in that time. So Mango measures the files itself. Code: `mango-reader/src/room.rs`, used by `downloads.rs`.

- Before each chapter everything in the data directory is added up as it lies on the disk, every account's files, the page caches and the extension host's class archive (`host/host.jsa`) left out. The queue stops when what is left (less a hundredth of the storage) is under the weight of a usual chapter: the mean of those saved, 8 MB before there are any. A chapter that turns out larger than what is left is given up part way and stays queued.
- Out of room, the setting `downloads.forRoom` holds the bytes that were missing, and nothing is handed out until `POST /api/downloads/resume`. Deleting something does not start the queue again: `GET /api/downloads` then says `asks`, and Downloads offers **Go on**. With nothing left of the old queue, a chapter queued anew is fetched at once.
- `full` by itself also holds the queue. It asks afterward only when the files measured here agree: the line can be out for a moment.
- `GET /api/downloads` and `POST /api/library/bulk` (`download`) say with `fits` about how many of the chapters waiting there is room for, or null when for all. Measured at most every half minute, and only while something waits.
- Without the file, or without its `storage` line, nothing is measured and nothing changes.

## Done when

An overnight update finds new chapters, auto-downloads them, and they open with the network unplugged.

## Notifications, grouped updates and download maintenance (2026-10-25)

Implementation: `notify.rs`, `updates.rs`, `downloads.rs` (`retry_all`, `orphaned`), `routes/Updates.svelte` and `routes/Downloads.svelte`.

- **Notifications.** When a library update finds new chapters, a message is sent to the address configured in Settings › Library (`notify.url`). Three formats are supported: an ntfy topic (plain text with a title), a Discord webhook, and a generic JSON webhook receiving `{event, count, chapters: [{mangaId, title, chapterId, chapter}]}`. Up to twenty chapters are listed by name and the remainder are counted. Because the address is supplied by the account, it is subject to the same restrictions as repositories (`net.rs`): HTTPS and public addresses only, unless `MANGO_STORES_LOCAL=on` is set. `POST /api/notify/test` sends a test message. An address that asks for a key (an ntfy topic behind an access token, a webhook that wants one) gets a header with each message, set under the address as `Name: value` (`PUT /api/notify/header`, 2026-11-14). It is kept apart from the other settings: `GET /api/settings` never shows it, and its own route gives back only its name. A delivery failure is logged and does not cause the update to fail. Web Push is described below.
- **Grouped updates.** The Updates screen groups each day's chapters by title. A title with several new chapters appears as a single expandable row with a button to download all of them.
- **Retry failed downloads.** All failed downloads can be retried at once (`POST /api/downloads/retry`).
- **Downloads of removed titles.** Settings › Downloads lists titles that are no longer followed but still have downloaded chapters, with their total size, and can delete those files (`GET` and `DELETE /api/downloads/orphans`). Reading progress is retained.
- **Downloads of read chapters.** Settings › Downloads also counts the downloaded chapters already read, with their total size, and can delete those files (`GET` and `DELETE /api/downloads/read`). The chapters stay in the library, marked read.
- **Page cache.** Settings › Downloads shows what the account's page cache takes and can empty it (`GET` and `DELETE /api/cache`). Covers, downloads and local titles stay.
- Titles merged into a library title are updated with it and inherit its categories and its automatic download setting; their chapters are listed under it.
- The Updates, Downloads and Import screens poll the server only while the page is visible (`every` in `lib/util.ts`). The update badge in the menu uses `GET /api/updates/fresh`, which performs one query instead of three.

Verification: unit tests and `smoke.py` on Linux, including the rejection of a test notification addressed to the local machine.

Not verified: delivery of an update notification to a real ntfy, Discord or webhook receiver.

## Web Push (2026-10-25)

A device can show a notification of new chapters with Mango closed, without a native app. Code: `mango-reader/src/push.rs`, `ui/src/lib/push.ts`, the end of `ui/public/sw.js`.

- **The toggle.** Settings › Library › "Push notifications", one per device and per account. Turning it on asks the browser for permission, subscribes with the account's public key and sends the subscription to `PUT /api/push`; turning it off unsubscribes and calls `DELETE /api/push`. Signing out turns it off for that device. "Send a test" (`POST /api/push/test`) sends to all of the account's devices and reports how many accepted.
- **Where it works.** Android and desktop browsers (Chrome, Edge, Firefox, Safari) from the page itself; iPhone and iPad (iOS 16.4 or later) only after Add to Home Screen, which the toggle explains in place of the switch. HTTPS is required, or an address on the same machine; a Mango served over plain HTTP on a home network shows why it cannot.
- **Sending.** After an update that finds new chapters, every subscribed device receives "N new chapters" with up to five named, alongside any ntfy, Discord or webhook address. Tapping the notification opens Updates. A newer notification replaces the previous one.
- **What happens on each device.** Every subscribed device of the account receives the same message; each decides how to show it:

  | Device and state | What the reader sees |
  | --- | --- |
  | Computer, Mango open in the window in front | No system notification. A notice in the corner of the page with Open and Dismiss, gone after 12 s; the count beside Updates goes up. |
  | Computer, Mango in a background tab, a window behind others, or closed | A system notification. Clicking it brings an open Mango forward at Updates, or opens one. |
  | Android, Mango open on screen (browser or home-screen app) | As on a computer in front: the notice in the page, above the bottom tabs. |
  | Android, Mango in the background, closed, or the phone locked | A system notification, on the lock screen too. Tapping it opens Mango at Updates. |
  | iPhone or iPad, home-screen app (iOS 16.4+) | Always a system notification, open or not, because WebKit cancels a subscription whose pushes show nothing; an open Mango only updates its count. In Safari itself, without Add to Home Screen, nothing: the toggle says so. |
  | Any device off or offline | The push service keeps the message for 24 hours and delivers it when the device is back. |
  | Reading a chapter | No notice over the reader; the count is updated for when the reader is closed. |

  A newer notification replaces the one before rather than stacking. Reading the chapters on one device does not clear the notification on another.
- **Security.** Each account has its own P-256 signing key (VAPID, RFC 8292), created on first use and stored in its database (`push_key`, migration 013), not among its settings. Messages are encrypted for each device (RFC 8291, `aes128gcm`), so the browser's push service sees only the size and the time. Subscription addresses come from the browser and are held to HTTPS and public addresses (`net.rs`), whatever `MANGO_STORES_LOCAL` says. A device whose push service answers 404 or 410 is forgotten. At most 20 devices per account.
- **Cost.** About 0.2 MB of binary for `p256`, `hkdf` and `aes-gcm`.

Verification: unit tests for the RFC 8291 example message byte for byte, the signed token, address checks and keeping devices; `smoke.py` passed on Linux. On the server, local and plain-HTTP addresses were refused and a made-up Mozilla subscription was forgotten after its push service answered. In Chrome against a Windows build on the same machine: the toggle subscribed through Google's push service, "Send a test" was delivered and shown by the service worker, turning it off removed the device on both sides, and signing out did the same.

Not verified: an iPhone, Firefox and Safari delivery, and a notification sent by a real update run (that path shares the code of the test).

## Download state on the title page and Updates (2026-10-29)

Each chapter row says where its download stands, so a chapter just sent to the queue is visible as such. Code: `lib/queue.ts`, `lib/DownloadTag.svelte`, used by `routes/Title.svelte` and `routes/Updates.svelte`.

- Tags beside the chapter: **Saved** (filled), **Queued** (or **Paused** / **On hold** when the queue waits, **Retrying** after a failed try), the percentage while it is being fetched, and **Failed** (dashed, the reason on hover).
- The row's button follows: download, cancel while queued or fetching, try again once failed, delete once saved. "Download the unread chapters" and the picked "Download" leave out chapters already queued.
- A line over the list counts the title's chapters in the queue, with paused, on hold and failed, and links to Downloads.
- The page reads `GET /api/downloads` once after the title, not before its first paint, and again every 2 s only while one of its chapters is queued or being fetched (and the page is in view). A chapter that leaves the queue makes the page read the title again, so it turns Saved without a reload.
- Updates does the same for the chapters it lists, and reads the queue again when a run ends, since a run queues chapters of titles set to download them. A title's grouped row shows Saved once all its new chapters are, otherwise the tag of the one being fetched or waiting.
- While picking chapters on a phone, the actions along the bottom wrap onto several lines; the list's bottom space follows the bar's real height, so the last chapters scroll clear of it.

## Skip titles not started (2026-10-28)

The option `updates.skipUnstarted` (Settings › Library, off by default) leaves out of a library update every title whose chapters were all left unopened: none is read and none has a page turned. A title with no chapters at all is still asked, since there is nothing to start on. Code: `plan` in `updates.rs`; checked by its unit test.

## Saved as a folder (2026-11-12)

Code: `downloads.rs` (`Sink`, `place`, `remove`, `size_of`), `images.rs` (`read_folder`), `files.rs`; UI in Settings → Downloads.

- **Save chapters as** (`downloads.format`): "CBZ file" (`cbz`, the default) or "Folder of pages" (`folder`). A folder is `<data>/downloads/<source>/<title>/<chapter>/`, holding `001…` and `ComicInfo.xml`. It is written as `<chapter>.part/` and renamed when whole, as a CBZ is. Changing the setting leaves chapters saved already as they are; both kinds read the same.
- Every saved chapter, CBZ or folder, carries its `ComicInfo.xml`: the series, chapter name and number, group, makers, genres, summary, language and page count, for other comic apps when the files are moved out of Mango. There is no setting to leave it out.
- A folder chapter is read page by page from its files in name order; `ComicInfo.xml` and hidden files are no pages. Reading apps and "Save as a CBZ file" get it packed into a CBZ on request, as a chapter that was not downloaded is. "Export my files" puts it in as a folder, which the local sources read too.
- Deleting a chapter removes its folder. A path from the database is only read, counted, exported or removed when it stays inside the downloads folder (`saved_at`). Sizes for "Titles not in the library" and "Chapters already read" count a folder's files.

Checked by unit tests (a folder written and removed, its size, paths kept inside the folder, pages read from a folder in order, an export holding a folder chapter), and on Linux by `smoke.py` and a script against a real source that saved one chapter as a folder and one as a CBZ, read a page from the folder, packed it as a CBZ, and deleted both. The setting was checked in a browser.

## Chapters under new addresses (2026-11-14)

Chapters were matched to what Mango had by address only. When a source listed the same chapters under new addresses (a redesigned site, chapters uploaded again), every old chapter not on disk was deleted with its read mark, page, bookmark, history and saved pages, and each came back as new and unread, sending word of the whole back catalog. Now, when chapters leave and arrive in the same answer, an arrival takes over the row of a chapter that left when their numbers agree to the hundredth (or, with no number, their names, as for moving a title to another source) and their scanlation groups agree. The row keeps everything and only its address changes, and it is not news. Only one-to-one matches count: when two chapters that left, or two that arrived, share a number and a group, none of them is matched. A first fetch is never matched. Built in `titles.rs` (`readdressed`), checked by the unit test `new_addresses_keep_what_was_read`. A chapter a source leaves out of one answer and lists in a later one is covered by "Chapters left out of one answer" below.

## A source that renames its groups (2026-12-20)

The match above needed the scanlation groups to agree, so it missed a source that names the group otherwise after a change. One extension puts the site's mirror domain in the group; when the site moved to another mirror, every chapter of a title left under the old domains and arrived under the new one, and on a hosted account 206 chapters came back unread and as news while 408 read ones were remembered in `chapters_left`, never to be matched. Reproduced by tests against 1.6.1 before the fix: chapters at new addresses with the group dropped came back with nothing read and all as news; one listed twice lost its read mark.

Now:
- `readdressed` matches in two passes: number (or name) and group, then, among what is left, number alone. Still one to one.
- Chapters that leave and could not be matched (several uploads of one number) give what was read of them, by number and whatever their group, to the chapters arriving with that number in the same answer (`Leaving`). Those are not news, and keep the earliest time the old ones were first seen.
- When half or more of a title's chapters leave in one answer, the source moved the title: a chapter arriving at or below the highest number that left is not news, and one at or below the highest number read is read, as when a title moves to another source.

Checked by the unit tests `new_addresses_keep_what_was_read`, `a_source_that_renames_its_groups_keeps_what_was_read` and `a_source_that_renumbers_keeps_the_place_reached`, and by the reproduction of the hosted case (two mirrors as groups, then a third) passing after the fix and failing before it.

## Chapters left out of one answer (2026-11-14)

A source that leaves some chapters out of one answer (a page of its list that failed) used to have them deleted, with what was read of them, and they came back as new chapters at the next update. Now a chapter that leaves is remembered for 90 days in `chapters_left` (migration 017): its number to the hundredth or its name, its group, read mark, page, bookmark, read time and first-seen time. When a chapter with the same number and group arrives again, it takes all of that back and is not news. Each memory is used once; older ones go at the next update of the title. History and saved pages still go with the deleted row. Built in `titles.rs` (`remember_left`, `came_back`), checked by the unit test `chapters_left_out_of_one_answer_come_back_as_they_were`.

## Stopping an update, and a source that is down (2026-11-14)

- **Stop.** `DELETE /api/updates/run` stops the library update going on: the titles being asked about finish, no other is asked, and what was found so far is kept and sent word of. The Updates screen shows Stop beside the progress while an update runs, and "Stopped" after it.
- **A source that is down** used to cost its whole wait for each of its titles, in every run. After 3 failures in a row, a source's other titles are left for the next run and listed under the update's failures as "Not checked: the source failed for 3 titles in a row in this update". Titles that failed in the run before are asked last, and a title left unchecked keeps its earlier error, so titles a source removed cannot hold the others back for good: each run moves the ones that failed behind the rest. On Linux, with 8 titles of one source broken ahead of a working one, the working one was asked by the third run.
- **Old titles.** At the end of each update, titles that were only ever shown while browsing are let go: not in the library, not shown or opened for 90 days (`manga.seen_at`, migration 017), with nothing read, begun, bookmarked or saved, no history, notes, categories, tracker links, edits, reader settings or merges. SQLite then tidies its statistics (`PRAGMA optimize`), and the file is packed (`VACUUM`) when more than a quarter of it is free. Titles stored before the migration count as seen on the day it ran.

Checked by unit tests (`titles_only_ever_shown_are_let_go`); stopping and skipping were run against a real library on Linux.

## Download speed, and downloading ahead (2026-11-14)

- **Pages at a time** (`downloads.pagesAtOnce`, Settings › Downloads): 1 to 6 pages of a chapter fetched side by side, 2 unless set. Pages are still written in order, and memory holds that many pages at most.
- **Download ahead follows the group being read.** The reader's view (`GET /api/chapters/<id>`) carries `ahead`: the next ten chapters in the order the reader opens them, following the scanlation group being read and filling in where it has none, as the reader does. Downloading ahead queues those, not every upload listed after the chapter. Checked by the unit test `reader_stays_with_the_group`.

## What fails, and what then (2026-12-23)

Failures used to be a list of titles with an error each, and some were not seen at all. Code: `problems.rs`, `updates.rs`, `downloads.rs`, `backups.rs`; migration 018; UI in `routes/Updates.svelte` and `lib/problems.ts`.

- **An empty chapter list is a failure.** A source that lists no chapters for a title that had some keeps what is here, as before, but no longer counts as a check that worked (`no_chapters`). A source whose reading of the site broke used to look healthy for ever.
- **Kinds.** Every failure is sorted into one: down, blocked, busy, slow, gone, empty, extension, unchecked, disk or error (`problems::kind`, from the error's code and the HTTP status in its text). `update_errors` keeps the kind, since when, and how often in a row.
- **Could not be checked**, on Updates: a row a source, with what is wrong in words, since when, when it is asked again, and what can be done: Try again (`POST /api/updates/run?failed=<source>`), Update the extension when a store has a newer one, Find the extension when it is not installed (those titles were left out without a word), and Move, which opens the bulk move with the titles filled in.
- **Tried again sooner.** A title that failed is asked again after 30 minutes, then 2 hours, then with the regular runs. A page or an extension that is gone is not. Nothing is asked again when updates run only on request, or after Stop. What such a round finds is added to the last run's numbers on the screen.
- **In the library**, a title carries a sign once its problem lasts (three failures in a row, or a kind that trying again does not mend), and "Has problems" filters for them. The title's page says why and since when.
- **Downloads wait for a source that is down.** When three chapters of one source fail one after another by the site's fault, its others are left alone for 10 minutes, then 30, 2 hours and 6 hours, while other sources go on. The first chapter that comes through ends it. A chapter given up on during an outage is queued again when its source answers, in the queue or in a library update, three times at most.
- **Backups.** The interval counts from the last backup made. It used to count from the last one tried, so a backup that could not be written waited a whole interval, with a line in the log only. Now it is tried again after 15 minutes, and Settings says why it failed (`failed` in `GET /api/backups`).
- **Word of problems** (`notify.problems`, off by default): the notification address and the devices with notifications on are told when a source has failed for 3 days, a backup could not be made or copied off the server, or downloads stopped because the disk is full. Once for each, until it is over. A webhook gets `{event: "problems", count, problems: [text]}`.

Reproduced first: unit tests for the empty list and the failed backup failed on the code before. Checked by unit tests, `e2e/problems.spec.ts`, and on Linux against a real source whose site was made unreachable in the container: the panel, the round after 30 minutes, four downloads held after three failures, all of it clearing once the site was back, and an alert that came to a webhook once and not again ten minutes later.

## Chapters missing and chapters removed (2026-12-23)

Code: `gaps.rs`, `titles.rs`; migration 019; UI in `routes/Title.svelte` and `routes/Reader.svelte`.

- **Missing.** A title's list shows a row where chapter numbers are passed over: "Chapters 41–43 missing", with Find elsewhere (search for the title on the other sources; the one picked is merged in, and its chapters fill the list) and Not missing, which puts the row away for good, with Undo and "Count again" under the list. In an order by date, or narrowed by a filter, the rows stand over the list instead.
- **The reader** says so before it goes on over a gap: paged modes stop once at the last page, a strip says it between the two chapters. Auto-scroll goes on with a short word.
- **When numbers mislead.** Only whole numbers count, whatever upload or season has them, so numbering that starts again each season names only what every season lacks. "Ch. 41-43" stands for three. A gap is not named when a chapter without a number stands in it, when more than a quarter of the chapters have none, or when it is longer than 50 and than the title's own list (numbers made of dates). Chapter 0 is never missed.
- **Removed.** For a title in the library, a note says how many chapters its source stopped listing, which, and when, from what is remembered for 90 days in `chapters_left`. A chapter whose number is still listed, by another group or another merged source, does not count. OK puts the note away until more are removed.
- Both come with `GET /api/manga/{id}` (`gaps`, `removed`), worked out from chapters it reads anyway; `GET /api/chapters/{id}` has `skipped`. No page makes another request.

## Put right (2026-12-24)

- **Chapters a source no longer lists keep their place.** A downloaded chapter that left the source's list kept its old number in the order while the others moved on, so it drifted up the list, and the reader's next and previous went wrong with it. It now stays between the chapters it stood between.
- **"Refresh from the source" asks every source** of a title merged from several, not only the first.
- Chapters of the local source are not queued: they are files already. What an account's limits hide is not counted or deleted with "Read chapters".
- File names Windows keeps for devices (`COM1`, `LPT1`, `con.txt`) get a `_` before them.

Checked by unit tests.

## One upload of a chapter is news (2026-12-29)

A title that shows one upload per chapter (feature 03) was told of every group's upload of a new chapter, and each was saved.

- An upload of a chapter that was here already, or that came along with another in the same look, is marked `chapters.again` (migration 025). For such a title Updates, the number in the menu and notifications leave it out. The mark is made whatever the title shows, so turning the setting on or off changes the list at once; chapters found before the migration carry none and stay as they were.
- Updates count a chapter as read when it was read in another upload found with it or later. "Skip titles with unread chapters" goes by the same: an upload that is hidden and unread no longer keeps a title from being checked.
- Automatic download saves what is news. A later upload is saved as well only when the order of groups the reader kept puts it first and the chapter is still unread.
