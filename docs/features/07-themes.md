# 07 — Themes

Two designs over one set of tokens and classes, picked under Settings › Appearance › Design:

- **Obi**, the default since 1.9: the paper band around a Japanese paperback. Described at the end of this page.
- **Classic**, how Mango looked before: manga print. Heavy ink lines, hard offset shadows, halftone dots, one spot color. The rules below are Classic's where the two differ.

## Tokens

Everything derives from three:

| Token | Role |
|---|---|
| `paper` | Background |
| `ink` | Text, borders, shadows |
| `spot` | Accent fills: primary button, badges, highlights |

Derived: `surface` (cards, inputs), `muted` (secondary text), `on-spot` (text on a spot fill).

## Presets

| Name | paper | ink | surface |
|---|---|---|---|
| Paper | `#F1F1EC` | `#111111` | `#FFFFFF` |
| Newsprint | `#E2E1DA` | `#1A1A18` | `#F2F1EA` |
| Sepia | `#EDE1C9` | `#2A2017` | `#F7EEDB` |
| Midnight | `#151513` | `#F1F1EC` | `#232320` |
| Ink blue | `#0F1A2B` | `#E9EEF7` | `#18263B` |
| OLED black | `#000000` | `#F5F5F0` | `#141414` |

Accent colors: Mango `#FFC400`, Tangerine `#FF8A1F`, Guava `#FF6B8B`, Mint `#6EE7B7`, Sky `#6CC4FF`, Lilac `#B9A2FF`.

## Rules

- Dark themes are paper and ink swapped. Nothing else changes.
- Hard shadows take the ink color, so they stay visible on dark paper.
- `on-spot` is chosen automatically, dark or light, for contrast with the spot color.
- Custom colors: the user picks paper, ink and spot. If ink on paper is below 7:1 contrast, warn and do not save silently.
- Borders 3px ink. No gradients. Square corners; pills only for chips and badges.
- Never signal state by color alone.
- Fonts: Dela Gothic One (display), Zen Kaku Gothic New (body).

## MVP

- The six presets, the six spot colors, custom colors with the contrast check.
- Day, Night, or follow the system's light/dark setting, with one preset assigned to each. Day is the default, the first paint included; a reader who picked System or Night keeps it.
- Toggles: hard shadows, halftone dots.
- A theme is a small JSON object; import and export.

## Result (2026-10-10) — built

Code: `mango-reader/ui/src/lib/theme.svelte.ts`, `ui/src/app.css`, `routes/Settings.svelte`.

- The theme is one JSON object: `follow`, a day and a night palette (a preset name or `Custom`), `spot`, `custom` paper and ink, `shadows`, `dots`. It is kept on the server, so every device gets it, and mirrored in the browser so the first paint is already right.
- Custom colors below 7:1 are not saved on the first press: the screen says why and asks again. The same goes for an imported theme.
- A custom palette's `surface` is worked out from its paper and ink.
- Import and export are by copy and paste of the JSON.
- The reader keeps its own dark ground in every theme.
- Settings are split into groups (Appearance, Reader, Library, Downloads, Sources, Account, About), one on screen at a time. The group is in the address, `#/settings/<group>`, so it can be linked to and the back button works.

Checked in a browser: Paper, Midnight, Ink blue with another spot color, and a custom dark palette that was still there after a reload. Not checked: every screen in each of the six presets, by eye.

## Settings text and motion (2026-12-23)

- **Descriptions are tips.** A settings row shows its name and its control. What it does is said by `lib/Tip.svelte`: beside a mouse that rests on the row for 0.3 s, at a tap on the name on a phone or tablet (names with a tip have a faint dotted underline there), and when the Tab key reaches the control. The control carries the text as its accessible description. States, counts, failures and what is shown only once stay in sight. `lib/What.svelte` is a row's name, `lib/CardHead.svelte` a card's bar.
- A tip is a popover, so no scrolling box cuts it off; one is open at a time, and Escape, a press elsewhere or scrolling closes it. In a browser without popovers the text stands under the name.
- **Wording.** Names are short nouns or plain verbs in the terms other software uses ("Update frequency", "Restore defaults"). A tip is one or two sentences and does not repeat the name; a setting whose name says it all has none.
- **Motion** is CSS alone, told in seconds, and only on `transform`, `translate` and `opacity`, so the browser draws it at the screen's own refresh rate and lays nothing out again. Progress bars are scaled, not widened. The reader's auto-scroll goes by elapsed time. "Reduce motion" (Settings › Appearance) and the system's setting turn it off.

Checked in Chromium, a phone-sized Chromium and Firefox by `e2e/tips.spec.ts`, which opens every tip at the largest size and fails on motion that lays out. Auto-scroll was measured at 30, 60, 120, 144 and 240 frames a second: 80 px/s at each. Not checked: a real high-refresh monitor.

## Obi (2026-12-26)

**What it is made of.** Each part means one thing, so that a color or a shape can be read:

| Part | Means |
|---|---|
| The band, in the accent color | Something here to read: where to go on, and how many chapters are unread. Nothing else wears the accent; the button to press is ink |
| The number on a cover's band | Unread chapters. The number alone; the name stands under the cover |
| The color of a tab in the menu | Which part of Mango it is: Library plain, Updates pink, Browse green, Downloads blue, History lilac. The open tab is all in its color, the others show an edge of it. The screens themselves share the theme's one background |
| Ink in a bar or on a band | What has been read. The band in Stats is printed in ink: the accent is kept for what is still to read |
| Screentone in a bar | The part left to read |
| How tall a book is | How many chapters there are, in five steps: on the little shelves of the categories, and in the library where "Taller books for longer series" is switched on. Otherwise all books are of one size |
| Slanted edges | The menu's tabs, and only those |

