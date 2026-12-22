// Passkeys: the browser's half. What it needs comes from Mango, and what it makes goes back there as base64url.

import { send } from './api';

type Offer = { challenge: string; host: string; user: { id: string; name: string }; algorithms: number[]; known: string[] };

const text = (bytes: ArrayBuffer) => btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
const bytes = (value: string) => Uint8Array.from(atob(value.replaceAll('-', '+').replaceAll('_', '/')), (c) => c.charCodeAt(0));

/** Why this browser cannot use passkeys here, in words for the reader; null when it can. */
export function noPasskeys(): string | null {
  if (!isSecureContext) return 'Browsers allow passkeys only over HTTPS. Open Mango at an https:// address to add one.';
  if (typeof PublicKeyCredential === 'undefined') return 'This browser has no passkeys.';
  if (/^[\d.]+$|^\[/.test(location.hostname)) return 'Passkeys belong to a name. Open Mango by its name rather than by an address made of numbers to add one.';
  return null;
}

/** What to tell when the browser did not go through with it. Null when the reader closed its window. */
export function passkeyTrouble(error: unknown): string | null {
  if (!(error instanceof DOMException)) return null;
  if (error.name === 'InvalidStateError') return 'This device has a passkey for your account already.';
  return error.name === 'NotAllowedError' || error.name === 'AbortError' ? '' : `The browser could not use a passkey: ${error.message}`;
}

/** Makes a passkey on this device, or one the browser can reach, and gives it to the signed-in account. */
export async function addPasskey(name: string, password: string) {
  const offer = await send<Offer>('POST', '/auth/passkeys/new', { password });
  const made = (await navigator.credentials.create({
    publicKey: {
      challenge: bytes(offer.challenge),
      rp: { id: offer.host, name: 'Mango' },
      user: { id: bytes(offer.user.id), name: offer.user.name, displayName: offer.user.name },
      pubKeyCredParams: offer.algorithms.map((alg) => ({ type: 'public-key', alg })),
      excludeCredentials: offer.known.map((id) => ({ type: 'public-key', id: bytes(id) })),
      // Kept on the device, so that signing in asks for no name; and it checks who holds it.
      authenticatorSelection: { residentKey: 'required', requireResidentKey: true, userVerification: 'required' },
      attestation: 'none',
      timeout: 240_000,
    },
  })) as PublicKeyCredential;
  const answer = made.response as AuthenticatorAttestationResponse;
  const key = answer.getPublicKey();
  if (!key) throw new Error('The device made a kind of passkey Mango cannot check.');
  await send('POST', '/auth/passkeys', {
    name,
    clientData: text(answer.clientDataJSON),
    authenticatorData: text(answer.getAuthenticatorData()),
    publicKey: text(key),
    algorithm: answer.getPublicKeyAlgorithm(),
  });
}

/** Signs in with a passkey: the device says whose. */
export async function passkeySignIn() {
  const { challenge, host } = await send<{ challenge: string; host: string }>('POST', '/auth/passkeys/challenge');
  const shown = (await navigator.credentials.get({
    publicKey: { challenge: bytes(challenge), rpId: host, userVerification: 'required', timeout: 240_000 },
  })) as PublicKeyCredential;
  const answer = shown.response as AuthenticatorAssertionResponse;
  await send('POST', '/auth/passkeys/login', {
    id: text(shown.rawId),
    clientData: text(answer.clientDataJSON),
    authenticatorData: text(answer.authenticatorData),
    signature: text(answer.signature),
  });
}
