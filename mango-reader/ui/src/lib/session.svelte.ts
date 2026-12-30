// Who is using Mango: whether it asks for a password, and which account this browser is signed in to.

import { gate, get, message, send } from './api';
import { forgetAll, noteWho } from './offline';
import { dropAll } from './unsent';
import { turnOff } from './push';

type Status = { login: boolean; setup: boolean; setupCode: boolean; signup: boolean; signedIn: boolean; named: boolean; name: string | null; id?: number; admin: boolean; limited?: boolean; webView?: boolean; account?: string; password?: boolean; passkeys?: boolean; provider?: string };

export const session = $state({
  /** False until Mango has said who we are. */
  known: false,
  /** Set when Mango could not be asked. */
  error: null as string | null,
  login: true,
  /** No password exists yet: the first thing to do is set one. */
  setup: false,
  /** Setting it takes the setup code too: this browser is not on Mango's own machine. */
  setupCode: false,
  /** Whoever holds an admin's invitation can make an account: the main page is shown, and offers it. */
  signup: false,
  signedIn: false,
  /** More than one account exists: signing in takes a name as well. */
  named: false,
  /** The account this browser is signed in to. */
  name: null as string | null,
  /** Its number. Each account numbers its chapters from 1: page addresses carry this, so the browser keeps them apart. */
  id: null as number | null,
  /** Whether that account may change what all accounts share: the accounts themselves, and the solver. */
  admin: false,
  /** Whether that account has a password: one made through the provider has none at first. */
  password: true,
  /** A passkey opens some account here: signing in offers it. */
  passkeys: false,
  /** What the sign-in provider is called, when whoever runs this Mango named one. */
  provider: null as string | null,
  /** An admin set limits on this account, and looks after its extensions. */
  limited: false,
  /** Whether this account may open a source's site in a web view, and this Mango has one. */
  webView: false,
  /** Where this reader's account is kept, when whoever runs this Mango keeps one: their plan, billing and the like. */
  account: null as string | null,
});

export async function loadSession() {
  try {
    Object.assign(session, { id: null }, await get<Status>('/auth'), { known: true, error: null });
    // Signed in when no password is asked for, too: the owner's library is open to this browser.
    await noteWho(session.signedIn || !session.login).catch(() => {});
  } catch (e) {
    session.error = message(e);
  }
}

// Any call can find the session gone: it ran out, or the password changed elsewhere.
gate.lost = (code) => {
  session.signedIn = false;
  session.setup = code === 'setup_required';
};

/** Signs in, or with `first` sets the password. The page starts over once it worked. */
export async function signIn(password: string, first: boolean, name = '', code = '') {
  await send('POST', first ? '/auth/setup' : '/auth/login', { password, name, code });
  location.reload();
}

/** Goes to the sign-in provider, which sends the browser back here signed in; with `join`, joined to this account. */
export async function leaveForProvider(asked: { join?: boolean; password?: string } = {}) {
  const { url } = await send<{ url: string }>('POST', '/auth/provider', { ...asked, folder: new URL('.', document.baseURI).pathname });
  location.assign(url);
}

/** Why the provider sent the browser back empty-handed: Mango says so in the address. */
const CAME_BACK: Record<string, string> = {
  provider_unknown: 'No account here is connected to that sign-in. Sign in with your password, then connect the two under Settings, Account.',
  provider_expired: 'That sign-in took too long, or began in another browser. Try again.',
  provider_refused: 'The sign-in was refused or called off there.',
  provider_failed: "The sign-in provider did not answer as it should. Mango’s log says why.",
  provider_taken: 'Another account here is connected to that sign-in.',
};

/** The reason in the address, in words, told once; null when there is none. */
export function whyBack(): string | null {
  const why = new URLSearchParams(location.search).get('signin');
  if (!why) return null;
  history.replaceState(history.state, '', location.pathname + location.hash);
  return CAME_BACK[why] ?? CAME_BACK.provider_failed;
}

/** Makes an account with an invitation's code and signs in to it. The page starts over, as after signing in. */
export async function signUp(name: string, password: string, code: string) {
  await send('POST', '/auth/signup', { name, password, code });
  location.reload();
}

export async function signOut() {
  // Whoever signs in next on this device is not to hear of this account's chapters.
  await turnOff().catch(() => {});
  // Chapters kept on this device go too, before Mango is asked: whoever signs in next is not
  // to read them, even when the sign-out call itself fails for want of a connection.
  await forgetAll().catch(() => {});
  dropAll();
  await send('POST', '/auth/logout');
  location.reload();
}
