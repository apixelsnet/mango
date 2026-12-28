# Conventions

What a change to Mango has to keep to. Each rule is here because it was broken once, in more than one place. Read the part that fits the change before writing it, and go through the checklist at the end before opening the pull request.

What a feature does belongs in its own file under [features](features); this page is only about how things are built.

## The screens

`mango-reader/ui/src/app.css` holds the tokens (colors, lines, shadows, sizes) and the shared classes. A new screen is put together from them. There are two designs, Obi and Classic ([07](features/07-themes.md)); `obi.css` redraws the shared classes for Obi.

**Look**
- Colors, shadows and the gutter come from the tokens (`--ink`, `--paper`, `--surface`, `--spot`, `--muted`, `--sh-*`, `--gutter`). No color or shadow is written out in a component: it would not follow the theme, "Shadows off" or an e-ink screen.
- Lines, capitals and small marks have tokens too: `--frame`, `--frame-thin`, `--part`, `--row` for a border, `--capitals` and `--loose` for a small heading, `--mark` for the fill of a mark that is not about reading. `border: 2px solid var(--ink)` in a component stays Classic in Obi.
- In Obi the spot color is the band, and the band means something to read. Nothing else is filled with it.
- `banded()` is for a screen that is built another way in Obi, not for one drawn another way: that is a token or a rule in `obi.css`. What a reader can do is the same in both.
- A style two components need goes to `app.css` or becomes a component. It is not copied. Look there first:

  | For | Use |
  | --- | --- |
  | On or off, also in a form | `Switch.svelte`; never a checkbox, a Yes/No button or a button that stays pressed |
  | One of a few | `.seg` with `aria-pressed`; for many, `select.btn` |
  | A button that takes a second press | `Sure.svelte` |
  | Something done, or that failed | `offer()`, `tell()`, `fail()` in `undoing.svelte.ts` |
  | Mango's mark and name | `Logo.svelte` |
  | The way back from a screen under another | `.crumb` inside `.titled`; hidden where the bar has an arrow. It names the screen it leads to |
  | A box with a heading | `.panel` with an `h2`; in Settings `.card` with `CardHead` and `.set` rows |
  | A bar that floats at the foot | `.afloat`, which stays clear of the tabs at every size |
  | A small cover in a row | `.thumb` |
  | How far something is | `.meter` |
  | A size in bytes | `sized()` in `util.ts` |
  | The cursor in a field that a button brought up | `use:takesFocus` from `util.ts`; `autofocus` does nothing while that button has the focus |

- In Obi these are the pieces, in `lib/obi/` where a file is named. A new feature is put together from them before anything new is drawn:

  | For | Use |
  | --- | --- |
  | Something to read, and the way into it | `Band.svelte`; `Band done` in ink when it is about what has been read |
  | How many chapters are unread, on a cover | `Count.svelte` |
  | A book seen from the side; several beside each other | `Spine.svelte`; `.pulls` around them, with `use:shelf` where they scroll |
  | Books lying on each other, months as volumes | `Pile.svelte`, `Year.svelte` |
  | Tools that belong together | `.cut`, one frame cut into cells |
  | How far something is | `.meter`: ink for what is read, screentone (`--tone`) for what is left |
  | A place in a chapter | `Pages.svelte`, under a slider that is there but not seen |
  | A number that counts, set large or changing | `Rolls.svelte` |
  | A page that is saved | `Ribbon.svelte` |
  | Loading | `.spinner`, a book being leafed through |
  | A color for a kind of thing in a chart | `--cloth-<area>`; never the accent |

