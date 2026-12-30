# 03 — Browse and search

Find titles on installed sources and open their title page.

## MVP

- Per source: Popular, Latest (when supported), Search.
- Filters from the source: Header, Separator, Select, Text, CheckBox, TriState, Group, Sort.
- Global search across chosen sources, run concurrently with a per-source timeout. Slow or failing sources never block the others.
- Title page: cover, details, chapter list, source link.
- Add to or remove from the library from any list. Titles already in the library are marked.
- Per-source preferences screen (230 extensions have one).
- Source list: pin, hide, filter by language.

## Notes

- Covers and pages are fetched through the host, never directly, so each source's headers and cookies apply.
- Errors from a source are shown as that source's error, with retry.

## Result (2026-10-10) — built, with one gap

Code: `mango-reader/src/titles.rs`, `images.rs`; UI in `mango-reader/ui/src/routes/` (`Browse`, `Search`, `Source`, `Title`, `Extensions`).

- Every title a source shows is stored, in the library or not, so it has an id, a cached cover and a place for chapters. A title page opens from the database; details and chapters are fetched the first time and on request.
- Global search asks each source on its own, five at a time, with a 30 s limit each. It covers pinned sources if there are any, else the sources in the languages picked on Browse. Until 2026-11-12 it stopped at 20 sources; see "Global search: pinned or all" below. It starts from the field at the top of Browse, and its results carry the field for another try. Until 2026-10-13 the field was in the header of every screen, where it stood beside the library's own and was taken for it.
- The source list keeps to English until other languages are picked, or to every language when no source is English. The language pills sit behind a small button in the page head; "All" lifts the limit.
- Covers and pages go through the host and are kept on disk. Only what is recognizably an image is passed on to the browser.
- A JPEG cover over 256 KB is decoded at a half, quarter or eighth of its size (no smaller than 600×900) and saved again before it is kept or sent, one at a time; some sources hand out 10 to 20 MB scans. Other formats, progressive JPEGs over 16 MP and covers with an EXIF turn are left as they came.
- Checked on Linux and Windows by `smoke.py` (popular 0.3 to 0.7 s, title with chapters 0.9 s, cover 0.1 to 0.3 s) and by hand in a browser.

Not built:
- The source link opens the source's site in a new tab. It is put together from the source's base address, so it is missing for sources whose title keys are not paths.

## Filters (2026-10-12)

A source's page has a Filter button beside its lists. It opens the source's own filters, the ones other Mihon-compatible apps show for it: `GET /api/sources/{id}/filters`.

- Code: `mango-reader/ui/src/lib/SourceFilters.svelte`, `Titles::filters` and `browse` in `titles.rs`. The host's side is in feature 01.
- The list is asked for when the panel is first opened, not with the page. It is kept, with what was set in it, while the page stays open.
- A checkbox is a pill, a tri-state a pill that goes round with it, without it, either way. Select and sort are drop-downs, sort with a direction beside it. A group is folded, with a count of what is switched on inside.
- Search sends only the filters that were set to something else, as `filters=[{position, state}]` on the search address, with the words typed if there are any. A search by filters alone shows as "Filtered".
- Reset asks the source for its list again, since some sources fill theirs in only after a first look at the site, and goes back to Popular.
- Global search and migration send no filters: the source's own list as it makes it, as in other Mihon-compatible apps.

Checked on Linux and Windows by `smoke.py`, and by hand in a browser against a real source with all the kinds but text: a tag set with and without, words and filters together, close and open again, Reset, and a phone's width.

Not checked: a text filter in a browser, and a source whose list changes between the read and the search. Such a search is refused when a place no longer holds a filter of that kind; Reset reads the list again.

## Chapter list (2026-10-12)

The title page's list can be put in order, narrowed and bookmarked. Code: `routes/Title.svelte`; `Titles::bookmark` in `titles.rs`.

