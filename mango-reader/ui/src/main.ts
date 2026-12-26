import './app.css';
import './obi.css';
import { mount } from 'svelte';
import App from './App.svelte';
import { initDisplay } from './lib/display.svelte';
import { loadPrefs, prefs } from './lib/prefs.svelte';
import { startWorker } from './lib/offline';
import { loadSession, session } from './lib/session.svelte';
import { adoptServerTheme, initTheme } from './lib/theme.svelte';
import { sendHeld } from './lib/unsent';

// A tracker that signs in through its own page sends the browser back here with its
// answer in the address. It is put aside for the Trackers settings, which finish the
// sign-in, and the address is tidied so a reload does not send it twice.
const answer = new URLSearchParams(location.search);
if (answer.has('code') && answer.has('state')) {
  sessionStorage.setItem('tracker.answer', JSON.stringify({ code: answer.get('code'), state: answer.get('state') }));
  history.replaceState(null, '', location.pathname + '#/settings/trackers');
  // The router read the address when it was loaded, and this change is a silent one.
  dispatchEvent(new HashChangeEvent('hashchange'));
}

// The theme is applied from this browser's copy first, so the first paint is right
// before the server has answered. The server's copy then takes over, once Mango
// has said this browser is signed in.
initTheme();
initDisplay();
loadSession().then(() => {
  if (session.signedIn) loadPrefs().then(adoptServerTheme);
  // Places read with no connection go once Mango answers: now, and whenever the connection is back.
  sendHeld();
});
addEventListener('online', () => void sendHeld());
// Settings that could not be read are asked for again, at the next screen or once the connection is back.
const readAgain = () => {
  if (session.signedIn && !prefs.ready) loadPrefs().then(adoptServerTheme);
};
addEventListener('online', readAgain);
addEventListener('hashchange', readAgain);

mount(App, { target: document.getElementById('app')! });
// Chapters kept on this device are read through it when Mango cannot be reached.
startWorker();