- A rule for a whole group with an exception in it (`.btn:not(select)`) puts the exception in `:where()`. `:not()` adds weight, and the rule then beats the one for a main button: its text once came out white on white.
- A class in `app.css` reaches into every component. Before naming a class in a component, look whether the name is taken there: a card's frame once came out around every cover.
- A screen is `.page` with a `.page-head`; a part of it starts with a `.section-head`, a part of one list (a day, a source) with `.section-head.part`. None of them gets a size of its own in a component. Only the name of one thing (a title, a source, an extension) is set smaller than a screen's own name.
- Buttons in one row have one size. `.btn.big` is for the one thing a screen is for, not for one button among others.
- Text that is cut to a number of lines, or with an ellipsis, needs room for what hangs under its last line ("p", "g"): a taller line or a little padding, most of all in the heavy display font. Try it with a very long title.
- A field that is needed now and then stands behind a button that says what it adds (`aria-expanded`), and closes with Escape. Give it the focus with `use:takesFocus`.
- Look at a changed screen at 2,400, 1,440, 900, 700 and 390 pixels, and drag the window between them. A button far from the name it belongs to, a line with a hole in it and a cut placeholder are faults.
- A list is `.rows`. Rows are flush with the heading above them and are not striped; the one under the pointer or with the focus is lit.
- A field has a shadow only when it stands alone on the page, not in a box, a row or beside a heading.
- Look at every change in both designs, at 1280 and at 390 pixels wide, in light and in dark, and with the size setting at its largest. On a phone, a row with more than two buttons puts them under its text.

**What moves (Obi)**

Things move as a book does: they turn over a spine, slide out of a shelf, unroll, or are laid down. A new feature takes its motion from this table; one that fits none of the rows does without.

| What happens | How it moves | With |
| --- | --- | --- |
| A screen or a list comes up | Rises a little, one after another | `.rises`, `rise` in `app.css` |
| A band comes up | Unrolls; its meter fills, its number rolls | `Band.svelte`, `Rolls.svelte` |
| Something further down comes into sight | Is drawn in then, once | `use:enters`, which adds `in` |
| The mouse is over a cover | Opens a little about its spine | `a:has(> .cover)` in `obi.css`: put the cover straight into its link |
| The mouse is over a book on a shelf | Comes up; the ones beside it lean away | `.pulls` |
| The mouse is over a button with a sign | Every sign comes a little closer, and one that stands for a movement makes it, by a hair | `data-icon` in `obi.css`; a new sign moves by itself, and goes into a group there if it has a movement of its own |
| The mouse, or the keyboard's focus, is on a card whose name is cut short | The name slides to its end and back, at a speed it can be read at | `use:slides`; where nothing may move or hover, the name has two lines instead |
| A title is opened | Its cover goes along to the title's page | `lib/obi/carry.ts`; `use:lands` where it belongs |
| A page of a chapter is turned | Turns over its spine, the next one beneath | `lib/obi/turning.ts` |
| A bar or a sheet closes | Leaves by the edge it came from | `out:away` |
| A shelf is thrown | Leans, and comes to rest | `use:shelf` |

- Only `transform`, `translate`, `rotate`, `scale` and `opacity` move. `e2e/tips.spec.ts` reads the style sheets for anything else.
- What a press sets off takes 0.45 s at most; what fills or comes to rest by itself, a meter or a shelf, 0.6 s. `--glide` is for what travels, `--spring` for what comes to rest; in code, `GLIDE`.
- **Nothing waits for it.** What was pressed has happened before anything moves, a second press cuts the motion short, and what moves over a screen is a copy that takes no clicks (`pointer-events: none`, `aria-hidden`) and is taken away in every case, also when the page never comes.
- What leaves with a motion is still on the page while it does. It gives up the focus as it starts (`away` does), or the next key goes to it.
- "Reduce motion" and the system's setting turn all of it off. Style sheets: `prefers-reduced-motion: no-preference` around it. Code: ask `moves()` first. Test it with both.
- What moves only for the mouse stands in `@media (hover: hover)`, and says nothing that is not also written.
- Classic keeps the motion it had: a new one asks `banded()`, or stands under `:root[data-design='obi']`.

**Words**
- US English. An account that manages the others is an "admin", a place extensions come from is a "repository", the name an account signs in with is its "name".
- Mango's own headings are capitals through `.caps`, never typed or made with `toUpperCase()`: a screen reader spells those out. A name someone else gave (a source, a folder, a title) is shown as it was given.
- An apostrophe in a text is ’, and quotation marks are “ ”.
- Dates and numbers are written with the reader's own language (`toLocaleString()` with no language named).
- One thing or many: "1 title", "2 titles", "Move 1 title".

