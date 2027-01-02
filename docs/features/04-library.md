# 04 — Library and history

The home screen: what the user follows, and where they left off.

## MVP

- Categories: create, rename, reorder; a title can be in several.
- Views: covers, spines (in Obi) and a list.
- Sort: last read, last updated, unread count, title, date added.
- Filter: unread, downloaded, completed. Search by title.
- Unread badge on every title.
- Bulk select: mark read or unread, download, move category, remove.
- Continue reading: the most recent title, front and center.
- History: chapters read, by day; resume or remove an entry.
- Per-title settings: reader mode, auto-download.

## Data

SQLite, a database for each account: `manga`, `chapters`, `categories`, `manga_categories`, `history` and `settings`, beside what the other features keep.

## Notes

- The library must paint from the database alone. Nothing on this screen waits on the extension host.
- Must stay smooth at several thousand titles: virtualized grid, thumbnails cached on disk.

## Result (2026-10-10) — built

Code: `mango-reader/src/library.rs`; UI in `routes/Library.svelte`, `History.svelte`, `Settings.svelte`.

- The library comes in one answer, with counts per title; sorting, filtering and search happen on screen. Categories, bulk changes and the history are plain database work. None of it calls the host.
- "Last read" comes from the history, so marking chapters read in bulk does not shuffle the order.
- Continue reading is the chapter last opened if it is unfinished, else the next unread one of that title, from the scanlation group being read ([03](03-browse.md), "Resume").
- The grid is not a hand-made virtual list. Each card is marked so the browser skips laying out and painting the ones off screen.

Measured with 2,000 titles and 120,000 chapters, host asleep: the library call takes 35 ms (400 KB); in the browser the slowest frame while scrolling was 9 ms, a search took 5 to 26 ms, and going back to all titles 77 ms.

The bulk bar also downloads, and adds titles to a category; taking them out is done on the title page, and so is downloading new chapters by themselves (06).

## Done when

A library of 2,000 titles opens, scrolls and filters without visible lag, with the host stopped.

## Nested categories, pagination, bulk migration and statistics (2026-10-25)

Implementation: `library.rs` (`set_parent`, `stats`, the library query), `routes/Library.svelte`, `routes/MigrateMany.svelte` and `routes/Stats.svelte`.

