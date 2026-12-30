import type { Problem, ProblemKind } from './api';

const SAYS: Partial<Record<ProblemKind, string>> = {
  down: 'The site cannot be reached, or answers with an error',
  check: 'The site requires verification',
  blocked: 'The site turns this server away',
  busy: 'The site asks for fewer requests',
  slow: 'No answer in time',
  gone: 'No longer on the site',
  empty: 'The source lists no chapters any more',
  extension: 'Its extension is not installed',
  unchecked: 'Not checked, because its source failed',
};

/** A short sentence for a kind of problem. */
export const says = (kind: ProblemKind) => SAYS[kind] ?? 'Could not be checked';

/** What is wrong with a source: the sentence, or its own words where the kind says too little. */
export function wrong(problem: Problem): string {
  // An extension that is there and still fails lacks something, which only its own words name.
  const own = problem.kind === 'error' || (problem.kind === 'extension' && problem.since !== null);
  return own ? problem.error : says(problem.kind);
}

/** "Dec 18", with the year when it is another one. From a time in seconds. */
export function dayOf(seconds: number): string {
  const day = new Date(seconds * 1000);
  const year = day.getFullYear() === new Date().getFullYear() ? undefined : 'numeric';
  return day.toLocaleDateString(undefined, { month: 'short', day: 'numeric', year });
}
