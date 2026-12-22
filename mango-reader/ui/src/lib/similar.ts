// Titles like another one: in the library by who made them and their genres, and on the
// title's source by the filters the source itself offers.

import type { FilterChange, LibraryItem, SourceFilter, Title } from './api';

/** Letters and digits only, in lower case: how names are compared. */
export const plain = (name: string) => name.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');

/** What some sources list among the genres and says nothing of what a title is like. */
const NOT_GENRES = /^(content ?rating.*|japanese|korean|chinese|english|adaptation|fullcolor|longstrip|webcomic|manga|manhwa|manhua|oneshot)$/;

const genresIn = (names: string[]) => [...new Set(names.map(plain))].filter((name) => name && !NOT_GENRES.test(name));

/** How many of these titles have each genre. */
function spreadOf(items: LibraryItem[]): Map<string, number> {
  const spread = new Map<string, number>();
  for (const item of items) for (const genre of genresIn((item.genre ?? '').split(','))) spread.set(genre, (spread.get(genre) ?? 0) + 1);
  return spread;
}

/** A title's genres, the ones fewest titles in the library have first: they say the most about it. */
export function telling(title: Title, library: LibraryItem[]): string[] {
  const spread = spreadOf(library);
  const real = title.genres.filter((genre) => genresIn([genre]).length);
  return real.sort((a, b) => (spread.get(plain(a)) ?? 0) - (spread.get(plain(b)) ?? 0));
}

const list = (names: string | null | undefined) => (names ?? '').split(',').map(plain).filter(Boolean);

/** Who made a title, each once. */
export const makersOf = (title: { author?: string | null; artist?: string | null }) => [...new Set([...list(title.author), ...list(title.artist)])];

/**
 * Library titles most like this one: the same maker first, then by the genres shared. A genre
 * most of the library has says little, so each counts for less the more titles have it.
 */
export function alike(title: Title, library: LibraryItem[], most = 6): LibraryItem[] {
  const genres = new Set(genresIn(title.genres));
  const makers = new Set(makersOf(title));
  const others = library.filter((item) => item.id !== title.id);
  const spread = spreadOf(others);
  const weigh = (item: LibraryItem) => {
    let sum = makersOf(item).some((maker) => makers.has(maker)) ? 10 : 0;
    let shared = 0;
    for (const genre of genresIn((item.genre ?? '').split(','))) {
      if (!genres.has(genre)) continue;
      shared++;
      sum += Math.log(1 + others.length / (spread.get(genre) ?? 1));
    }
    // One genre in common is chance.
    return sum >= 10 || shared >= 2 ? sum : 0;
  };
  return others
    .map((item) => ({ item, weight: weigh(item) }))
    .filter((one) => one.weight > 0)
    .sort((a, b) => b.weight - a.weight || a.item.title.localeCompare(b.item.title))
    .slice(0, most)
    .map((one) => one.item);
}

/** The change that narrows a source to one of its genres, by where the filter stands. */
type Place = { genre: string; position: number; change: { inner: number; state: unknown } | { state: unknown } };

const GENRES = /genre|tag|theme|categor/i;

/** Where a source's filters hold these genres, in the genres' order. */
export function genrePlaces(filters: SourceFilter[], genres: string[]): Place[] {
  const found: Place[] = [];
  for (const genre of genres) {
    const wanted = plain(genre);
    const on = (f: SourceFilter) => (f.type === 'checkbox' ? true : 1);
    const hit = (f: SourceFilter) => (f.type === 'checkbox' || f.type === 'tristate') && plain(f.name) === wanted;
    for (const [position, f] of filters.entries()) {
      if (f.type === 'group') {
        const inner = f.filters.findIndex(hit);
        if (inner < 0) continue;
        found.push({ genre, position, change: { inner, state: on(f.filters[inner]) } });
      } else if (hit(f)) found.push({ genre, position, change: { state: on(f) } });
      else if (f.type === 'select' && GENRES.test(f.name)) {
        const at = f.values.findIndex((value) => plain(value) === wanted);
        // A list to pick one from holds one genre.
        if (at <= 0 || found.some((one) => one.position === position)) continue;
        found.push({ genre, position, change: { state: at } });
      } else continue;
      break;
    }
  }
  return found;
}

/** These places as the changes a search is sent with. */
export function changesFor(places: Place[]): FilterChange[] {
  const out: FilterChange[] = [];
  for (const { position, change } of places) {
    if (!('inner' in change)) {
      out.push({ position, state: change.state });
      continue;
    }
    const one = { position: change.inner, state: change.state };
    const group = out.find((other) => other.position === position);
    if (group) (group.state as FilterChange[]).push(one);
    else out.push({ position, state: [one] });
  }
  return out;
}

/** The change that looks for who made a title, when the source has a field for it. */
export function makerChange(filters: SourceFilter[], maker: string): FilterChange[] | null {
  const position = filters.findIndex((f) => f.type === 'text' && /author|artist|creator|writer/i.test(f.name));
  return position < 0 ? null : [{ position, state: maker }];
}
