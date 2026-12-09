// Data saver: pages come smaller from Mango, as JPEGs no wider than a phone shows them.
// It is this device's say, not the account's: a phone on mobile data wants it, the same
// reader's computer at home does not. Kept in the browser's own storage. Until it is set
// here, it follows the browser: on where the system's or browser's own data saver is on.

const KEY = 'mango.dataSaver';

/** Whether the browser asks sites to save data (`navigator.connection.saveData`). */
export function browserSavesData(): boolean {
  try {
    const connection = (navigator as Navigator & { connection?: { saveData?: boolean } }).connection;
    return connection?.saveData === true;
  } catch {
    return false;
  }
}

/** What was chosen on this device, if anything. */
function chosen(): boolean | undefined {
  try {
    const value = localStorage.getItem(KEY);
    return value === '1' ? true : value === '0' ? false : undefined;
  } catch {
    return undefined;
  }
}

/** Whether pages are asked for smaller on this device. */
export function savingData(): boolean {
  return chosen() ?? browserSavesData();
}

/** Whether data saver is on only because the browser asks for it, with nothing chosen here. */
export function savingForBrowser(): boolean {
  return chosen() === undefined && browserSavesData();
}

/** Chooses for this device. Off is kept too, so a browser asking to save data does not turn it back on. */
export function setSavingData(on: boolean) {
  try {
    localStorage.setItem(KEY, on ? '1' : '0');
  } catch {
    // Storage turned off: the setting lasts as long as the page.
  }
}

/** What a page's address carries when data is saved. */
export const lightParam = () => (savingData() ? '&light=1' : '');