**Actions**
- **An action that failed says so where it is seen.** `send()` and `setPref()` throw: end every call with `.catch(fail)` or a `catch` that calls `fail()` (`undoing.svelte.ts`), which tells the reason at the foot of the screen, however far down the page is. In a form, the reason stands in the form. A plain `fetch` does not throw on a refusal; use `api()`, which also sends files.
- **What was shown ahead of the answer is put back** when the answer is no: a pin, a switch, a value picked in a list, an item taken off the screen. `setPref()` does so by itself.
- A failed action does not take away the screen it was on. The error of loading a screen and the error of an action are two variables: a reload that works must not wipe the reason an action was refused, and a refused action must not hide the list.
- A screen that could not load offers "Try again" (`Notice` with `retry`). An answer that did not come is not an empty one: "nothing found" is only said when everyone asked has answered.
- Settings that did not load are not empty settings. Nothing is saved on top of them.
- **What cannot be brought back is not done at one tap.** Where it can wait, it is done at once on the screen and offers Undo (`offer()` in `undoing.svelte.ts`). Where it cannot, or where it takes many things at once, the button is a `Sure`, which asks "Really …?" in its own place. There is no third way.
- What a server answer replaces must not be something the reader is changing: a reload that comes back while an Undo is waiting leaves the screen alone.
- A copy kept on the device counts as kept once every part of it is there.
- Work done side by side is waited for to the end before a failure is told or cleaned up after; what still runs would undo both.
- A question the browser puts to the reader (storage, notifications) may never be answered. Nothing waits for it.

**Reach**
- What a finger can press is at least 44 pixels each way. Every field and button has a name for a screen reader, and keeps a visible ring when it has the focus, also when the real field is hidden behind a label.
- An open dialog takes the keys: nothing behind it moves.

## The server

**What is in the library**
- A title may be several: others are merged into it (`merged_into`). Whatever goes through a title's chapters, links, progress or files goes through all its members (`titles::members`), and whatever is kept per title is kept with the one that is followed (`titles::head_of`). Try each new feature on a merged title, and on one of the titles merged into another.
- `in_library` alone does not mean a title is followed. `library::FOLLOWED` is the condition; exports and imports use the same one.
- An account may have limits. A title past them has `barred` set, and no list, count, deletion or suggestion takes it in.

**Secrets**
- A secret that is kept (a password, a key, a token) goes only to the address and the name it was given for. When either changes, it is asked for again; "leave empty to keep it" holds only while they stay.
- A reset or a removal shuts every way in: sessions, passkeys, app passwords, identities at a provider.

**Files and answers**
- A file that is read again later is written beside its place and renamed into it, so a power cut leaves the old one or the new one.
- When a file Mango needs to start cannot be read, Mango makes it anew from what it has, or starts without it and says so. One account's broken file does not stop the others.
- Whatever carries a picture or a file says its length, and is read in full before it is kept. A source that breaks off half way must not leave half a page on the disk.
- A file kept for something is let go of when nothing shows it any more. Say where that happens when adding a new kind of file, also for what was put on another server.
- Names that come from outside (a source, a backup, an archive) are never used as a path or as one of Mango's own marks. A saved chapter's path in the database is turned into a file by `downloads::saved_at` alone. Names are sorted the way people count (`natural_cmp`).

**Work in the background**
- What stops everything (a full disk, no room, a source that is down) holds the queue and says why. It does not use up the tries of each thing waiting.
- What a process does when it dies counts as a failure wherever it is noticed, so that the wait before the next start grows.
- Work left undone because another server did not answer is written down and done later.

**Changes**
- What belongs together is checked first and changed in one transaction: all of it or none.
- An extension, account or title that is taken away is taken away everywhere it was handed on to.
- Mango's version is `MANGO_VERSION`, not the version in `Cargo.toml`.
- A published migration is never edited. Data an older version left wrong is put right by a new one, with a test that starts from the version before.

## Before a pull request

- [ ] Tried on a merged title, on an account with limits, and with the network or the server saying no.
- [ ] Every new call to the server shows its failure and puts the screen back.
- [ ] Seen in Obi and in Classic, at 1280 and 390 pixels, light and dark. No new color, shadow, heading size or copied style.
- [ ] A test for each mistake fixed, one that fails without the fix.
- [ ] The feature's file in `docs/features`, `docs/api.md` when a route changed, and `CHANGELOG.md` when readers will notice.
- [ ] No private address, name or path in code, tests, docs or commit messages.
