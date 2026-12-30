// The source whose web view was last left: the screen it was opened from asks that source
// again, once, instead of showing the failure that led there.

let source: string | null = null;

export function leftWebView(id: string) {
  source = id;
}

/** Whether one of these sources' web views was just left. Says so once. */
export function letIn(...ids: string[]): boolean {
  if (source === null || !ids.includes(source)) return false;
  source = null;
  return true;
}
