# 12 — Migration between sources

Move a title to the same title on another source, and keep what was read. For when a source dies, falls behind, or its extension is gone.

## What it does

- A title's menu has "Move to another source". It searches the other sources for the title's name; the name can be changed, since sources often know a title under another one.
- Picking a result puts the two side by side: source, chapters, how far each goes, how far was read. Nothing has changed yet.
- Four switches: reading progress, categories, tracker links, and whether the old title stays in the library (a copy instead of a move).
- Moving puts the new title in the library in the old one's place and opens it.

## How progress is carried

As other readers do it. Chapters are matched by number, to the hundredth; a chapter with no number, such as a one-shot, by its name.

- Every numbered chapter of the new title up to the highest one read on the old title is marked read. So a source that splits or skips chapters still lands in the right place.
- A matching chapter also takes the bookmark, the page reached and its history entry.
- Merge, never overwrite: a chapter read on the new title stays read.
- The new title takes the old one's date added, and its reader mode, fit and "download new chapters" where it has none of its own.
- A tracker link of the old title replaces the new title's link to the same tracker.

After a move the old title is out of the library and its history and tracker links are gone from it. Its chapters, their read marks and its saved files stay, as when a title is taken out of the library by hand. All of it happens in one transaction, or none.

## API

- `GET /api/manga/{id}/migrate/{to}`: both titles and what would go along (`read`, `categories`, `tracks`). Asks `to`'s source for its chapters first.
- `POST /api/manga/{id}/migrate/{to}` with any of `chapters`, `categories`, `tracks` (default true) and `keep` (default false): does it, and answers with the counts. Asks the source only if the chapters were never fetched.
- `400` when both ids are the same title, `404` when either does not exist.

No change to the host protocol, and no new table.

## Notes

- The old title's source is never asked, so a title whose extension is not installed can be moved.
- The search is the one on Browse: pinned sources if there are any, or those in the languages picked there. A folder or all sources can be picked instead.
- The title being moved is left out of the results. Another title of the same source can be picked.

## Result (2026-10-10) — built

Code: `mango-reader/src/migrate.rs`; UI in `routes/Migrate.svelte`, the pick mode of `routes/Search.svelte` (`#/search?q=&for=`), and the title menu.

Checked on Linux and Windows by `smoke.py` (117 checks in all), which moves the title of a source that does not exist onto a real one with its category, tracker link and progress. Checked in a browser on Linux: menu, search, comparison with its warning when the new source stops earlier, and the move.

Not checked: a title with hundreds of chapters on both sides, and a move between two real sources that number their chapters differently.

## Bulk migration (2026-10-25)

Several titles can be migrated at once from the library's selection bar; see feature 04. Each title is migrated as described above, one after another.

## What else goes along (2026-11-14)

Moving a title used to leave some things behind. Now these go along too:
- **Pages kept with a note**, to the same chapter on the new side (matched by number, as reading progress is), with "Reading progress".
- **Details edited by hand**: the name, makers, description, genres and status, where the new title has none of its own edited. A cover set by hand is copied to the new title (`Images::copy_cover`).
- **Scanlation groups**: the order of groups wanted, one upload per chapter, and staying with one group, where the new title has none of its own.

Checked by the unit test `notes_edits_and_groups_come_along`.

**Moving many titles** keeps its matches while "Pick by hand" leaves the screen: they are held while the page lives (`lib/keep.ts`), and moving the title picked by hand comes back to the list, where it shows as moved by hand.

## Moved chapters are not news (2026-12-20)

The new title takes the old one's date added, and Updates lists the chapters first seen after that date. The new title's chapters were first seen when it was picked, so its whole catalog showed in Updates after a move (reproduced: 11 of 11 chapters). Now a chapter of the new title that the old one had, matched by number or name, keeps the time the old title first saw it, and one at or below the old title's highest number counts as seen when the old title joined. Only chapters past what the old title had stay news. Checked by `progress_follows_the_numbers`.

## Titles of several sources (2026-12-24)

- **Moving a title that others are merged into** takes them along: they are merged into the new title, with their chapters and progress. They used to stay with the title that left the library, out of sight and never updated.
- Progress, bookmarks and notes are read from all of its sources.
- **Moving onto one of the title's own sources** makes that one the title, and the rest stay merged into it. **Moving one source of a title** (from its own page) replaces that source and leaves the title as it is.
- Moving onto a title that is merged into another lands on the title it is part of.
- Chapters marked "Not missing" stay marked.

Checked by the unit tests `merged_sources_move_along`, `a_source_of_the_title_takes_its_place`, `onto_a_title_merged_into_another` and `one_source_of_a_title_is_replaced`.

## Many titles at once (2026-12-24)

- **A source that did not answer** is named under the title, with "Look again". It used to count as a source that does not have the title.
- **Leaving the screen half way** lets the move under way finish and starts no more. Opened again, it knows which titles were moved and offers the rest; it used to offer all of them again.
- Searching for another source of a title leaves out the ones it is read from already.

Checked by `e2e/refused.spec.ts`.