- One button over the list, "Sort & filter", opens both; the list's head keeps to three controls. What it opens is drop-downs, not a row of buttons.
- Order: the source's own, by chapter number, or by upload date, each either way round. It is one setting for every title, kept on the server (`title.view`) like the library's.
- Filter: all chapters, or only the unread, the downloaded or the bookmarked, one at a time; and one scanlation group when the title has more than one. It lasts as long as the page is open.
- A row keeps to two buttons: download, and one that opens the chapter's own menu, where it is marked read or unread and bookmarked. "Mark read up to here" also marks every older chapter, in the source's order and whatever the filter shows; only the unread ones are sent, so chapters already read keep their read date.
- Selecting, as in other readers: a long press on a row, "Select" in the head or in a chapter's menu, or a shift-click starts it. While selecting, a tap picks one chapter, and a long press or shift-click on another picks every chapter shown between the two. The dock turns into the actions: all shown, invert, mark read or unread, mark read up to here (one chapter picked), bookmark, download, delete the saved files (asked twice). Only the chapters shown count; Escape stops. Each action sends only the chapters it changes. Deleting is one `DELETE /api/chapters/{id}/download` per chapter; there is no bulk address for it. A bookmarked chapter carries a small mark before its name.
- A bookmark is `PUT /api/manga/{id}/chapters` with `{ids, bookmark}`, the address that marks chapters read. Bookmarks already came in with a backup and went out with one; now they show.
- The order and the filter are for looking. Reading goes on in the source's order: Resume and the reader's next chapter do not follow them.

Checked on Linux and Windows by `smoke.py`, and by hand in a browser at a desk's width and a phone's.

## Done when

A title can be found by global search, opened, and added to the library.

## Title page: editing, merging and chapter preferences (2026-10-25)

Implementation: `titles.rs` (`edit_details`, `merge`, `prefer`, `listed_chapters`) and `routes/Title.svelte`. Schema changes are in migration `012_requests.sql`.

- **Editing details.** The title menu opens a form for the name, author, artist, description, genres and status (`PUT /api/manga/{id}/details`). A custom cover may be uploaded (`PUT /api/manga/{id}/cover`, with the image as the request body, up to 8 MB; the content is validated as an image). Each edited field is recorded in `manga.locked` and is preserved when the title is refreshed or appears in a source listing. "Follow the source again" (`DELETE /api/manga/{id}/details`) removes all locks and refreshes the title. Custom covers are stored in `covers/` as `<id>-custom-<hash>` and are excluded from backups.
- **Merging sources.** "Add another source" searches all sources for the title (`#/search?q=&merge=`). The selected title is merged into the current one (`POST /api/manga/{id}/merge/{other}`); its chapters are fetched first if they have never been fetched. A merged title is removed from the library as a separate entry; it is updated, downloaded and read as part of the title it was merged into, and its chapters are listed there by number with their source shown. "Take out" (`DELETE /api/manga/{id}/merge/{other}`) reverses the merge; the separated title is not returned to the library. Opening a merged title redirects to the title that contains it.
- **One upload per chapter.** Off by default (`manga.dedupe`): the list then shows every upload. Turned on, a title lists each chapter once, and every other upload is marked `duplicate`: it is hidden unless "Other uploads" or its group is picked in the filters, and counted once in the library. The upload shown (`titles::prefer`) is the one read, then begun or bookmarked; then the one from the title's own source before merged ones, from the first group in the order kept, saved on the server, from the group being read, and from the group with the most uploads. Marking a chapter unread marks its hidden uploads unread too.
- **What is the same chapter** (`titles::apart`) is told in one place for the list, the reader, Resume, the library's counts and updates: the same number or, with none, the same name. Uploads that name different volumes are different chapters, and so are two of one group on one source: there the numbers start over for a new season, which must not be hidden.
- **Scanlation groups.** The panel sets the order of groups, one upload per chapter and staying with one group (`PUT /api/manga/{id}/scanlators`). Groups never put in order stand as Mango takes them by itself. The list is `lib/Arrange.svelte`: a row is dragged by its handle with pointer events, which cover mouse, pen and touch; only the handle takes `touch-action: none`, so a finger on the rest of a row scrolls the page. For whoever cannot drag, the handle takes the arrow keys, Home and End, and a press on it shows up and down buttons.
- **Following a group.** The reader's next and previous chapter come from the group being read, from the same source first, and never another upload of the chapter just read. When that group has not uploaded a chapter, another fills in: the first in the order of groups kept. With no order kept it is the group that continues longest through the chapters it lacks, then the group already being read, the one with the most of those chapters, the source, the preferred upload and the list's order. The reader hands the followed group on to the next chapter (`GET /api/chapters/{id}?group=`, echoed as `group`), so reading returns to it once it has the next chapter. "Stay with one group" (`groupOnly`, `manga.group_only`, migration 016) skips the chapters the group lacks instead. The reader's list names each chapter once, in the uploads reading goes through, and picking one follows that chapter's own group.
- **Resume.** Resume on the title page and Continue reading in the library go by one rule (`titles::Reading`): the chapter last opened while it is unfinished, else the next one after it of which no upload is read, else the oldest such one. The upload is the one the reader would open. The group followed is worked out from the last 20 chapters opened, as the reader does not keep its own: an upload of another group counts as filling in when the group followed has none of that chapter, and as a change of group when it has. A title carries this as `reading`, where `way` lists each chapter once with the upload to read first, so the title page moves Resume on as soon as chapters are marked, before the change is sent. When the chapter is another group's, the link names the group followed (`?group=`).
- **Volumes.** The chapter list can be grouped under volume headings. The volume is derived from chapter names such as "Vol.2 Ch. 10" (`ChapterView.volume`).
- **Saved pages.** Pages saved from the reader, together with their notes, are listed below the tracker section. Each entry opens the reader at the saved page.
- **Duplicate detection.** Before a title is added to the library, the server is queried for library titles with the same name (`GET /api/manga/{id}/namesakes`; names are compared by their letters and digits only). If a match exists, the user is informed and may either read the new title as an additional source of the existing one or add it anyway.
- **Source folders.** On the Browse screen, a source can be assigned to a user-defined folder (`PUT /api/sources/{id}` with `folder`; an empty value removes the assignment). The folder button of a source opens a dialog (`MoveToFolder.svelte`) with the existing folders, a field for a new one and, for a source in a folder, "Remove from folder". Folders are listed below the pinned sources.

