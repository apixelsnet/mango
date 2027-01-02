# Changelog

What changed for people who read with Mango, in plain words. Changes to how Mango is built and tested are left out; the release pages list every pull request. Versions follow `MAJOR.MINOR.PATCH`. Notes for versions before 1.5.2 are on the [releases page](https://github.com/apixelsnet/mango/releases).

## Unreleased

### Added
- **Mango Light: nothing else to install.** There are two Mangos to choose from now. **Standard** is the one you know, and nothing changes for you if you stay with it. **Light** is new: a much smaller download that needs no Java and uses less memory. About 3 in 100 websites do not work with it yet, so take Standard when you want as many as possible. You can change from one to the other at any time and keep your library: [the guide](https://github.com/apixelsnet/mango/blob/main/docs/install.md#changing-between-standard-and-light) shows how. With Docker, Light is the image `light`.
- **Mango tells you when your Java is too old.** Outside Docker, extensions run on the Java you installed. In November 2026 Java fixed serious security holes. When yours is from before that, or of a version that gets no fixes any more (22, 23, 24 and 26), Mango says so under Settings › About and in its log, with the version to install. In Docker there is nothing to do: the images bring a current one.

### Fixed
- **One of those holes is shut whatever Java you have.** The part of Java that has it (CVE-2026-114938) is now always switched off for extensions. Mango never used it as shipped, but flags of your own (`jvm_args`) could turn it on. The others only go away with a newer Java.
- **Two libraries with known security problems are gone**, one behind push notifications and one in the desktop app on Linux, and with them two that nobody looks after any more. Most of the others were brought up to date as well.

## 1.9.3 — 2026-12-31

### Added
- **A web view for sites that check who is asking.** When Cloudflare stops a source, Mango now says so and shows an **Open web view** button right there: you pass the check yourself in a browser on your server, and the source reads the site until it asks again, often after half an hour. It works for sites that want a sign-in too. You find it on every source's page, behind the globe button. It needs the `full` image, or Windows; an admin opens it, unless everyone may bring in extensions.
- **When a site turns your server away for good, Mango says that instead**, since no check gets you past it. A proxy may.
- **Several small Mangos can share one browser** (`mango web-view`), so a server with little memory has the web view as well.
- **Search in a folder.** Under the search field on Browse you pick what is searched: all sources, your pinned ones, or one of your folders. The search page has the same buttons, also when you move a title or add a source to it.

### Changed
- **A search asks all sources unless you pick otherwise**, also when you have pinned some. Before, it asked only the pinned ones then.
- **Folders stand above the other sources on Browse**, right after the pinned ones.
- **Moving a source to a folder has a window of its own.** It lists your folders, so one press moves the source, and has a field for a new one. The button that opens it shows a folder, filled when the source is in one; before, it looked like a handle to drag the source by.

### Fixed
- **A site that asks for fewer requests is left alone for a while.** When a site answered "too many requests" (HTTP 429), every page of the open chapter asked it again, which could keep a source blocked for hours. Mango now waits, for as long as the site says or half a minute at first, and tells you how long is left. A chapter you opened before stays readable meanwhile, and downloads from that site wait without using up their tries. Reported by gildedseat in [#122](https://github.com/apixelsnet/mango/issues/122).
- **More extensions work.** All 1,840 extensions of a public store were tried one by one. Sources that write translated text onto their pages, that turn or mirror parts of a page, or whose chapters are PDFs failed, or drew their pages wrong. They now show them as they should. In the image with the web view, sources that take a key or their page list from one no longer time out.
- **Long pages no longer fail when several load at once.** Some sources put their pages together from parts, which takes a lot of memory. Pages that did not fit beside others showed an error. They are now fetched again one at a time.
- **The server's log says which source failed and what it was asked for**, with the cause, so a problem with an extension can be reported in one line.

## 1.9.2 — 2026-12-29

### Added
- **Scanlation groups are dragged into order**, with a mouse or a finger. The arrow keys work on the handle too, and a press on it shows a button for each way. The two settings under the list are switches that say what they do when you point at them, or tap their name on a phone.

### Changed
- **One upload per chapter goes further.** Turned on for a title, it lists the upload you read, or else the one from the group you put first, the group you are reading, or the group with the most chapters. Another group's upload of a chapter you already have is no longer told of as new, or downloaded again by itself. It is off until you turn it on: ••• › Scanlation groups.
- **Switches no longer say On or Off beside them**: full, or to the right, is on.
- **Your order of groups decides who fills in** when the group you are reading has not uploaded the next chapter. Until now the group that went on longest came before it.

### Fixed
- **Chapters are not taken for the same one when a season starts over at chapter 1.** Titles showing one upload per chapter could hide the new season's.
- **Resume stays with the scanlation group you read.** Resume on a title's page and Continue reading in the library went through every group's upload of a chapter before the next chapter. They now go on to the next chapter, from the group you were reading, as the reader itself does. Reported by gildedseat in #119.

## 1.9.1 — 2026-12-27

### Fixed
- **The library's rows are level**, however long a title's name is. With a mouse, a long name keeps to one line and slides to its end while you point at the book; on a phone or tablet, and with "Reduce motion", every name has two lines.

## 1.9.0 — 2026-12-26

### Added
- **A new look, Obi**, named after the paper band around a Japanese paperback. The band in your accent color marks what there is to read: where to go on, what is new, how many chapters wait. Each part of Mango has a color of its own in the menu. All of it works with your theme, your accent and your custom colors, light or dark.
- **The look you know is one press away**: Settings › Appearance › Design › Classic. Nothing about it has changed.
- **Your library as a shelf of spines.** The third view beside covers and list. "Taller books for longer series" in Settings › Library lets long series stand out.
- **All the titles you are in the middle of** stand beside the one you read last, and go on from there.
- **Updates by day, as books.** Press a title to start its oldest new chapter, or its cover to see the title.
- **Volumes on a shelf** on a title's page, where its source names them. Press one to see its chapters alone.
- **Stats in the new look**: what you have read on a band, your library as one bar, and each month a book on a shelf.
- **Reading in the new look.** Pages turn like paper, the slider is your chapter's pages standing side by side, a saved page wears a ribbon, and the chapter that begins is named on the band. "Turn pages like paper" in the reader's settings switches the turning off.
- **Books that move**: they turn, lean and slide as you go through them, open a little under the mouse, and go along to their own page when you press them. "Reduce motion" turns all of it off.
- **Categories show what is in them**: the menu of all categories draws a few books of each, in their covers' colors.
- **Continue reading can be switched off**: Settings › Library › Library page takes it off the top of the library, in both looks.
- **Section colors**, a switch for the colors of the menu, and a preview of your colors in Settings.

### Changed
- **Adding a repository starts with a button.** The field for its address shows when you press it.
- **Lists use the room of a wide window**: extensions, sources and history go on in a second column.

### Fixed
- **Remote backups**: a destination picked right after opening Settings › Sources is no longer reset when the saved one loads.
- **Fields that a button brings up have the cursor in them**: the folder of a source, the library's search on a phone, the note of a saved page.

## 1.8.2 — 2026-12-24

### Fixed
- **Pages cut off half way are no longer kept.** When a source broke off in the middle of a page, half a picture could end up in your downloads for good. Mango now asks for it again.
- **Moving a title that is merged from several sources** takes all of them along, with what you read on each. The others used to disappear from the library.
- **Downloaded chapters a source has removed** stay in their place in the list, so next and previous lead to the right chapter.
- **Refresh from the source** asks every source of a merged title.
- **Merging titles keeps their tracker links.** The tracker stopped moving when only the merged title was linked. Titles merged before are put right too.
- **A full disk holds the download queue** and says so, rather than giving up on every chapter.
- **Restoring a backup** leaves merged titles merged, and no longer brings back titles you had removed.
- **Removing an extension** as an admin also removes it from accounts with limits.
- **Kept passwords stay with their address**: when you change the address or user name of the proxy or of the remote backup, its password is asked for again.
- **`mango reset-password`** also removes app passwords and API tokens.
- **Backups let go of are deleted from the remote place** also when it could not be reached the first time.
- **When something did not work, Mango says so**, with the reason, at the foot of the screen, and shows things as they are again. A failed pin, setting, download or "Add to library" used to look as if it had worked, or the reason stood out of sight.
- **Buttons that delete ask first**, all in the same way: a second press on "Really remove?". Deleting a backup, a passkey or an app password used to happen at one tap. A saved page that is removed can be brought back with Undo.
- **Settings that could not be loaded are no longer written over** by the next change.
- **Chapters kept on this device are whole.** One that broke off half way counted as kept. In Firefox, keeping a chapter waited forever for a question that is easy to miss.
- **Kept chapters open while Mango is down behind a proxy**, not only when there is no connection.
- **Moving many titles** says when a source did not answer, can look again, and no longer offers titles already moved after leaving the screen half way.
- **A chapter that finishes downloading** no longer takes back marks you made a moment before.
- In the reader, keys no longer turn pages behind the open settings, and the save key no longer throws away a page's note.
- An emptied field no longer sets a tracker to chapter 0. Search results are no longer cut to a third of their height. The Import screen follows an import that is running.
- Covers no title uses any more are deleted. Titles past an account's limits are no longer offered to go on with. Chapters with 1,000 pages or more are read in the right order.
- One account's damaged library no longer stops Mango from starting for everyone.
- **The same things look and work the same on every screen**: one switch for on and off, one way back, headings and buttons of one size, rows that light up under the pointer. On a phone, a row with many buttons puts them under its text rather than squeezing it.
- **Available extensions are narrowed to a language from a list**, instead of by typing its code.

## 1.8.1 — 2026-12-23

### Fixed
- **Downloads stay within your storage** where Mango is hosted with a limit. A long queue could run well past it before it was stopped; now it stops before the chapter that does not fit.
- **Mango says when a queue is too long for your storage**: about how many of the chapters waiting there is room for, on **Downloads**, on the title's page, and when you queue titles from the library.
- **Making room no longer fills up again by itself.** After the queue ran out of room, it asks before it goes on, so what you delete is not taken at once by chapters queued long ago.

## 1.8.0 — 2026-12-23

### Added
- **Extension updates are counted** on the **Extensions** button in Browse.
- **Updating extensions shows its progress**: a turning ring on the button of the one being updated, and for **Update all** a count ("Updating 2 of 5…"), a bar, the name of the extension being updated and "Waiting…" on the rest. Each one done says "Updated" beside its name; one that fails says why under it, and can be tried again.
- **Updates says what is wrong with a source**: titles that could not be checked are grouped by source, with the reason in plain words, since when, and what you can do: try again, update or find the extension, or move the titles to another source. Titles whose extension is missing show there too.
- **Titles with a problem that lasts** carry a sign in the library, and a filter shows only them. The title's page says why.
- **Word of problems**: Mango can tell you, where it tells you of new chapters, when a source has failed for 3 days, a backup could not be made or copied, or the disk is full. Turn it on under **Settings › Library**.
- **Missing chapters are pointed out**: a title's list says where its numbers pass chapters over, and the reader says so before going on. **Find elsewhere** looks for the title on your other sources and reads both together; **Not missing** puts a false alarm away.
- **Chapters a source removes are told of** on the title's page, with which and when.
- **Saved searches**: a search on a source, its words and filters, can be kept under a name and opened again with one tap.
- **CBR, RAR and PDF files** in the local folder are read like CBZ files. A PDF whose pages are pictures shows those pictures as they are; other pages are drawn.
- **Passkeys**: sign in with a fingerprint, face, screen lock or security key in place of the password and the 2FA code. Add one in **Settings › Account**; browsers allow it where Mango is opened over HTTPS by a name.
- **Sign in through your own provider** (OpenID Connect), for whoever runs the server to set up: see `MANGO_OIDC_ISSUER` in the README. Accounts are connected to it by their holders, or made at the first sign-in if you turn that on.
- **Limits for an account**: an admin can keep 18+ or mixed extensions from an account, or open only the sources picked. The account then gets the admins' extensions within those limits. In **Settings › Account › Accounts**.
- **Link your whole library to a tracker**: Mango looks for each title that has no link, ticks the ones found by the same name, and links those you confirm. In **Settings › Trackers**.
- **More like this** on a title's page: titles in your library that share its author or genres, and more from its source, found by the source's own filters.
- **Notes and ratings of your own**: write a note on a title and rate it from 1 to 10, seen only in your account. The library can be sorted by **My rating**. Backups carry both.
- **Read-only API tokens**: a token for scripts can be made to only read your library, chapters, history and updates.
- **The API has a version** (`GET /api/version` says `"api": 1`): within one, nothing is renamed or removed. `GET /api/updates` can be read in pages, and unread only.

### Changed
- **Settings are easier to scan**: each one shows its name and its control, and what it does pops up when you rest the mouse on it, or tap its name on a phone or tablet. Names and texts are shorter and clearer, so some settings are called something else now: **Still screen** is **Reduce motion**, for one. Notifications have a card of their own under **Library**.
- **Mango moves**: screens, covers, panels and messages come in smoothly, at whatever rate your screen refreshes. **Reduce motion** under **Settings › Appearance** turns it off, as does your system's own setting.
- **Titles that failed are tried again sooner**: after 30 minutes, then 2 hours, rather than at the next update.
- **Downloads wait for a source that is down** and go on by themselves when it is back, rather than giving up after 45 minutes. Other sources' chapters go on meanwhile.

### Fixed
- **A source that suddenly lists no chapters** for a title counts as failing. Its chapters were kept, but the check passed for one that worked, so a broken extension went unnoticed.
- **A backup that could not be made is tried again** after 15 minutes, and Settings says why it failed. It used to wait for the next day or week without a word.
- **Read chapters stay read when a source changes how it names its chapters' group**: some sources put the site's address there, and when the site moved, every chapter of a title came back unread and as new in Updates. Mango now recognizes the chapters by their number, and only what comes after them is new.
- **Moving a title to another source no longer fills Updates** with the chapters you already had on the old one.

## 1.6.1 — 2026-12-12

### Fixed
- **Gentler on sources**: opening a chapter that isn't downloaded no longer fetches 12 pages from the source at once. Mango fetches 2 ahead at first and more as you read on, so a chapter you only glance at costs the source a few pages, not a dozen. Turning pages stays as quick.
- **API tokens keep working after wrong passwords**: when someone got a password wrong from the same address as your scripts, as happens behind one router or proxy, Mango turned your API tokens away too until the wait ran out. A right token now always opens; wrong ones and passwords still wait.
- Security: extensions can no longer read Mango's own settings, such as the first-start password, from the extension host's environment. The host is only given what it needs to run.

## 1.6.0 — 2026-12-09

### Added
- **Backups copied elsewhere**: under **Settings › Sources**, each new backup also goes to a WebDAV folder or an S3-compatible bucket, so a lost server doesn't take your library with it. Mango checks the place when you save it, and deletes there the backups it lets go of here.
- **Saved views** in the library: name the filters, sort and search you use, and open them again with one tap. A new filter, **Updated this week**, keeps titles with a chapter out in the last seven days.
- **Metrics** for a monitoring tool at `/api/metrics`, readable with an API token.
- The desktop app's tray menu says when a newer Mango is out, and opens its page.

### Changed
- **Data saver turns itself on** where your phone or browser is set to save data, until you choose on that device under **Settings › Reader**.
- **Turning pages is quicker** for chapters that aren't downloaded: while you read a page, Mango already fetches the next ones from the source, so the next page doesn't wait on it.
- **On a slow connection** the reader loads more pages ahead.
- **What's new** under **Settings › About** is short now: only the releases newer than yours (or just the newest), each with what changed in plain words, the newest open and the rest folded. **Full notes** and **Every release and its full notes** open the whole list on the releases page.

### Fixed
- Security updates of the libraries Mango reads JSON and web addresses with: a crafted answer from a source could overflow the stack.

## 1.5.2 — 2026-11-15

### Added
- **Continuous chapters**: at the end of a chapter, the next one follows in the same reader, below in a long strip or as the next page in the page-by-page modes, with a line where one chapter ends. Dragging the scrollbar doesn't pull in chapters you skip past. Turn it off under **Settings › Reader**.
- **Data saver** under **Settings › Reader**: pages come smaller, for reading on mobile data. It is set on each device on its own, so your phone can save data while your computer at home doesn't.
- **Double-tap to zoom** in the reader: two taps zoom in where you tapped, two more zoom back out.
- **Fetch pages again** in a chapter's menu, for a chapter whose pages came through broken or changed on the source.
- **Stop** a library update under **Updates**.
- **Signed-in devices** in **Settings**, with **Sign out** for each, for when you forgot to sign out somewhere.
- **EPUB books** in your local folder, read in the book's own page order.
- **Your settings travel with backups**: a backup now carries your settings, and importing one fills in only the ones you haven't set. Where notifications go and how often updates run are never taken from a backup.
- **API tokens**, for scripts and other apps that talk to Mango, and a **header for notifications**, for a notification address that needs a key.
- **Pages at a time** for downloads, and download ahead now follows the scanlation group you read.

### Changed
- **The library keeps your place**: after you open a title and go back, the category, search, page and scroll position are where you left them. Asked for by folfoa in #47.
- Reading done while Mango can't be reached is saved once it answers again.
- A library update leaves a source that keeps failing for the next run, so the update finishes sooner, and checks titles that failed last time at the end.
- Backups keep the last three by default (was seven), and no new backup file is written when nothing changed.
- Titles you only saw while browsing, never opened, are cleaned up after 90 days.
- **Statistics** count days by your own clock.
- Importing a large backup uses much less memory.
- Installing an extension downloads it once instead of twice.
- On a Mango with several accounts, the page cache limit now covers all accounts together.
- The desktop app uses newer window, browser and tray parts. You stay signed in after updating.

### Fixed
- Chapters a source moves to new addresses keep what you read, and chapters that briefly disappear from a source come back with your progress instead of as new chapters.
- **Mark all read** keeps the time a chapter was first read.
- Moving a title to another source now also carries its page notes, the details and cover you changed by hand, and its scanlation group settings.
- A failed extension update keeps the version that worked.
- On a browser that several accounts use, one account can no longer see another's saved chapters.
- Unknown folders in Mango's data folder are set aside at start-up instead of deleted.
- A notification header you set replaces Mango's own instead of being sent twice.
- Security: the proxy and solver addresses can't be read or changed through an account's settings; the reading feed for other apps (OPDS) refuses requests from other websites; and covers are never fetched from addresses in your own network.
