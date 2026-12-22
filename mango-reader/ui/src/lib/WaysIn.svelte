<!--
  Signing in without the password, for the signed-in account: its passkeys, and the account
  elsewhere it is connected to, where whoever runs this Mango named a provider.
-->
<script lang="ts">
  import { get, message, send } from './api';
  import Icon from './Icon.svelte';
  import Notice from './Notice.svelte';
  import { addPasskey, noPasskeys, passkeyTrouble } from './passkey';
  import { leaveForProvider, session, whyBack } from './session.svelte';
  import { ago } from './util';

  type Passkey = { id: number; name: string; host: string; createdAt: number; usedAt: number | null };

  const without = noPasskeys();

  let passkeys = $state<Passkey[]>([]);
  let name = $state('');
  let password = $state('');
  let error = $state<string | null>(null);
  let busy = $state(false);

  /** What the connected account is called at the provider; undefined until Mango has said. */
  let joined = $state<string | null>();
  let joinPassword = $state('');
  let joinError = $state<string | null>(null);
  /** Connecting did not work at the provider, and the browser is back. */
  const back = whyBack();

  async function load() {
    passkeys = (await get<{ passkeys: Passkey[] }>('/auth/passkeys')).passkeys;
  }

  async function withPasskeys(work: () => Promise<unknown>) {
    error = null;
    busy = true;
    try {
      await work();
      await load();
    } catch (e) {
      error = (passkeyTrouble(e) ?? message(e)) || null;
    }
    busy = false;
  }

  function add(event: SubmitEvent) {
    event.preventDefault();
    withPasskeys(async () => {
      await addPasskey(name, password);
      name = password = '';
    });
  }

  async function withProvider(work: () => Promise<unknown>) {
    joinError = null;
    try {
      await work();
      joined = (await get<{ joined: string | null }>('/auth/provider')).joined;
    } catch (e) {
      joinError = message(e);
    }
  }

  function changeProvider(event: SubmitEvent) {
    event.preventDefault();
    withProvider(async () => {
      if (joined == null) return leaveForProvider({ join: true, password: joinPassword });
      await send('DELETE', '/auth/provider', { password: joinPassword });
      joinPassword = '';
    });
  }

  load().catch((e) => (error = message(e)));
  if (session.provider) withProvider(async () => {}).then(() => (joinError ??= back));
</script>

<section class="card">
  <h3>Passkeys</h3>
  <div class="set stack">
    <div class="what">
      <span>
        Sign in with your fingerprint, face or screen lock, or with a security key. A passkey stands in for the password and the authenticator's code. Changing the
        password leaves passkeys as they are; remove the ones you no longer want.
      </span>
      {#if without}<span>{without}</span>{/if}
    </div>
  </div>
  {#if passkeys.length}
    <ul class="rows">
      {#each passkeys as passkey (passkey.id)}
        <li>
          <span class="main">
            <strong>{passkey.name}</strong>
            <span>For {passkey.host} · added {ago(passkey.createdAt)} · {passkey.usedAt ? `last used ${ago(passkey.usedAt)}` : 'not used yet'}</span>
          </span>
          <span class="tools">
            <button class="btn" disabled={busy} aria-label="Remove {passkey.name}" onclick={() => withPasskeys(() => send('DELETE', `/auth/passkeys/${passkey.id}`))}>Remove</button>
          </span>
        </li>
      {/each}
    </ul>
  {/if}
  {#if !without}
    <form class="set" onsubmit={add}>
      <label class="field grow">
        <span class="sr">What to call the passkey</span>
        <input type="text" bind:value={name} placeholder="Name, such as Phone" autocomplete="off" maxlength="80" required />
      </label>
      {#if session.password}
        <label class="field grow">
          <span class="sr">Your password, to add a passkey</span>
          <input type="password" bind:value={password} placeholder="Password" autocomplete="current-password" required />
        </label>
      {/if}
      <button class="btn ink" disabled={busy}><Icon name="lock" size={18} />Add a passkey</button>
    </form>
  {/if}
  {#if error}<div class="set stack"><Notice {error} /></div>{/if}
</section>

{#if session.provider && (joined !== undefined || joinError)}
  <section class="card">
    <h3>Sign in with {session.provider}</h3>
    <div class="set stack">
      <div class="what">
        {#if joined != null}
          <strong>Connected to {joined}</strong>
          <span>Signing in there opens this account, without the password or the authenticator's code.</span>
        {:else}
          <span>Connect this account to yours there, and signing in there opens it, without the password or the authenticator's code.</span>
        {/if}
      </div>
    </div>
    <form class="set" onsubmit={changeProvider}>
      {#if session.password}
        <label class="field grow">
          <span class="sr">Your password, for {session.provider}</span>
          <input type="password" bind:value={joinPassword} placeholder="Password" autocomplete="current-password" required />
        </label>
      {/if}
      <button class="btn" class:ink={joined == null}>{joined == null ? `Connect ${session.provider}` : 'Disconnect'}</button>
    </form>
    {#if joinError}<div class="set stack"><Notice error={joinError} /></div>{/if}
  </section>
{/if}

<style>
  /* As the cards around these in Settings. */
  .card {
    border: 3px solid var(--ink);
    background: var(--surface);
    box-shadow: var(--sh-5);
  }

  h3 {
    padding: 9px 16px;
    background: var(--ink);
    color: var(--paper);
    font-size: 12px;
    font-weight: 900;
    letter-spacing: 0.14em;
    text-transform: uppercase;
  }

  .set {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 24px;
    padding: 14px 16px;
    border-bottom: 2px solid var(--ink);
  }

  .set:last-child {
    border-bottom: 0;
  }

  .set.stack {
    flex-direction: column;
    align-items: flex-start;
  }

  .what {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .what strong {
    font-weight: 900;
    overflow-wrap: anywhere;
  }

  .what span {
    color: var(--muted);
    font-size: 13px;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    flex-wrap: wrap;
    padding: 6px 16px;
  }

  li .main {
    flex-basis: 140px;
  }

  .grow {
    flex: 1 1 220px;
    box-shadow: none;
  }
</style>