Verification: unit tests cover locked fields across refreshes, merging and member order, preferred-upload selection, volume parsing and saved pages; `smoke.py` passed all 204 checks on Linux. In Chromium against a Linux build, at 1280×860 and 390×844, the following were confirmed: the edit form; a merge showing both sources and the merged title redirecting to its parent; "one upload per chapter" reducing five rows to four, with the library reporting four chapters; and volume headings. No screen scrolled horizontally and no console errors were logged.

Not verified: a merge of two real online sources, and a custom cover uploaded from a phone.

## Small covers (2026-10-25)

Grids and lists ask for a cover's small copy (`GET /api/manga/{id}/cover?size=small`); the title page still shows the cover itself.

- The copy fits within 360×540, twice the widest card, keeping the cover's shape, and is saved as a JPEG at quality 82. It is made once, on first request, and stored next to the cover with `-small` appended to the name: under `covers/` for library titles and hand-set covers, and in the swept cache for browsed titles and local ones. A local title's copy is named by a hash of its cover, so a changed cover gets a new copy.
- JPEG, PNG and WebP are read (`png` and `image-webp` crates, about 0.4 MB added to the binary). A cover that already fits, another format, animated or see-through artwork, an EXIF turn, or a copy that would come out larger is served as the cover itself.
- JPEGs are decoded at the smallest power-of-two scale that still covers the box; the remainder of the reduction averages the source pixels each output pixel covers. Work is done one cover at a time, as with the existing shrink.
- The service worker matches kept covers without their query string, so a title kept for offline reading still shows its cover in grids.

Verification: unit tests for JPEG and PNG copies, see-through and small inputs, and the averaging; `smoke.py` passed on Linux and Windows. Against a running build on both, a 1200×1800 PNG cover of 1.1 MB came back as a 360×540 JPEG of 77 KB, the same file on a second request; a hand-set WebP of 30 KB came back as a 360×241 JPEG of 20 KB.

Not verified: a library grid in a browser, and a real source's progressive JPEG.

## Source link and saving a chapter (2026-10-28)