Lines are thin, corners square, headings in normal case. There are no shadows, no box around every button, and no capitals.

**Where it differs from Classic in more than its drawing:**

- **Library.** The band goes on with the title read last, unless it is switched off in Settings › Library; the other titles in progress stand beside it as spines, and pressing one puts it on the band. On a phone the band is swiped, and a strip with Resume stays over the tabs once it is scrolled away. Categories that do not fit the line are behind a little shelf with their number. The covers can be turned to show their spines (04).
- **Updates.** The band says how many chapters are new and starts with the one waiting longest. Under it each day is a section of books. A title's words open its oldest new chapter, its cover the title.
- **A title.** The band runs across the page from the cover, with the chapter to go on with. A title with two or more named volumes has them on a shelf: pale when read, banded with what waits inside. Pressing one shows its chapters alone.
- **Stats.** Chapters read and the days in a row are on a band. The library is one bar in three parts: read to the end, in progress, not begun. The last twelve months are the volumes of one series on a shelf, and sources, genres and status are piles of lying books, one color each (`lib/obi/Year.svelte`, `Pile.svelte`).
- **The reader.** A page turns over its spine, the way the book is read: to the left, to the right, or up off the pile in vertical mode; of two pages side by side the near one goes over and its back comes down on the other. Pages turned quickly change at once, as do pages that are zoomed in, and "Turn pages like paper" in the reader's settings turns it off. The slider is the chapter's own pages side by side, ink up to the one being read and screentone after it, with the ones around the thumb standing up; the real slider lies over them unseen, so keys, fingers and screen readers have what they had. A chapter that begins is named on the band, as is the one that comes after the last page. A saved page wears a ribbon. The bar at the top is ink like the menu, the tools at the foot are one strip; on a phone saving, full screen and tap zones are in that strip, which leaves the title the whole line. The progress line is light on dark, not the accent, since it tells what is read.

**Every width.** Tools that belong together are one strip of cells (`.cut`); on more than one line each line is filled. Rows go on in another column where the window has room for 640 pixels each, except where their order counts (`.rows.queue`) and in Settings, which stop at 1,100 pixels. A list to pick from has an arrow of Mango's own, solid, so that it is not taken for the button beside it.

**Colors.** `lib/colors.ts` works out every color from the same three the reader picks: text on the band, the tabs of the menu, the quiet text and the lines. A tint is as strong as the text on it allows: 7:1, or what the reader's own two colors give if that is less. So presets and custom colors, light and dark, need no tuning of their own. **Section colors** makes the tabs plain. Settings shows a preview of all of it.

**A book's color** is read from its cover once it has loaded, on the device and when nothing else is going on (`lib/obi/back.svelte.ts`). A title without a cover gets one by its name.

**Motion.** A book turns as it goes from the pile to the band, covers turn into spines, a shelf leans when it is thrown, a tab comes up as it is opened, a title's band unrolls. The book under the mouse comes up out of its shelf and the ones beside it lean away (`.pulls` in `obi.css`), a cover opens a little, and pressing one takes it along to its own page (`lib/obi/carry.ts`). Numbers roll, meters fill, signs on buttons do what they stand for, and what loads is a book being leafed through. What to use for what is a table in [the conventions](../conventions.md). All of it is `transform` and `opacity`, told in seconds, and nothing waits for it: what is pressed has happened already. "Reduce motion" and the system's setting turn all of it off (`moves()` in `lib/obi/moving.ts`).

**How it is built.** `lib/theme.svelte.ts` puts `data-design` on the page and sets the colors. `obi.css` redraws the shared classes of `app.css` for Obi only. Lines, capitals and small marks are tokens (`--frame`, `--frame-thin`, `--part`, `--row`, `--capitals`, `--loose`, `--mark`, `--round`), so components carry one style for both. Where a screen is built another way, it asks `banded()`, and the pieces are in `lib/obi/`. A theme saved before there were two designs opens in Obi; its colors stay.

No screen makes a request it did not make before: `GET /api/library` gives the other titles in progress as `open` in the same answer.

Checked: the whole browser suite in Obi (desktop, phone, Firefox), and the suite as it was before this change, unedited, with Classic picked. `e2e/obi.spec.ts` and `e2e/obi-reader.spec.ts` cover what is new, `e2e/colors.spec.ts` the contrast of every preset with every accent and of 400 random color sets. 21 screens at 1280 and 390 pixels in seven themes, the largest size included: every text on them at 4.5:1 or more, nothing running off the side. While 30 covers turned into spines no frame took longer than 8 ms. 23 screens at 14 widths from 320 to 2,465 pixels, opened at each and resized to it: nothing runs off the side and both ways end the same. The reader with its bars, a note, its settings, a saved page and the band at the end of a chapter, in the same seven themes and at 13 sizes from 320 to 2,465 pixels, one of them a phone on its side: 189 states with every text at 4.5:1 or more and nothing cut or off the side. On a server: a new Mango from the first password to a repository added, and the data of a 1.8.2 opened with this version, with its colors, progress and saved page. Not checked: a real phone, and a browser without `overflow: clip`.

## Done when

Every screen is readable in all six presets, and a custom theme survives a restart.
