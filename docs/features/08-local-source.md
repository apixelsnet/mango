# 08 — Local source

Read files the user already has. Pure Rust; the JVM is never involved.

## MVP

- A library folder laid out as `<root>/<title>/<chapter>`, where a chapter is a `.cbz`, a `.cbr`, a `.zip`, a `.rar`, an `.epub`, a `.pdf`, or a folder of images.
- Metadata from `ComicInfo.xml` when present; otherwise from folder and file names.
- Cover from `cover.jpg` / `cover.png`, else the first page.
- Natural sort for chapters and pages (`2` before `10`).
- Rescan on demand and on a schedule.
- Appears as a normal source: browse, add to library, read, track progress.

## Notes

- Never write into the user's folder unless they ask (metadata edits, later).
- Guard against archive path traversal and oversized images.

## Result (2026-10-10) — built

Code: `mango-reader/src/local.rs`. The folder is `local` in the data directory, or wherever `local_dir` points; Settings shows the path.

- It is listed as a source named Local, with id 0, and goes through the same code as any other from there on: lists, title page, library, reader, progress, history, updates.
- Browsing reads the folder as it is at that moment. A title's chapters are read again when it is refreshed, and by every library update, which is the schedule: a chapter dropped into the folder shows up under Updates.
- Chapter names are the file or folder names. A title's summary, author, artist and genre come from a `ComicInfo.xml` in its folder, or else from the one in its first chapter.
- Pages are read straight out of the archive or folder, in natural order; an EPUB's come in the book's order, and a PDF is held in memory while it is read (below). Nothing is unpacked to the disk or written.
- Guards: a title or chapter name must be a single plain name, so nothing reaches outside the folder; pages are read from archives by name and never extracted; an image over 64 MB is refused; hidden files and `__MACOSX` are skipped.

Checked on Linux and Windows by `smoke.py`: a folder with a CBZ chapter, a folder chapter and a cover file showed up as a title, read page by page with 2 before 10, joined the library and kept its progress, with the JVM asleep. With the host's files absent altogether, a 12-chapter title listed and read, a library update ran clean, and one chapter was read in a browser in all four reader modes.

Not checked: a large real collection.

## Chapter details and titles without chapters (2026-10-28)

- A chapter archive or folder with its own `ComicInfo.xml` takes its name from `<Title>`, its number from `<Number>` and its scanlator from `<Translator>`. What it does not say comes from the file name, as before.
- A title needs no chapter level. A folder with pages straight in it is one chapter, leaving out `cover.*`; an archive, EPUB or PDF straight in the root is a title of its own, named without its extension, and is its one chapter. Such a chapter is stored under the name `.`.

Checked by unit tests, and end to end on Linux and Windows: chapter 12.5 "The Return" by its `ComicInfo`, a folder of two pages and a cover read as one two-page chapter, and a loose CBZ listed and read as a title.

## Done when

A folder of CBZ files shows up as titles and reads in every reader mode with the extension host absent.

## Archives kept open (2026-11-14)

A chapter in a CBZ or ZIP was opened, and its page names listed and sorted, for every page read. The last 8 archives read now stay open with their page names, and are opened again when their file's size or time of change differs. A refresh looks for every chapter's ComicInfo.xml, and every library update refreshes local titles: what each archive held is remembered by the file's size and time of change, so an archive is opened again only when it changed.

## EPUB (2026-11-15)

An `.epub` is read like a CBZ, as a chapter or as a title of its own. Its pages come in the book's order: the spine from `META-INF/container.xml` and the package file, and in each page its `img` and `image` tags as they appear. A book whose spine cannot be read is taken by image names, as any archive. Not read: 7z (pages cannot be read one at a time without unpacking the archive from its start). An EPUB that is a novel rather than a comic has few or no images, so it lists as a chapter with few or no pages. Checked by a unit test with a book whose spine and names disagree, and on Linux and Windows with an EPUB in the local folder.

## CBR, RAR and PDF (2026-12-23)

Both were left out before for want of a library with a fitting license. There are two now, in safe Rust: `rars` (Apache) for RAR and `hayro` (Apache/MIT) for PDF.

- **Archives go by their first bytes, not their name**: a `.cbr` that is a ZIP, or a `.cbz` that is a RAR, is common and reads either way.
- RAR 1.5 to 7 is read, `ComicInfo.xml` included. An archive in parts (`.part1.rar`, `.part2.rar`) is one title or chapter, read through its first part. One with a password is not, and says so when opened.
- A RAR packed solid is unpacked from its start up to the page asked for, each time: its last pages take longer.
- **A PDF page that is one JPEG from edge to edge is handed out as that JPEG**: scans and most comics. Any other page is drawn on white, 1600 pixels on its short side (less for long strips: 16,000 pixels long, 30 million in all), and sent as a JPEG of quality 90. Text without a font of its own gets a stand-in.
- A PDF is held in memory whole while it is read: one at a time, up to 512 MB, let go of after two minutes without a page. Pages are drawn one at a time.
- A file that is damaged, locked or of a kind not read answers 422 with the reason. A PDF has no `ComicInfo.xml`; its name is the chapter's.

Checked by unit tests, and on the Linux server: archives of RAR 4, 5 and 7, packed solid and in three parts, and two scanned comics of 52 pages in RAR 4, every page the same bytes as `unrar` gives; PDFs of JPEG scans, of palette, gray and CMYK pictures, of text with figures, and of JPEG 2000 scans in layers, looked at in a browser beside the originals. A page that is a JPEG takes 1 to 5 ms, a drawn one 50 to 125 ms. The binary grew from 17 to 25 MB, for the most part fonts and character maps.

## One folder for every account

Every account's local source is the same folder (`MANGO_LOCAL`): each account sees all of it, and keeps its own reading of it. What one account reads there, the others do not see read. Give accounts folders of their own by running a Mango each.
