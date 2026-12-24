<!--
  Signing in without the password, for the signed-in account: its passkeys, and the account
  elsewhere it is connected to, where whoever runs this Mango named a provider.
-->
<script lang="ts">
  import { get, message, send } from './api';
  import CardHead from './CardHead.svelte';
  import Icon from './Icon.svelte';
  import Notice from './Notice.svelte';
  import { addPasskey, noPasskeys, passkeyTrouble } from './passkey';
  import { leaveForProvider, session, whyBack } from './session.svelte';
  import Sure from './Sure.svelte';
  import { ago } from './util';
  import What from './What.svelte';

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
  <CardHead
    title="Passkeys"
    tip="Sign in with your fingerprint, face, screen lock or a security key instead of your password and 2FA code. Changing your password does not remove passkeys."
  />
  {#if without}<div class="set"><p class="muted">{without}</p></div>{/if}
  {#if passkeys.length}
    <ul class="rows">
      {#each passkeys as passkey (passkey.id)}
        <li>
          <span class="main">
            <strong>{passkey.name}</strong>
            <span>For {passkey.host} · added {ago(passkey.createdAt)} · {passkey.usedAt ? `last used ${ago(passkey.usedAt)}` : 'never used'}</span>
          </span>
          <span class="tools">
            <Sure ask="Really remove?" label="Remove {passkey.name}" disabled={busy} onsure={() => withPasskeys(() => send('DELETE', `/auth/passkeys/${passkey.id}`))}>Remove</Sure>
          </span>
        </li>
      {/each}
    </ul>
  {/if}
  {#if !without}
    <form class="set" onsubmit={add}>
      <label class="field grow">
        <span class="sr">Passkey name</span>
        <input type="text" bind:value={name} placeholder="Name (e.g. Phone)" autocomplete="off" maxlength="80" required />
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
    <CardHead title="Sign in with {session.provider}" tip="Signs in to this account without your password or 2FA code." />
    {#if joined != null}<div class="set"><What label="Connected to {joined}" /></div>{/if}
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
    flex-wrap: nowrap;
    align-items: flex-start;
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
