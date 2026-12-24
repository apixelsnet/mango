import { get, type Queue, type Queued } from './api';

/** Why the queue waits, if it does: paused by the reader, stopped by a full disk, held while storage is full, or for a word to go on after that. */
export type Waits = '' | 'paused' | 'stopped' | 'held' | 'asks';

/** `short`: what to say when there is no room for every chapter waiting. */
export type QueueOf = { entries: Record<number, Queued>; waits: Waits; short: string };

/** Why the queue waits, as the end of a line about it. */
export const WHY: Record<Waits, string> = { '': '', paused: ', paused', stopped: ', stopped while the server’s disk is full', held: ', on hold while storage is full', asks: ', waiting for you to go on' };

/** What to say of the chapters waiting when there is not room for all of them: `fits` is about how many there is room for. */
export function shortOf(waiting: number, fits: number | null | undefined): string {
  if (fits == null || fits >= waiting) return '';
  const n = (count: number) => count.toLocaleString('en-US');
  if (!fits) return `Your storage has no room for ${waiting === 1 ? 'it' : `the ${n(waiting)} chapters waiting`}.`;
  return `Your storage has room for about ${n(fits)} of the ${n(waiting)} chapters waiting. The rest wait until you make more.`;
}

/** How many of the queue's chapters are still to come. */
export const toCome = (queue: Queued[]) => queue.filter((q) => q.state !== 'failed').length;

/** The queue's entries for these chapters, by chapter. Null when the queue could not be read. */
export async function queueOf(chapters: Iterable<number>): Promise<QueueOf | null> {
  const answer = await get<Queue>('/downloads').catch(() => null);
  if (!answer) return null;
  const ids = new Set(chapters);
  return {
    entries: Object.fromEntries(answer.queue.filter((q) => ids.has(q.chapterId)).map((q) => [q.chapterId, q])),
    waits: answer.held ? 'held' : answer.paused ? 'paused' : answer.stopped ? 'stopped' : answer.asks ? 'asks' : '',
    short: shortOf(toCome(answer.queue), answer.fits),
  };
}

/** The chapters that were in `before` and are gone from `after`: saved, or taken out elsewhere. */
export function left(before: Record<number, Queued>, after: Record<number, Queued>): number[] {
  return Object.keys(before).map(Number).filter((chapter) => !after[chapter]);
}

/** Whether one of these can still change by itself, so the queue is worth asking again. */
export const moving = (entries: Record<number, Queued>) => Object.values(entries).some((q) => q.state !== 'failed');

/** A chapter shown as queued at once, before the queue itself is read. */
export function waiting(chapterId: number, chapterName: string, mangaId: number, title: string): Queued {
  return { chapterId, chapterName, mangaId, title, state: 'queued', done: 0, total: null, attempts: 0, retryAt: null, error: null };
}