- The source link is the title's page as the source makes it (feature 01, protocol 6), so it is there for sources whose title keys are not paths. A title that was not refreshed since keeps the link put together as before until its next refresh.
- A chapter's menu has "Save as a CBZ file": `GET /api/chapters/{id}/file`, the same file OPDS hands out (the downloaded CBZ when there is one, else the pages packed for that one request). KOReader's sync learns the file's marks from it, as it does from OPDS (feature 13).

Checked on Linux and Windows: the file is a CBZ named after title and chapter, and saves from the menu in a browser.

## Global search: pinned, a folder or all (2026-11-12, folders since 2026-12-31)

Code: `lib/scope.ts` (which sets there are and what is in them), `lib/SearchIn.svelte` (the buttons), `routes/Browse.svelte`, `routes/Search.svelte`; the address is read in `App.svelte`.

- **Folders.** Under the search field on Browse, and on the search page, is one button for each set of sources: Pinned, every folder, All. More than four folders (two on a phone) are one button, which opens a list of them; with more than eight, the list has a field to find one (`lib/FolderWindow.svelte`, also behind "Move to folder"). The field says what it searches. A folder is searched for what it shows on Browse, and for the pinned sources in it. The address carries the set as `&in=pinned`, `&in=folder:<name>` or `&in=all`. A folder that is gone counts as none picked. Browse keeps the pick until Mango is loaded again.
- Pinned is there with a source pinned, and is the default then. It searches the pinned sources. All searches every source in the languages picked on Browse (every source when none are picked), and the address carries `&in=all`, so going back and another search keep the choice. Without a pinned source All is the default; without a folder as well, there is nothing to choose.
- The limit of 20 sources is gone. Five sources are still asked at a time with a 30 s limit each, so a long list takes longer but loads the host no harder.
- The choice applies to moving a title and to adding a source as well, which use the same search.
- Leaving the page stops the searches still out, and no more sources are asked; coming back asks the ones that had not answered. Until now they ran on unseen.

## Title page: links, summary and Markdown (2026-11-12)

Code: `routes/Title.svelte`, `lib/markdown.ts`; the library's side in `library.rs` and `routes/Library.svelte`.

- **The title searches.** The title's name is a link to a global search for it, to find the same title on other sources. A button beside it copies the name.
- **Makers and genres search the library.** Each author and artist (a source's list is split at commas) and each genre is a link to the library, searched for it (`#/?q=`). The library's search now looks at the author, the artist and the genres as well as the name; `GET /api/library` carries `author`, `artist` and `genre` for that.
- **The summary.** A summary over 280 characters still shows its first five lines with More, by default. Settings → Library → Title page → "Show the whole summary" opens it in full on every title (`title.wholeSummary`); More and Less still work on the page.
- **Markdown.** The description is read as Markdown: headings, bold, italics, struck text, code, links, bare web addresses, lists, quotes and rules. Text without Markdown shows as before, its paragraphs and line breaks kept. The text is escaped first, so no HTML from a source reaches the page, only the tags the renderer makes; links open in a new tab, only to `http`, `https` and `mailto` addresses, and an image becomes a link to it rather than being loaded.

Checked by `svelte-check`, by the renderer run on plain text, every kind of Markdown it reads, and hostile input (script and image tags, a `javascript:` link, a quote breaking out of an address), and in a browser against a Linux build.

## Saved searches (2026-12-23)

A search on a source, its words and its filters, can be kept under a name ("Save this search", there once a search is on show). Kept ones show as chips over the results on every visit; one tap asks the source again, and the filter panel shows what the search is narrowed by. Each has a Forget button. They are kept for each source by itself in the account's settings (`searches.<source>`), so they follow the account to other devices and into backups. Filters are named by their place in the source's list, as in any search; when a source moves its filters, those that no longer fit are left out of the panel. Code: `routes/Source.svelte`, `lib/SourceFilters.svelte`.

Checked by `e2e/searches.spec.ts` and in a browser against a real source.

## Covers let go of (2026-12-24)

A cover is kept under its title's number and a mark of its address. When a source gave a title another address, or the title was let go of, the old file stayed in `covers/` for good. After each library update, files nothing names any more are deleted once they are a day old. A source or a backup can no longer name one of Mango's own covers as a title's cover. Checked by unit tests.
