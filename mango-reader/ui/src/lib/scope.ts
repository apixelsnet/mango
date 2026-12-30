// Which sources a search asks: the pinned ones, those in a folder, or all of them.
import type { Source } from './api';
import type { IconName } from './Icon.svelte';
import { browseLangs } from './prefs.svelte';

export type Scope = {
  /** As it stands in the address of a search, under `in`. */
  id: string;
  label: string;
  icon: IconName;
  /** What the search field says it searches. */
  field: string;
  /** What the results say was searched. */
  named: string;
  /** How many sources it asks. */
  count: number;
};

/** Every set of sources there is to choose from. The last one is always all of them. */
export function scopes(sources: Source[]): (Scope & { sources: Source[] })[] {
  const open = sources.filter((s) => !s.hidden);
  const langs = browseLangs(open);
  const spoken = (s: Source) => langs.length === 0 || langs.includes(s.lang);
  const pinned = open.filter((s) => s.pinned);
  // A folder holds here what it shows on Browse, and the pinned sources in it, which stand above it there.
  const filed = new Map<string, Source[]>();
  for (const s of open) if (s.folder && (s.pinned || s.id === '0' || spoken(s))) filed.set(s.folder, [...(filed.get(s.folder) ?? []), s]);
  const all = open.filter(spoken);
  return [
    ...(pinned.length ? [{ id: 'pinned', label: 'Pinned', icon: 'pin' as const, field: 'Search pinned sources', named: 'your pinned sources', count: pinned.length, sources: pinned }] : []),
    ...[...filed]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([name, sources]) => ({ id: `folder:${name}`, label: name, icon: 'folder' as const, field: `Search in ${name}`, named: name, count: sources.length, sources })),
    { id: 'all', label: 'All', icon: 'globe', field: 'Search all sources', named: langs.length ? 'all sources in your languages' : 'all your sources', count: all.length, sources: all },
  ];
}

/** The one asked for. When it is not there, or none was: the pinned sources if there are any, else all of them. */
export const chosen = <T extends Scope>(from: T[], id: string | null | undefined): T =>
  from.find((s) => s.id === id) ?? from.find((s) => s.id === 'pinned') ?? from[from.length - 1];