- **Nested categories.** A category may be placed inside another (`categories.parent_id`; `POST /api/categories` and `PUT /api/categories/{id}` accept `parent`, where 0 means the top level). Selecting a category also shows the titles of all categories nested within it, at any depth. A category cannot be placed inside itself or one of its descendants. The parent is set in Settings › Library, and the library displays categories as a tree.
- **Pagination.** The "Library pagination" option (Settings › Appearance, stored per device) shows 24, 48 or 96 titles per page with navigation buttons, which suits e-ink devices that scroll poorly.
- **Bulk migration.** The selection bar offers "Move to other sources" (`#/migrate/many?ids=`). The user selects sources in order of preference. Each title is searched in those sources; the first result with the same name is chosen, otherwise the first result found. After review, the titles are migrated with the same options as a single migration (feature 12).
- **Statistics.** `GET /api/stats` and `#/stats` report the number of titles, titles started and completed, chapters read, days with reading activity and the current streak, chapters read in each of the last twelve months, and library titles by source, genre and status. Days and months are the reader's own: the page sends how far its clock is from UTC (`?tz=<minutes>`), so a chapter read late in the evening counts on that evening's day (2026-11-14; before, days were UTC's). The statistics are read on a connection of their own that only reads (`Db::read`), as an export is, so they do not hold up the reader's clicks.
- A title with merged sources includes their chapters in its counts; a title showing one upload per chapter counts chapters rather than uploads.

Verification: unit tests and `smoke.py` on Linux, and Chromium at both viewport sizes.

## Faster library and statistics (2026-10-26)

- Titles showing one upload per chapter are counted separately (`count_chapters`), and only those with uploads from more than one group or source: no other title can have a chapter twice. Before, every title paid for that counting, then threw it away. Statistics count titles with a lighter query of their own instead of building the whole library, and an index of read chapters (migration 014) speeds up the reading days and months.
- Measured with 1,000 titles (20 shown one upload per chapter, 10 merged into another), 300,000 chapters and 10,000 history entries: `GET /api/library` went from 190 to 67 ms and `GET /api/stats` from 252 to 91 ms, both answering exactly as before. A database from the previous version takes the new index on start.

## Undo, screen names and keyboard focus (2026-11-11)

Implementation: `lib/undoing.svelte.ts`, `lib/Undo.svelte`, `lib/named.svelte.ts`, `App.svelte`, `lib/api.ts`.

- **Undo.** Marking chapters read or unread, deleting saved files and taking a title out of the library (title page), marking titles read or unread and taking them out (library), and taking entries out of the history or clearing it show as done at once, with Undo in a bar at the foot of the screen (Ctrl+Z or ⌘Z too). Mango is told when the bar goes after 7 s, when another such action comes, when the screen is left, or when the page closes (the call is then sent with `keepalive`). Undo puts the screen back and nothing is sent, so a chapter's page is kept too. Reads made after a change is sent wait for it, so the next screen shows it. A change that fails says so in the same bar and puts the screen back as Mango has it.
- **Announcements.** The same bar, a polite live region, says what happened after adding a title to the library, putting titles in a category and queueing downloads from the library.
- **Screen names.** The browser's tab and history name the screen: "History · Mango", the title's name on its page, "Chapter 3 · Title · Mango" in the reader.
- **Focus on a new screen.** Opening another screen moves the focus to its heading, so a screen reader says where it is and Tab starts from the top. Moving within a screen (Settings' sections) does not, nor does a screen that puts the focus on a field of its own. A "Skip to content" button comes up on the first Tab.
- **Capitals.** Headings are written in normal case and set in capitals by CSS (`.caps`), because some screen readers spell out a word typed in capitals.
- **Contrast.** With the system asking for more contrast, secondary text is ink like the rest. In Windows' contrast themes a pressed button and the screen open in the menu take the system's highlight, and counts and tags keep a border.
- **Spelling.** Labels use US spelling ("Color wash", "Accent color", "Gray"). A reader background saved as "grey" is read as "gray".

Checked in Chromium against a mock API: marking all chapters read and pressing Undo, or Ctrl+Z, sent nothing; taking a title out and leaving the screen sent one call; a library "Mark read" was sent after 7 s; a history entry came back on Undo; the heading took the focus on each new screen and the tab names were right; the menu's current screen kept its highlight in forced colors. Not checked: a real screen reader, Windows' own contrast themes.

## Filter by source; search by maker and genre (2026-11-12)

Code: `routes/Library.svelte`, `library.rs`.

- The filter row has a source picker when the library's titles come from more than one source: "All sources", or one source by name. Titles whose extension is not installed are listed as "Not installed". The pick is kept with the other filters (`library.view`, as `source`); a source no longer in the library filters nothing.
- The search finds a title by its name, its author, its artist or a genre. A title page's author, artist and genre links open the library searched for them.

## The library keeps its place (2026-11-13)

Code: `routes/Library.svelte`, `lib/router.svelte.ts`. Asked for in #47.

- Coming back to the library from a title, with its Back button or the browser's, finds the same category, search and page, with the title that was opened where it was on screen. Opening the library from the menu keeps the category, search and page but starts at the top.
- They are held in memory for as long as the page is open, like the library itself; a reload starts again from All. A title page's author, artist and genre links open the library searched for them, in All, on the first page.
- The scroll is put back by the card, not in pixels. Cards off screen are not laid out until they come near (`content-visibility` in `lib/TitleCard.svelte`), so on a fresh shelf the rows above are only guessed at and a kept pixel offset landed rows away, further the deeper the scroll: 1,017 px off on a 400-title desktop shelf. The library notes the opened title's place in the list and its card's distance from the top of the screen, and on the way back scrolls until the card is there again, for up to 1.5 s as cards are laid out, ending it on a touch, the wheel or a key. A title that has moved in the list meanwhile (read, under "Last read") gets the router's pixel scroll instead.
- Before, the category belonged to the screen and went back to All each time it opened.

Checked with the Playwright MCP against the mock API with a 600-title library in nested categories, scrolled through with the wheel: phone grid, three trips in a row by both Back buttons; desktop grid twice; list layout; 24 a page on page 3. The opened card came back within 1 px each time, with the category and page kept. A reload starts from All; an author link opens All with the search. The e2e suite has a 400-title case that fails without the fix.

## Saved views and "Updated this week" (2026-12-09)

Code: `routes/Library.svelte`.

- **Updated this week** in the filters keeps the titles with a chapter out in the last seven days (`latestAt`).
- **Save this view** names the filters, sort, search and category in use. Saved views show as chips under the filters; one opens them all at once, and the chip of the view in use is pressed. Each has its own Forget button. They are kept in the account's settings (`library.saved`), so they follow the account to other devices and into backups; the layout (grid or list) is not part of a view.
- Checked by `e2e/views.spec.ts` (desktop, phone, Firefox), then in a browser against a server build with seven titles from a real source, one last updated three weeks before: the filter left it out, a view saved as "This week" was pressed, still there after a reload, opened the same six titles, and was in `library.saved`. No sideways scroll at phone width.

## Notes and ratings of one's own (2026-12-23)

A title's page has **My rating** (1 to 10) and **Write a note** (up to 10,000 characters), for any title, in the library or not. They stay in the account and are not sent to trackers. `PUT /api/manga/{id}/note` sets both; `GET /api/manga/{id}` gives them and `GET /api/library` the rating, by which the library can be sorted. A title with either is not let go as one only browsed past. Both go along when a title moves to another source, where the new one has none. Backups carry the note in the field Mihon-compatible apps use for theirs, and the rating in one of Mango's own (7002), which they skip; an import fills only what is empty. Migration 021.

Checked by unit tests (export and import, moving), `e2e/searches.spec.ts`, and on Linux with a real backup taken out and read into an empty Mango.

## More like this (2026-12-23)

**More like this** on a title's page (`lib/Similar.svelte`, `lib/similar.ts`) asks for nothing until it is pressed. From the library it takes titles by the same author or artist, then those that share two genres or more; a genre many titles have counts for less. From the title's source it takes what the source's own filters find: by the author, where there is a field for it, and by up to three genres, the most telling first, with fewer when that finds too little. That is at most five requests to the source. Labels that are no genre, such as a content rating or a language, are left out. No service outside the title's own source is asked.

Checked: `e2e/linking.spec.ts`, and in a browser on a real source.

## Spines, and the titles in progress (2026-12-26)

- The library can be shown as spines on a shelf, beside covers and list: all of one size, in their covers' colors, banded with their unread chapters. Size said how long a series is at first, and the shelf looked uneven: one of 340 chapters took the room of three. "Taller books for longer series" (Settings › Library › Library page, `library.tall`, off by default) lets a book stand taller in five steps, under 25 chapters and from 25, 60, 120 and 250, here and beside the band. Books stay equally thick. It is a view of the Obi design (07); Classic shows covers for it. A full shelf is filled to its end, and no spine is thinner than 44 pixels.
- **A category's little shelf** in the menu of all categories shows the books in it that were read last, four or on a phone three, each in its own cover's color and as tall as it is long, in the same five steps (`level()` in `lib/obi/back.svelte.ts`). Covers that have not been on the screen are fetched for their color when the menu opens: the small copies, four at a time, each once, and the menu does not wait for them.
- **Continue reading can be switched off**: Settings › Library › Library page (`library.resume`, on by default, for the account and in both designs). The strip with Resume on a phone goes with it.
- `GET /api/library` gives `open`, the other titles in progress, up to six, the one read last first. It is worked out as `resume` is and leaves out the same titles: removed from the library, merged into another, past an account's limits, or read to the end.

Checked by unit tests and `e2e/obi.spec.ts`.

## Level rows (2026-12-27)

In Obi the name stands under the cover, with the meter and the counts below it. A long name took up to three lines and pushed them down, so a row of covers was uneven. Every name now takes the same room (`.level` in `lib/TitleCard.svelte`):

- **With a mouse: one line.** A longer name ends in "…" and slides to its end and back while the mouse, or the keyboard's focus, is on the card (`slides()` in `lib/obi/moving.ts`). Whether it is too long is measured then and not before, so opening a large library measures nothing.
- **On a touch screen, and with "Reduce motion": two lines**, kept free also under a short name, since nothing there can bring out the rest. The whole name is on the title's own page.

Cards with nothing under the name (a source, the search) still give it up to three lines. Classic has the name on the cover and is level already.

Checked by `e2e/obi.spec.ts` with 210 titles, among them names of 120 letters, one word without a break and Japanese: every row level at five widths, all cover sizes and the largest size setting, in Chromium, a phone-sized Chromium and Firefox.

## When something is refused (2026-12-24)

- **The reason is told where it is seen.** An action that did not work says "That did not work: …" with its reason at the foot of the screen (`fail()` in `lib/undoing.svelte.ts`), wherever the page was scrolled to. What was shown ahead of the answer goes back: a pin, a folder, a setting, a queued chapter, a title added. Only a screen, or a part of it, that could not load shows a notice in its place, with "Try again".
- **One way to ask.** What cannot be brought back, and what takes many things at once, asks in its own button: "Really remove?" (`lib/Sure.svelte`). The second press does it; a press elsewhere, Escape or moving on with the keyboard takes the question back. This replaces three ways of asking, and buttons that did not ask at all: deleting a backup, removing a passkey, ending an app password. A saved page taken off the title's page offers Undo.
- **Settings that could not be read are not saved over.** The app asks for them again when the connection is back or another screen is opened; until then a change that would replace a whole list of settings is refused with the reason. A setting the server refused shows its old value again (`lib/prefs.svelte.ts`).
- **A title's page keeps what waits for Undo.** A chapter that finished downloading used to load the whole title again, which showed chapters marked read a moment before as unread. Only the chapters that left the queue change now.
- **Saved files are deleted in one call**, `PUT /api/manga/{id}/chapters` with `downloaded: false`, where each chapter was a request of its own.
- A chapter of the local folder has no Download button: it is a file already.

Checked by `e2e/refused.spec.ts` (desktop, phone, Firefox), a unit test of what a title's files are, and in a browser on a Linux server at both widths.
