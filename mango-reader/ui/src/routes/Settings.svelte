<script lang="ts">
  import { untrack } from 'svelte';
  import Switch from '../lib/Switch.svelte';
  import AccountLimits from '../lib/AccountLimits.svelte';
  import { get, message, send, type Backup, type Category, type Orphan, type ReadFiles, type Tracker } from '../lib/api';
  import { COVERS, detectDevice, DEVICES, display, MENUS, PAGES, setDisplay, SIZES, thisDevice, type Device } from '../lib/display.svelte';
  import CardHead from '../lib/CardHead.svelte';
  import Icon, { type IconName } from '../lib/Icon.svelte';
  import Locked from '../lib/Locked.svelte';
  import Notice from '../lib/Notice.svelte';
  import Secret from '../lib/Secret.svelte';
  import { lacks, loadPlan, plan, tooOften } from '../lib/plan.svelte';
  import { pref, setPref } from '../lib/prefs.svelte';
  import * as push from '../lib/push';
  import { ACTIONS, byDevice, FIXED, keyName, KINDS, profile, setProfile, type Action, type Kind } from '../lib/reader';
  import ReaderPrefs from '../lib/ReaderPrefs.svelte';
  import { route } from '../lib/router.svelte';
  import { session, signOut } from '../lib/session.svelte';
  import Storage from '../lib/Storage.svelte';
  import Sure from '../lib/Sure.svelte';
  import WaysIn from '../lib/WaysIn.svelte';
  import What from '../lib/What.svelte';
  import { savingData, savingForBrowser, setSavingData } from '../lib/saver';
  import { markdown } from '../lib/markdown';
  import { allReleases, changes, worthShowing } from '../lib/releases';
  import { againTour } from '../lib/guide.svelte';
  import { fail, tell } from '../lib/undoing.svelte';
  import { ago, copyText, sized } from '../lib/util';
  import { checkVersion, version as about } from '../lib/version.svelte';
  import { AREAS, contrast, print } from '../lib/colors';
  import Preview from '../lib/obi/Preview.svelte';
  import { activeName, banded, DESIGNS, isHex, palette, PRESETS, saveTheme, sound, SPOTS, theme, type Theme } from '../lib/theme.svelte';

  // One group is on screen at a time. Which one is in the address: #/settings/<id>.
  const TABS: { id: string; label: string; icon: IconName }[] = [
    { id: 'appearance', label: 'Appearance', icon: 'eye' },
    { id: 'reader', label: 'Reader', icon: 'book' },
    { id: 'library', label: 'Library', icon: 'bookmark' },
    { id: 'downloads', label: 'Downloads', icon: 'download' },
    { id: 'sources', label: 'Sources', icon: 'puzzle' },
    { id: 'trackers', label: 'Trackers', icon: 'link' },
    { id: 'account', label: 'Account', icon: 'user' },
    { id: 'about', label: 'About', icon: 'info' },
  ];
  const tab = $derived(TABS.find((entry) => entry.id === route.path.split('/')[2]) ?? TABS[0]);

  // On a narrow screen the groups are a strip that scrolls sideways; keep the open one in view.
  let rail = $state<HTMLElement>();
  $effect(() => {
    void tab.id;
    const open = rail?.querySelector<HTMLElement>('[aria-current]');
    if (rail && open) rail.scrollTo({ left: open.offsetLeft - 24 });
  });

  // Body text needs this much contrast between ink and paper to stay readable.
  const ENOUGH = 7;
  // The reader's settings are held once for each kind of series; this is the one on show.
  let kind = $state<Kind>('manga');
  // Which kind of device the reader settings below are for: this one, unless another is picked.
  let picked = $state<Device | null>(null);
  const here = $derived(thisDevice());
  const forDevice = $derived(picked ?? here);
  const deviceName = (device: Device) => DEVICES.find(([each]) => each === device)?.[1] ?? device;
  const FOLLOWS: [Theme['follow'], string][] = [
    ['system', 'System'],
    ['light', 'Light'],
    ['dark', 'Dark'],
  ];

  /** Saves a setting. One Mango refuses goes back to what it was, and the reader is told why. */
  const save = (key: string, value: unknown) => setPref(key, value).catch(fail);

  let version = $state('');

  const t = $derived(theme.value);
  const d = $derived(display.value);
  const names = [...Object.keys(PRESETS), 'Custom'];

  function change(patch: Partial<Theme>) {
    saveTheme({ ...t, ...patch }).catch(fail);
  }

  // ---------- custom colors ----------

  let paper = $state(theme.value.custom.paper);
  let ink = $state(theme.value.custom.ink);
  let agreed = $state(false);
  const ratio = $derived(isHex(paper) && isHex(ink) ? contrast(paper, ink) : 0);
  const weak = $derived(ratio < ENOUGH);

  const slotted = (slot: 'light' | 'dark', name: string): Partial<Theme> => (slot === 'dark' ? { dark: name } : { light: name });

  function useCustom() {
    // Low contrast is the owner's call to make, but never a silent one.
    if (weak && !agreed) {
      agreed = true;
      return;
    }
    agreed = false;
    // They go into whichever of the two themes is showing now.
    const night = t.follow === 'dark' || (t.follow === 'system' && activeName(t) === t.dark && t.dark !== t.light);
    change({ custom: { paper, ink }, ...slotted(night ? 'dark' : 'light', 'Custom') });
  }

  // ---------- import and export ----------

  let pasted = $state('');
  let importError = $state<string | null>(null);
  let copied = $state(false);
  const exported = $derived(JSON.stringify(t, null, 2));

  async function copy() {
    // The browser's clipboard is offered over HTTPS only; copyText also copies the old way.
    if (!(await copyText(exported))) {
      tell('Could not copy the theme. Select the text and copy it manually.');
      return;
    }
    copied = true;
    setTimeout(() => (copied = false), 2000);
  }

  function importTheme() {
    importError = null;
    let raw: unknown;
    try {
      raw = JSON.parse(pasted);
    } catch {
      importError = 'Invalid theme: the text is not valid JSON.';
      return;
    }
    const next = sound(raw);
    const worst = Math.min(...[next.light, next.dark].map((name) => contrast(palette(next, name).paper, palette(next, name).ink)));
    if (worst < ENOUGH && !agreed) {
      agreed = true;
      importError = `This theme has a contrast ratio of ${worst.toFixed(1)}:1, below the recommended ${ENOUGH}:1. Select Import again to use it anyway.`;
      return;
    }
    agreed = false;
    paper = next.custom.paper;
    ink = next.custom.ink;
    pasted = '';
    saveTheme(next).catch(fail);
  }

  // ---------- switches kept as settings ----------

  const flip = (key: string) => save(key, !pref(key, false));

  function toggleIn(key: string, id: number) {
    const list = pref<number[]>(key, []);
    save(key, list.includes(id) ? list.filter((other) => other !== id) : [...list, id]);
  }

  // ---------- categories ----------

  let categories = $state<Category[]>([]);
  let fresh = $state('');
  let editing = $state<number | null>(null);
  let renamed = $state('');
  let categoriesError = $state<string | null>(null);

  async function loadCategories() {
    categoriesError = null;
    try {
      categories = (await get<{ categories: Category[] }>('/categories')).categories;
    } catch (e) {
      categoriesError = message(e);
    }
  }

  async function attempt(work: () => Promise<unknown>) {
    try {
      await work();
      await loadCategories();
    } catch (e) {
      fail(e);
    }
  }

  function add(event: SubmitEvent) {
    event.preventDefault();
    attempt(async () => {
      await send('POST', '/categories', { name: fresh });
      fresh = '';
    });
  }

  function rename(event: SubmitEvent, id: number) {
    event.preventDefault();
    attempt(async () => {
      await send('PUT', `/categories/${id}`, { name: renamed });
      editing = null;
    });
  }

  function move(index: number, by: number) {
    const ids = categories.map((c) => c.id);
    const [id] = ids.splice(index, 1);
    ids.splice(index + by, 0, id);
    attempt(() => send('PUT', '/categories', { ids }));
  }

  // Only the Library group shows categories, so they are read when it first opens.
  let asked = false;
  $effect(() => {
    if (tab.id !== 'library' || asked) return;
    asked = true;
    loadCategories();
  });

  // ---------- trackers ----------

  const ANILIST_PIN = 'https://anilist.co/api/v2/oauth/pin';
  // Where a tracker that signs in through its own page sends the browser back to.
  const home = location.origin + location.pathname;

  let trackers = $state<Tracker[]>([]);
  let working = $state<number | null>(null);
  // What is typed into each tracker's sign-in form. Sent once, never kept.
  let typed = $state<Record<number, { name: string; secret: string }>>({});

  const clientOf = (t: Tracker) => pref(`trackers.client.${t.id}`, '');
  const setClient = (t: Tracker, value: string) => save(`trackers.client.${t.id}`, value.trim());

  let trackersError = $state<string | null>(null);

  async function loadTrackers() {
    trackersError = null;
    try {
      const answer = (await get<{ trackers: Tracker[] }>('/trackers')).trackers;
      for (const t of answer) typed[t.id] ??= { name: '', secret: '' };
      trackers = answer;
    } catch (e) {
      trackersError = message(e);
    }
  }

  async function tracking(t: Tracker, work: () => Promise<unknown>) {
    working = t.id;
    try {
      await work();
      await loadTrackers();
    } catch (e) {
      fail(e);
    }
    working = null;
  }

  function signIn(event: SubmitEvent, t: Tracker) {
    event.preventDefault();
    const form = typed[t.id];
    tracking(t, async () => {
      await send('POST', `/trackers/${t.id}/login`, t.login === 'token' ? { token: form.secret } : { username: form.name, password: form.secret });
      form.name = form.secret = '';
    });
  }

  // Leaves for the tracker's own page. It sends the browser back to `home` with its answer.
  function leaveFor(t: Tracker) {
    tracking(t, async () => {
      const { url } = await send<{ url: string }>('POST', `/trackers/${t.id}/authorize`, { clientId: clientOf(t), redirect: home });
      location.href = url;
    });
  }

  // For when the tracker's page did not lead back here: the address it led to, pasted in.
  function finish(event: SubmitEvent, t: Tracker) {
    event.preventDefault();
    const form = typed[t.id];
    tracking(t, async () => {
      const answer = new URLSearchParams(form.secret.includes('?') ? form.secret.slice(form.secret.indexOf('?') + 1) : form.secret);
      await send('POST', `/trackers/${t.id}/login`, { code: answer.get('code') ?? '', state: answer.get('state') ?? '' });
      form.secret = '';
    });
  }

  // Read when the group first opens. An answer a tracker's page sent back is handed over first.
  let askedTrackers = false;
  $effect(() => {
    if (tab.id !== 'trackers' || askedTrackers) return;
    askedTrackers = true;
    (async () => {
      const landed = sessionStorage.getItem('tracker.answer');
      sessionStorage.removeItem('tracker.answer');
      try {
        // Only MyAnimeList signs in this way.
        if (landed) await send('POST', '/trackers/1/login', JSON.parse(landed));
      } catch (e) {
        fail(e);
      }
      await loadTrackers();
    })();
  });

  // ---------- account ----------

  let current = $state('');
  let renewed = $state('');
  let accountError = $state<string | null>(null);
  let changed = $state(false);

  async function changePassword(event: SubmitEvent) {
    event.preventDefault();
    accountError = null;
    changed = false;
    try {
      await send('PUT', '/auth/password', { current, password: renewed });
      current = renewed = '';
      changed = session.password = true;
    } catch (e) {
      accountError = message(e);
    }
  }

  // ---------- two-factor authentication and app passwords ----------

  type TwoStep = { on: boolean; codesLeft: number };
  type AppPassword = { id: number; name: string; api: boolean; readOnly: boolean; createdAt: number; usedAt: number | null; password?: string };

  let twoStep = $state<TwoStep | null>(null);
  /** The authenticator being set up: its key, its link, and the link as a picture to scan. */
  let enrollment = $state<{ secret: string; uri: string; picture: string } | null>(null);
  let twoStepCode = $state('');
  let twoStepPassword = $state('');
  /** Recovery codes, shown once, just after they were made. */
  let recovery = $state<string[]>([]);
  let twoStepError = $state<string | null>(null);

  let apps = $state<AppPassword[]>([]);
  let appName = $state('');
  /** The next app password is an API token, for scripts calling /api. */
  let appApi = $state(false);
  /** And one that only reads. */
  let appReads = $state(false);
  /** The app password just made, with the password, shown this once. */
  let madeApp = $state<AppPassword | null>(null);
  let appsError = $state<string | null>(null);

  /** The browsers signed in to this account. */
  type SignedIn = { id: string; agent: string; createdAt: number; seenAt: number; this: boolean };
  let devices = $state<SignedIn[]>([]);
  /** Data saver, which is this device's own. */
  let saver = $state(savingData());
  /** Whether it is on only because the browser asks to save data. */
  let saverByBrowser = $state(savingForBrowser());
  let devicesError = $state<string | null>(null);

  async function withDevices(work: () => Promise<unknown>) {
    devicesError = null;
    try {
      await work();
      devices = (await get<{ devices: SignedIn[] }>('/auth/devices')).devices;
    } catch (e) {
      devicesError = message(e);
    }
  }

  /** A browser's name for itself, cut down to what a person tells it by. */
  function browserName(agent: string) {
    const browser = /Edg\//.test(agent) ? 'Edge' : /Firefox\//.test(agent) ? 'Firefox' : /Chrome\//.test(agent) ? 'Chrome' : /Safari\//.test(agent) ? 'Safari' : '';
    const system = /iPhone|iPad/.test(agent) ? 'iOS' : /Android/.test(agent) ? 'Android' : /Windows/.test(agent) ? 'Windows' : /Mac OS X/.test(agent) ? 'macOS' : /Linux/.test(agent) ? 'Linux' : '';
    return [browser, system].filter(Boolean).join(' on ') || agent.slice(0, 60) || 'A browser';
  }

  async function withTwoStep(work: () => Promise<unknown>) {
    twoStepError = null;
    try {
      await work();
      twoStep = await get<TwoStep>('/auth/two-step');
    } catch (e) {
      twoStepError = message(e);
    }
  }

  function startTwoStep() {
    withTwoStep(async () => {
      const offer = await send<{ secret: string; uri: string }>('POST', '/auth/two-step');
      // Only this step needs the picture maker, so it loads only now.
      const { default: qrcode } = await import('qrcode-generator');
      const qr = qrcode(0, 'M');
      qr.addData(offer.uri);
      qr.make();
      enrollment = { ...offer, picture: qr.createSvgTag({ cellSize: 4, margin: 2, scalable: true }) };
      twoStepCode = '';
      recovery = [];
    });
  }

  function confirmTwoStep(event: SubmitEvent) {
    event.preventDefault();
    withTwoStep(async () => {
      recovery = (await send<{ codes: string[] }>('PUT', '/auth/two-step', { code: twoStepCode })).codes;
      enrollment = null;
    });
  }

  function newRecovery(event: SubmitEvent) {
    event.preventDefault();
    withTwoStep(async () => {
      recovery = (await send<{ codes: string[] }>('POST', '/auth/two-step/codes', { password: twoStepPassword })).codes;
      twoStepPassword = '';
    });
  }

  function leaveTwoStep() {
    if (!twoStepPassword) {
      twoStepError = 'Enter your password first.';
      return;
    }
    withTwoStep(async () => {
      await send('DELETE', '/auth/two-step', { password: twoStepPassword });
      twoStepPassword = '';
      recovery = [];
    });
  }

  async function withApps(work: () => Promise<unknown>) {
    appsError = null;
    try {
      await work();
      apps = (await get<{ apps: AppPassword[] }>('/auth/apps')).apps;
    } catch (e) {
      appsError = message(e);
    }
  }

  function addApp(event: SubmitEvent) {
    event.preventDefault();
    withApps(async () => {
      madeApp = await send<AppPassword>('POST', '/auth/apps', { name: appName, api: appApi, readOnly: appApi && appReads });
      appName = '';
      appApi = appReads = false;
    });
  }

  function removeApp(id: number) {
    withApps(async () => {
      await send('DELETE', `/auth/apps/${id}`);
      if (madeApp?.id === id) madeApp = null;
    });
  }

  let askedSignIn = false;
  $effect(() => {
    if (tab.id !== 'account' || askedSignIn || !session.login || !session.signedIn) return;
    askedSignIn = true;
    withTwoStep(async () => {});
    withApps(async () => {});
    withDevices(async () => {});
  });

  // ---------- accounts, for an admin ----------

  type Account = { id: number; name: string; admin: boolean; createdAt: number; hasPassword: boolean; twoStep: boolean; passkeys: number };

  let users = $state<Account[]>([]);
  let usersError = $state<string | null>(null);
  let newcomer = $state({ name: '', password: '', admin: false });
  /** The account whose new password is being typed. */
  let rekeyed = $state<number | null>(null);
  let rekey = $state('');
  /** The account whose limits are open. */
  let limiting = $state<number | null>(null);

  async function withUsers(work: () => Promise<unknown>) {
    usersError = null;
    try {
      await work();
      users = (await get<{ users: Account[] }>('/users')).users;
    } catch (e) {
      usersError = message(e);
    }
  }

  function addUser(event: SubmitEvent) {
    event.preventDefault();
    withUsers(async () => {
      await send('POST', '/users', newcomer);
      newcomer = { name: '', password: '', admin: false };
    });
  }

  function setKey(event: SubmitEvent, id: number) {
    event.preventDefault();
    withUsers(async () => {
      await send('PUT', `/users/${id}`, { password: rekey });
      rekeyed = null;
      rekey = '';
    });
  }

  // What a hosted reader's plan leaves out, said in words on the account group.
  const leftOut = $derived(
    plan.is
      ? [
          !plan.is.trackers && 'Trackers',
          !plan.is.autoDownload && 'Automatic downloads',
          lacks('webView') && 'Web view',
          !plan.is.opds && 'OPDS reading apps',
          !plan.is.proxy && 'Proxy',
          tooOften(6) && `Library updates more often than every ${plan.is.updatesEvery} hours`,
        ].filter((what): what is string => typeof what === 'string')
      : [],
  );

  // A hosted reader's plan and storage, fresh each time the account group opens.
  $effect(() => {
    if (tab.id === 'account' && session.account) loadPlan(true);
  });

  let askedUsers = false;
  $effect(() => {
    if (tab.id !== 'account' || askedUsers || !session.login || !session.admin) return;
    askedUsers = true;
    withUsers(async () => {});
    if (session.signup) withInvites(async () => {});
  });

  // ---------- invitations, for an admin ----------

  type Invite = { id: number; note: string; createdAt: number; expiresAt: number; usedAt: number | null; usedBy: string | null; code?: string };

  let invites = $state<Invite[]>([]);
  let invitesError = $state<string | null>(null);
  let invitee = $state('');
  /** The invitation just made: the one moment its code can be shown. */
  let made = $state<Invite | null>(null);
  let linkCopied = $state(false);
  // The code stays after the #, which a browser sends to no server.
  const inviteLink = $derived(made?.code ? `${location.origin}${location.pathname}#/join/${made.code}` : '');

  async function withInvites(work: () => Promise<unknown>) {
    invitesError = null;
    try {
      await work();
      invites = (await get<{ invites: Invite[] }>('/invites')).invites;
    } catch (e) {
      invitesError = message(e);
    }
  }

  function addInvite(event: SubmitEvent) {
    event.preventDefault();
    withInvites(async () => {
      made = await send<Invite>('POST', '/invites', { note: invitee });
      invitee = '';
      linkCopied = false;
    });
  }

  function removeInvite(id: number) {
    if (made?.id === id) made = null;
    withInvites(() => send('DELETE', `/invites/${id}`));
  }

  async function copyInvite() {
    if (await copyText(inviteLink)) linkCopied = true;
    else invitesError = 'Could not copy the link. Select it and copy it manually.';
  }

  function inviteState(invite: Invite): string {
    if (invite.usedAt) return `Used ${ago(invite.usedAt)}${invite.usedBy ? ` by ${invite.usedBy}` : ''}`;
    if (invite.expiresAt * 1000 < Date.now()) return 'Expired';
    return `Valid until ${new Date(invite.expiresAt * 1000).toLocaleDateString()}`;
  }

  // ---------- the solver ----------

  let solver = $state({ url: '', timeoutSecs: 60 });
  let solverError = $state<string | null>(null);
  let solverSaved = $state(false);

  async function saveSolver(event: SubmitEvent) {
    event.preventDefault();
    solverError = null;
    solverSaved = false;
    try {
      solver = await send('PUT', '/solver', solver);
      solverSaved = true;
    } catch (e) {
      solverError = message(e);
    }
  }

  let askedSolver = false;
  $effect(() => {
    if (tab.id !== 'sources' || askedSolver || !session.admin) return;
    askedSolver = true;
    get<typeof solver>('/solver')
      .then((kept) => (solver = kept))
      .catch((e) => (solverError = message(e)));
  });

  let askedProxy = false;
  $effect(() => {
    if (tab.id !== 'sources' || askedProxy || !proxyOpen || lacks('proxy')) return;
    askedProxy = true;
    get<ProxyKept>('/proxy')
      .then((kept) => (proxy = shownProxy(kept)))
      .catch((e) => (proxyError = message(e)));
  });

  // ---------- the proxy ----------

  /** The password itself never comes back, only whether there is one. */
  type ProxyKept = { url: string; sites: string[]; username: string; hasPassword: boolean };

  const shownProxy = (kept: ProxyKept) => {
    proxyKept = kept;
    return { ...kept, sites: kept.sites.join(', '), password: '' };
  };

  /** What is saved. Its password stays with the address and the name it was entered for. */
  let proxyKept = $state<ProxyKept | null>(null);
  let proxy = $state({ url: '', sites: '', username: '', password: '', hasPassword: false });
  const bare = (address: string) => address.trim().replace(/\/+$/, '');
  const proxyMoved = $derived(proxy.hasPassword && (bare(proxy.url) !== proxyKept?.url || proxy.username.trim() !== proxyKept?.username));
  let proxyError = $state<string | null>(null);
  // Who sets the proxy here: an admin, every account (a Mango run for each reader), or no one.
  let proxySetting = $state<'admin' | 'anyone' | 'off' | null>(null);
  const proxyOpen = $derived(proxySetting === 'anyone' || (proxySetting === 'admin' && session.admin));
  // Only a SOCKS5 proxy takes a name and password: they come up for one, or while a name is kept.
  const signsIn = $derived(/^\s*socks5:\/\//i.test(proxy.url) || proxy.username !== '');
  let proxySaved = $state(false);

  async function saveProxy(event: SubmitEvent) {
    event.preventDefault();
    proxyError = null;
    proxySaved = false;
    try {
      const sites = proxy.sites.split(/[\s,]+/).filter(Boolean);
      // An empty password keeps the one already there, for the same name.
      const kept = await send<ProxyKept>('PUT', '/proxy', { url: proxy.url, sites, username: proxy.username, password: proxy.password });
      proxy = shownProxy(kept);
      proxySaved = true;
    } catch (e) {
      proxyError = message(e);
    }
  }

  // ---------- version ----------

  const v = $derived(about.info);
  let checking = $state(false);
  let versionError = $state<string | null>(null);

  async function check() {
    checking = true;
    versionError = null;
    try {
      await checkVersion();
    } catch (e) {
      versionError = message(e);
    }
    checking = false;
  }

  const day = (iso: string | null) => (iso ? new Date(iso).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' }) : '');

  let localDir = $state('');
  // Why the Java that extensions run on should be updated; told once they have run.
  let oldJava = $state<string | null>(null);
  type Health = { version: string; localDir: string; proxySetting?: 'admin' | 'anyone' | 'off'; host?: { java?: { outdated: string | null } | null } };
  get<Health>('/health')
    .then((health) => ((version = health.version), (localDir = health.localDir), (proxySetting = health.proxySetting ?? 'admin'), (oldJava = health.host?.java?.outdated ?? null)))
    .catch(() => {});

  // What "Export downloads" would hold, asked for when the Downloads group opens.
  type FilesSize = { titles: number; chapters: number; bytes: number };
  let files = $state<FilesSize | null>(null);
  $effect(() => {
    if (tab.id !== 'downloads') return;
    get<FilesSize>('/export/files/size')
      .then((size) => (files = size))
      .catch(() => (files = null));
  });
  const counted = (n: number, word: string) => `${n} ${word}${n === 1 ? '' : 's'}`;

  // ---------- titles left behind with files ----------

  let orphans = $state<Orphan[]>([]);
  $effect(() => {
    if (tab.id !== 'downloads') return;
    get<Orphan[]>('/downloads/orphans')
      .then((found) => (orphans = found))
      .catch(() => (orphans = []));
  });

  async function clearOrphans() {
    try {
      await send('DELETE', '/downloads/orphans');
      orphans = [];
    } catch (e) {
      fail(e);
    }
  }

  // How often the library may be checked by itself, in hours; 0 is only when asked.
  const CHECKS = [
    [0, 'Manual only'],
    [6, 'Every 6 hours'],
    [12, 'Every 12 hours'],
    [24, 'Daily'],
    [48, 'Every 2 days'],
  ] as const;

  // ---------- the page cache ----------

  let cachedBytes = $state<number | null>(null);
  $effect(() => {
    if (tab.id !== 'downloads') return;
    get<{ bytes: number }>('/cache')
      .then((found) => (cachedBytes = found.bytes))
      .catch(() => (cachedBytes = null));
  });

  async function clearCache() {
    try {
      await send('DELETE', '/cache');
      cachedBytes = 0;
    } catch (e) {
      fail(e);
    }
  }

  // ---------- files of chapters already read ----------

  let readFiles = $state<ReadFiles | null>(null);
  $effect(() => {
    if (tab.id !== 'downloads') return;
    get<ReadFiles>('/downloads/read')
      .then((found) => (readFiles = found))
      .catch(() => (readFiles = null));
  });

  async function clearRead() {
    try {
      await send('DELETE', '/downloads/read');
      readFiles = { chapters: 0, bytes: 0 };
      loadPlan(true);
    } catch (e) {
      fail(e);
    }
  }

  // ---------- notifications ----------

  let notifyNote = $state('');

  // The header that signs notifications in: only its name comes back, never its value.
  let notifyHeader = $state<string | null>(null);
  let headerText = $state('');
  let askedHeader = false;
  $effect(() => {
    if (tab.id !== 'library' || askedHeader) return;
    askedHeader = true;
    get<{ name: string | null }>('/notify/header')
      .then((answer) => (notifyHeader = answer.name))
      .catch(() => {});
  });

  async function saveHeader(event: SubmitEvent | null, text: string) {
    event?.preventDefault();
    notifyNote = '';
    try {
      notifyHeader = (await send<{ name: string | null }>('PUT', '/notify/header', { header: text })).name;
      headerText = '';
    } catch (e) {
      notifyNote = message(e);
    }
  }

  async function testNotify() {
    notifyNote = 'Sending…';
    try {
      await send('POST', '/notify/test');
      notifyNote = 'Test sent. If it did not arrive, check the address.';
    } catch (e) {
      notifyNote = message(e);
    }
  }

  // ---------- notifications on this device ----------

  const pushUnable = push.unable();
  let pushOn = $state(false);
  let pushDevices = $state(0);
  let pushBusy = $state(false);
  let pushNote = $state('');

  async function loadPush() {
    try {
      ({ on: pushOn, devices: pushDevices } = await push.state());
    } catch (e) {
      pushNote = message(e);
    }
  }

  $effect(() => {
    if (tab.id === 'library' && !pushUnable) loadPush();
  });

  async function flipPush() {
    if (pushBusy) return;
    pushBusy = true;
    pushNote = '';
    try {
      await (pushOn ? push.turnOff() : push.turnOn());
      await loadPush();
    } catch (e) {
      pushNote = message(e);
    } finally {
      pushBusy = false;
    }
  }

  async function testPush() {
    pushNote = 'Sending…';
    try {
      const sent = await push.test();
      pushNote = sent ? `Sent to ${sent} ${sent === 1 ? 'device' : 'devices'}.` : 'No device received it. Turn notifications off and on again on this device.';
      await loadPush();
    } catch (e) {
      pushNote = message(e);
    }
  }

  // ---------- backups made by themselves ----------

  let backups = $state<Backup[]>([]);
  let backingUp = $state(false);
  /** Why the last backup could not be made, when it could not. */
  let backupFailed = $state<{ at: number; error: string } | null>(null);

  async function loadBackups() {
    ({ backups, failed: backupFailed = null } = await get<{ backups: Backup[]; failed?: typeof backupFailed }>('/backups'));
  }

  $effect(() => {
    if (tab.id === 'sources') loadBackups().catch(() => {});
  });

  let backupNote = $state<string | null>(null);

  async function backUpNow() {
    backingUp = true;
    try {
      const made = await send<{ unchanged?: boolean }>('POST', '/backups');
      backupNote = made.unchanged ? 'No changes since the last backup.' : null;
      await loadBackups();
    } catch (e) {
      fail(e);
    }
    backingUp = false;
  }

  const removeBackup = (name: string) => send('DELETE', `/backups/${name}`).then(loadBackups).catch(fail);

  // ---------- backups copied off this server ----------

  type RemotePlace = { kind: 'webdav' | 's3'; url: string; bucket: string; region: string; prefix: string; user: string; secretSet: boolean };
  type RemoteSent = { at: number; ok: boolean; name?: string; error?: string };
  const NO_PLACE = { kind: '' as '' | 'webdav' | 's3', url: '', bucket: '', region: '', prefix: '', user: '', secret: '', secretSet: false };
  let remote = $state({ ...NO_PLACE });
  let remoteKept = $state(false);
  let remoteLast = $state<RemoteSent | null>(null);
  let remoteError = $state<string | null>(null);
  let remoteBusy = $state(false);

  /** Where the saved password or secret key belongs: any other place or name has to be given it again. */
  let secretFor = $state('');
  const placeOf = (place: { kind: string; url: string; user: string }) => JSON.stringify([place.kind, bare(place.url), place.user.trim()]);
  const remoteMoved = $derived(remote.secretSet && placeOf(remote) !== secretFor);

  function shownRemote(kept: { place: RemotePlace | null; last: RemoteSent | null }) {
    remote = kept.place ? { ...kept.place, secret: '' } : { ...NO_PLACE };
    remoteKept = kept.place !== null;
    secretFor = placeOf(remote);
    remoteLast = kept.last;
  }

  $effect(() => {
    if (tab.id !== 'sources') return;
    const before: Record<string, unknown> = untrack(() => ({ ...remote }));
    get<{ place: RemotePlace | null; last: RemoteSent | null }>('/backups/remote')
      .then((kept) => {
        // What was picked or typed while the answer was on its way stays.
        const mine = Object.fromEntries(Object.entries(remote).filter(([key, value]) => value !== before[key]));
        shownRemote(kept);
        Object.assign(remote, mine);
      })
      .catch(() => {});
  });

  async function saveRemote(event: SubmitEvent) {
    event.preventDefault();
    remoteBusy = true;
    remoteError = null;
    try {
      const { kind, url, bucket, region, prefix, user, secret } = remote;
      shownRemote(await send('PUT', '/backups/remote', { kind, url, bucket, region, prefix, user, secret }));
      await loadBackups();
    } catch (e) {
      remoteError = message(e);
    }
    remoteBusy = false;
  }

  async function stopRemote() {
    remoteError = null;
    try {
      await send('DELETE', '/backups/remote');
      shownRemote({ place: null, last: null });
    } catch (e) {
      remoteError = message(e);
    }
  }

  // ---------- keys of one's own ----------

  // The action waiting for its new key.
  let listening = $state<Action | null>(null);
  const ownKeys = $derived(pref<Partial<Record<Action, string[]>>>('reader.keys', {}));
  const keysOf = (action: (typeof ACTIONS)[number]) => ownKeys[action.id] ?? action.keys;
  const shownKey = (key: string) => (key === ' ' ? 'Space' : key.length === 1 ? key.toUpperCase() : key);

  /** The next key pressed goes to the action listened for; another action that had it loses it. */
  function takeKey(event: KeyboardEvent) {
    if (!listening) return;
    event.preventDefault();
    if (event.key === 'Escape') {
      listening = null;
      return;
    }
    if (FIXED.includes(event.key) || ['Shift', 'Control', 'Alt', 'Meta'].includes(event.key)) return;
    const key = keyName(event.key);
    const next: Partial<Record<Action, string[]>> = {};
    for (const action of ACTIONS) {
      const kept = keysOf(action).filter((k) => keyName(k) !== key);
      next[action.id] = action.id === listening ? [key] : kept;
    }
    listening = null;
    save('reader.keys', next);
  }
</script>

<svelte:window onkeydown={takeKey} />

{#snippet toggle(on: boolean, label: string, press: () => void)}
  <Switch {on} {label} onflip={press} />
{/snippet}

{#snippet swatches(slot: 'light' | 'dark', label: string)}
  <div class="set stack" data-tips role="group" aria-label={label}>
    <What {label} />
    <div class="how">
      {#each names as name (name)}
        {@const colors = palette(t, name)}
        {#if banded()}
          <!-- Shown as what it is: its paper and text, the band on it, and the menu's colors. -->
          {@const made = print(colors.paper, colors.ink, t.spot, t.sections)}
          <button class="tile" aria-pressed={t[slot] === name} style:background={colors.paper} style:color={colors.ink} onclick={() => change(slotted(slot, name))}>
            <span class="word">{name}{#if t[slot] === name}<Icon name="check" size={14} stroke={4} />{/if}</span>
            <span class="strip" style:background={t.spot}></span>
            <span class="parts">{#each AREAS.slice(1) as area (area)}<span style:background={made.tabs[area]}></span>{/each}</span>
          </button>
        {:else}
        <button
          class="btn swatch"
          aria-pressed={t[slot] === name}
          style:background={colors.paper}
          style:color={colors.ink}
          style:border-color={colors.ink}
          onclick={() => change(slotted(slot, name))}
        >
          {#if t[slot] === name}<Icon name="check" size={16} stroke={4} />{/if}{name}
        </button>
        {/if}
      {/each}
    </div>
  </div>
{/snippet}

<div class="page">
  <div class="page-head">
    <h1 class="display caps">Settings</h1>
  </div>

  <div class="layout">
    <nav class="rail" aria-label="Settings groups" bind:this={rail}>
      {#each TABS as entry (entry.id)}
        <a href="#/settings/{entry.id}" aria-current={entry.id === tab.id ? 'page' : undefined}>
          <Icon name={entry.icon} size={18} />
          <span>{entry.label}</span>
          {#if entry.id === 'about' && v?.updateAvailable}<span class="tag spot">New</span>{/if}
        </a>
      {/each}
    </nav>

    <div class="pane">
      <div class="section-head">
        <h2 class="display caps">{tab.label}</h2>
      </div>

      {#if tab.id === 'appearance'}
        <section class="card">
          <CardHead title="Theme" />
          <div class="set" data-tips>
            <What label="Design" tip="Obi wraps what is new in a paper band and shelves your books. Classic is the look Mango had before." />
            <div class="how">
              <div class="seg" role="group" aria-label="Design">
                {#each DESIGNS as [value, label] (value)}
                  <button aria-pressed={t.design === value} onclick={() => change({ design: value })}>{label}</button>
                {/each}
              </div>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Mode" tip="System follows your device’s light or dark setting." />
            <div class="how">
              <div class="seg" role="group" aria-label="Mode">
                {#each FOLLOWS as [value, label] (value)}
                  <button aria-pressed={t.follow === value} onclick={() => change({ follow: value })}>{label}</button>
                {/each}
              </div>
            </div>
          </div>
          {@render swatches('light', 'Light theme')}
          {@render swatches('dark', 'Dark theme')}
          <div class="set stack" data-tips role="group" aria-label="Accent color">
            <What label="Accent color" tip={banded() ? 'Used for the band: what is new and where to go on.' : 'Used for primary buttons, badges and highlights.'} />
            <div class="how">
              {#each Object.entries(SPOTS) as [name, color] (name)}
                <button class="btn swatch" aria-pressed={t.spot.toUpperCase() === color} style:background={color} style:color="#111111" style:border-color="var(--ink)" onclick={() => change({ spot: color })}>
                  {#if t.spot.toUpperCase() === color}<Icon name="check" size={16} stroke={4} />{/if}{name}
                </button>
              {/each}
              <label class="btn picker">
                Custom
                <input type="color" value={t.spot} onchange={(e) => change({ spot: e.currentTarget.value })} />
              </label>
            </div>
          </div>
        </section>

        {#if banded()}
          <section class="card">
            <CardHead title="Preview" />
            <Preview />
          </section>
        {/if}

        <section class="card">
          <CardHead title="Custom colors" />
          <div class="set stack" data-tips role="group" aria-label="Custom colors">
            <What label="Background and text" tip="Applied to the theme currently in use." />
            <div class="how">
              <label class="btn picker">Background <input type="color" bind:value={paper} oninput={() => (agreed = false)} /></label>
              <label class="btn picker">Text <input type="color" bind:value={ink} oninput={() => (agreed = false)} /></label>
              <span class="sample" style:background={paper} style:color={ink} style:border-color={ink}>Contrast {ratio.toFixed(1)}:1</span>
              <button class="btn ink" onclick={useCustom}>
                {weak && agreed ? 'Apply anyway' : 'Apply'}
              </button>
            </div>
            {#if weak}
              <p class="warn" role="status">
                <strong>Low contrast.</strong> A ratio of at least {ENOUGH}:1 is recommended.
                {agreed ? 'Select Apply anyway to continue.' : ''}
              </p>
            {/if}
          </div>
        </section>

        <section class="card">
          <CardHead title="Effects" />
          {#if banded()}
            <div class="set" data-tips>
              <What label="Section colors" tip="Each section has its own color in the menu, and so have the books in Stats. Off, both are plain." />
              <div class="how">{@render toggle(t.sections, 'Section colors', () => change({ sections: !t.sections }))}</div>
            </div>
          {:else}
            <div class="set" data-tips>
              <What label="Shadows" tip="Solid offset shadows under covers, panels and buttons." />
              <div class="how">{@render toggle(t.shadows, 'Shadows', () => change({ shadows: !t.shadows }))}</div>
            </div>
          {/if}
          <div class="set" data-tips>
            <What label="Halftone pattern" tip="Dotted texture behind covers and empty areas." />
            <div class="how">{@render toggle(t.dots, 'Halftone pattern', () => change({ dots: !t.dots }))}</div>
          </div>
        </section>

        <section class="card">
          <CardHead title="Display" tip="These settings apply to this device only." />
          <div class="set" data-tips>
            <What label="Interface scale" tip="Scales text and controls together." />
            <div class="how">
              <div class="seg" role="group" aria-label="Interface scale">
                {#each SIZES as [value, label] (value)}
                  <button aria-pressed={d.size === value} onclick={() => setDisplay({ size: value })}>{label}</button>
                {/each}
              </div>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Cover size" tip="On phones, Small shows three covers per row and the other sizes show two." />
            <div class="how">
              <div class="seg" role="group" aria-label="Cover size">
                {#each COVERS as [value, label] (value)}
                  <button aria-pressed={d.covers === value} onclick={() => setDisplay({ covers: value })}>{label}</button>
                {/each}
              </div>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Navigation bar" tip="Automatic places it at the bottom on narrow screens." />
            <div class="how">
              <div class="seg" role="group" aria-label="Navigation bar">
                {#each MENUS as [value, label] (value)}
                  <button aria-pressed={d.tabs === value} onclick={() => setDisplay({ tabs: value })}>{label}</button>
                {/each}
              </div>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Reduce motion" tip="Turns off all animations{banded() ? '' : ' and shadows'}. Recommended for e-ink screens." />
            <div class="how">{@render toggle(d.still, 'Reduce motion', () => setDisplay({ still: !d.still }))}</div>
          </div>
          <div class="set" data-tips>
            <What label="Library pagination" tip="Splits the library into pages instead of one continuous list." />
            <div class="how">
              <select class="btn" aria-label="Library pagination" value={String(d.pages)} onchange={(e) => setDisplay({ pages: Number(e.currentTarget.value) })}>
                {#each PAGES as [value, label] (value)}<option value={String(value)}>{label}</option>{/each}
              </select>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Incognito mode" tip="Reading on this device is not recorded: no progress, history, tracker updates or automatic downloads." />
            <div class="how">{@render toggle(d.incognito, 'Incognito mode', () => setDisplay({ incognito: !d.incognito }))}</div>
          </div>
          <div class="set" data-tips>
            <What label="Install as an app" tip="On a phone or tablet, choose Add to Home Screen in the browser’s share menu. Mango then opens like an app." />
          </div>
        </section>

        <section class="card">
          <CardHead title="Import and export theme" />
          <div class="set stack" data-tips>
            <label class="swap">
              <span>Current theme</span>
              <textarea readonly rows="6" value={exported}></textarea>
            </label>
            <button class="btn" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>
          </div>
          <div class="set stack" data-tips>
            <label class="swap">
              <span>Import theme</span>
              <textarea rows="6" bind:value={pasted} oninput={() => ((agreed = false), (importError = null))} placeholder="Paste theme JSON"></textarea>
            </label>
            <button class="btn ink" disabled={!pasted.trim()} onclick={importTheme}>Import</button>
            <Notice error={importError} />
          </div>
        </section>
      {:else if tab.id === 'reader'}
        {@const name = KINDS.find((entry) => entry.id === kind)?.name.toLowerCase()}
        {@const apart = byDevice()}
        <section class="card">
          <CardHead title="Devices" />
          <div class="set" data-tips>
            <What label="Separate settings per device" tip="Keeps page fit, tap zones, scrolling and preloading separate for phones, tablets and computers. When off, all devices share the same settings." />
            <div class="how">{@render toggle(apart, 'Separate settings per device', () => save('reader.byDevice', !apart))}</div>
          </div>
          <div class="set" data-tips>
            <What label="Device type" tip="Detected from the screen. Change it if the detection is wrong." />
            <div class="how">
              <select class="btn" aria-label="Device type" value={display.value.device} onchange={(e) => ((picked = null), setDisplay({ device: e.currentTarget.value as 'auto' | Device }))}>
                <option value="auto">Automatic ({deviceName(detectDevice())})</option>
                {#each DEVICES as [value, label] (value)}<option {value}>{label}</option>{/each}
              </select>
            </div>
          </div>
          {#if apart}
            <div class="set" data-tips>
              <What label="Configure for" tip="Settings marked with a device name apply to this type of device." />
              <div class="how">
                <div class="seg" role="group" aria-label="Configure for">
                  {#each DEVICES as [value, label] (value)}
                    <button aria-pressed={forDevice === value} onclick={() => (picked = value)}>{label}{value === here ? ' (current)' : ''}</button>
                  {/each}
                </div>
              </div>
            </div>
          {/if}
        </section>
        <section class="card">
          <CardHead title="Reading profile" />
          <div class="set" data-tips>
            <What label="Series type" tip="Detected from a title’s tags and source. You can override it for a title in the reader." />
            <div class="how">
              <div class="seg" role="group" aria-label="Series type">
                {#each KINDS as entry (entry.id)}
                  <button aria-pressed={kind === entry.id} onclick={() => (kind = entry.id)}>{entry.name}</button>
                {/each}
              </div>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Restore defaults" />
            <div class="how"><Sure ask="Really reset {name}?" onsure={() => setProfile(kind, null)}>Reset {name}</Sure></div>
          </div>
        </section>
        <ReaderPrefs value={profile(kind, forDevice)} onchange={(patch) => setProfile(kind, patch, forDevice)} device={apart ? deviceName(forDevice) : undefined} />

        <section class="card">
          <CardHead title="Reading" />
          <div class="set" data-tips>
            <What label="Data saver" tip="Loads smaller pages to reduce data usage. Applies to this device only.">
              {#if saverByBrowser}<span class="by-browser">On because your browser requests reduced data usage.</span>{/if}
            </What>
            <div class="how">{@render toggle(saver, 'Data saver', () => { setSavingData((saver = !saver)); saverByBrowser = false; })}</div>
          </div>
          <div class="set" data-tips>
            <What label="Download ahead" tip="Downloads the next chapters when you open a chapter of a library title." />
            <div class="how">
              <select class="btn" aria-label="Chapters downloaded ahead" value={String(pref('reader.downloadAhead', 0))} onchange={(e) => save('reader.downloadAhead', Number(e.currentTarget.value))}>
                <option value="0">Off</option>
                {#each [1, 2, 3, 5, 10] as n (n)}<option value={String(n)}>Next {n}</option>{/each}
              </select>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Mark duplicate chapters as read" tip="Also marks the same chapter from other groups or sources as read." />
            <div class="how">{@render toggle(pref('chapters.markDuplicates', false), 'Mark duplicate chapters as read', () => flip('chapters.markDuplicates'))}</div>
          </div>
        </section>

        <section class="card">
          <CardHead title="Keyboard shortcuts" tip="Arrow keys, Space, Home, End and Escape cannot be reassigned." />
          <ul class="rows">
            {#each ACTIONS as action (action.id)}
              <li>
                <span class="main"><strong>{action.label}</strong></span>
                <span class="tools"><span class="keys">{#each keysOf(action) as key (key)}<kbd>{shownKey(key)}</kbd>{:else}<span class="muted">Not assigned</span>{/each}</span>
                <button class="btn" aria-label="{listening === action.id ? 'Press a key for' : 'Change'} {action.label}" aria-pressed={listening === action.id} onclick={() => (listening = listening === action.id ? null : action.id)}>
                  {listening === action.id ? 'Press a key…' : 'Change'}
                </button></span>
              </li>
            {/each}
          </ul>
          <div class="set" data-tips>
            <What label="Restore defaults" />
            <div class="how"><Sure ask="Really reset the shortcuts?" onsure={() => save('reader.keys', null)}>Reset shortcuts</Sure></div>
          </div>
        </section>
      {:else if tab.id === 'library'}
        <section class="card">
          <CardHead title="Categories" />
          <ul class="rows">
            {#each categories as c, index (c.id)}
              <li>
                {#if editing === c.id}
                  <form class="main rename" onsubmit={(e) => rename(e, c.id)}>
                    <label class="field"><span class="sr">New name for {c.name}</span><input bind:value={renamed} required maxlength="60" /></label>
                    <button class="btn ink">Save</button>
                    <button class="btn" type="button" onclick={() => (editing = null)}>Cancel</button>
                  </form>
                {:else}
                  <span class="main"><strong>{c.name}</strong></span>
                  <span class="tools">
                    <select
                      class="btn"
                      aria-label="Parent of {c.name}"
                      value={String(c.parent ?? 0)}
                      onchange={(e) => attempt(() => send('PUT', `/categories/${c.id}`, { parent: Number(e.currentTarget.value) }))}
                    >
                      <option value="0">Top level</option>
                      {#each categories.filter((other) => other.id !== c.id) as other (other.id)}<option value={String(other.id)}>Inside {other.name}</option>{/each}
                    </select>
                    <button class="btn icon" aria-label="Move {c.name} up" disabled={index === 0} onclick={() => move(index, -1)}><Icon name="up" /></button>
                    <button class="btn icon" aria-label="Move {c.name} down" disabled={index === categories.length - 1} onclick={() => move(index, 1)}><Icon name="down" /></button>
                    <button class="btn" onclick={() => ((editing = c.id), (renamed = c.name))}>Rename</button>
                    <Sure ask="Really remove?" label="Remove {c.name}" onsure={() => attempt(() => send('DELETE', `/categories/${c.id}`))}><Icon name="trash" size={18} />Remove</Sure>
                  </span>
                {/if}
              </li>
            {/each}
          </ul>
          {#if categoriesError}<div class="set stack"><Notice error={categoriesError} retry={loadCategories} /></div>{/if}
          <form class="set" data-tips onsubmit={add}>
            <label class="field grow"><span class="sr">Name of a new category</span><Icon name="plus" size={18} stroke={3} /><input bind:value={fresh} placeholder="New category" required maxlength="60" /></label>
            <button class="btn ink">Add category</button>
          </form>
        </section>

        <section class="card">
          <CardHead title="Library page" />
          <div class="set" data-tips>
            <What label="Continue reading" tip="Shows the title you read last at the top of the library, with a button to go on." />
            <div class="how">{@render toggle(pref('library.resume', true), 'Continue reading', () => save('library.resume', !pref('library.resume', true)))}</div>
          </div>
          {#if banded()}
            <div class="set" data-tips>
              <What label="Taller books for longer series" tip="On the shelf of spines, a book stands taller the more chapters it has. Off, all books are the same size." />
              <div class="how">{@render toggle(pref('library.tall', false), 'Taller books for longer series', () => flip('library.tall'))}</div>
            </div>
          {/if}
        </section>

        <section class="card">
          <CardHead title="Title page" />
          <div class="set" data-tips>
            <What label="Expand summaries" tip="Shows the full summary instead of the first few lines." />
            <div class="how">{@render toggle(pref('title.wholeSummary', false), 'Expand summaries', () => flip('title.wholeSummary'))}</div>
          </div>
        </section>

        <section class="card">
          <CardHead title="Library updates" />
          <div class="set" data-tips>
            <What label="Update frequency" tip="How often Mango checks for new chapters." />
            <div class="how">
              {#if plan.is?.updatesEvery && tooOften(6)}<Locked label="Minimum {plan.is.updatesEvery} h" />{/if}
              <select class="btn" aria-label="Update frequency" value={String(pref('updates.hours', 12))} onchange={(e) => save('updates.hours', Number(e.currentTarget.value))}>
                {#each CHECKS as [hours, label] (hours)}
                  <option value={String(hours)} disabled={tooOften(hours)}>{label}{tooOften(hours) ? ' (not in your plan)' : ''}</option>
                {/each}
              </select>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Skip completed titles" />
            <div class="how">{@render toggle(pref('updates.skipCompleted', false), 'Skip completed titles', () => flip('updates.skipCompleted'))}</div>
          </div>
          <div class="set" data-tips>
            <What label="Skip titles with unread chapters" />
            <div class="how">{@render toggle(pref('updates.skipUnread', false), 'Skip titles with unread chapters', () => flip('updates.skipUnread'))}</div>
          </div>
          <div class="set" data-tips>
            <What label="Skip unstarted titles" tip="Titles you have not opened a chapter of are not checked." />
            <div class="how">{@render toggle(pref('updates.skipUnstarted', false), 'Skip unstarted titles', () => flip('updates.skipUnstarted'))}</div>
          </div>
          <div class="set" data-tips>
            <What label="Smart schedule" tip="Checks each title around its expected release day, based on past chapters." />
            <div class="how">{@render toggle(pref('updates.smart', false), 'Smart schedule', () => flip('updates.smart'))}</div>
          </div>
          {#if categories.length}
            {#each [['updates.categories', 'Included categories', 'If none are selected, all categories are checked.'], ['updates.excluded', 'Excluded categories', 'Always skipped, even if included above.']] as [key, label, hint] (key)}
              <div class="set stack" data-tips role="group" aria-label={label}>
                <What {label} tip={hint} />
                <div class="how">
                  {#each categories as c (c.id)}
                    <button class="btn pill" aria-pressed={pref<number[]>(key, []).includes(c.id)} onclick={() => toggleIn(key, c.id)}>{c.name}</button>
                  {/each}
                </div>
              </div>
            {/each}
          {/if}
        </section>

        <section class="card">
          <CardHead title="Notifications" />
          <div class="set stack" data-tips>
            <What label="Notification address" tip="Notified after new chapters are found. Supports an ntfy topic, a Discord webhook or any endpoint that accepts JSON. It must be a public HTTPS address unless the server allows others." />
            <div class="how wide">
              <label class="field grow">
                <span class="sr">Notification address</span>
                <input type="url" value={pref('notify.url', '')} placeholder="https://ntfy.sh/your-topic" autocomplete="off" onchange={(e) => save('notify.url', e.currentTarget.value.trim() || null)} />
              </label>
              <select class="btn" aria-label="Address type" value={pref('notify.kind', 'ntfy')} onchange={(e) => save('notify.kind', e.currentTarget.value)}>
                <option value="ntfy">ntfy</option>
                <option value="discord">Discord</option>
                <option value="webhook">Webhook (JSON)</option>
              </select>
              <button class="btn" disabled={!pref('notify.url', '')} onclick={testNotify}>Send test</button>
            </div>
            {#if notifyNote}<p class="muted" role="status">{notifyNote}</p>{/if}
          </div>
          <div class="set stack" data-tips>
            <What label="Authentication header" tip="For addresses that require a key, such as a protected ntfy topic. Use the format “Name: value”. It is hidden after saving." />
            {#if notifyHeader}
              <div class="how">
                <span>Saved: <strong>{notifyHeader}</strong></span>
                <Sure ask="Really remove?" label="Remove the authentication header" onsure={() => saveHeader(null, '')}>Remove</Sure>
              </div>
            {:else}
              <form class="how wide" onsubmit={(e) => saveHeader(e, headerText)}>
                <label class="field grow">
                  <span class="sr">Authentication header</span>
                  <input type="password" bind:value={headerText} placeholder="Authorization: Bearer tk_..." autocomplete="off" required />
                </label>
                <button class="btn">Save</button>
              </form>
            {/if}
          </div>
          <div class="set stack" data-tips>
            <What label="Push notifications" tip="Shows notifications for new chapters on this device, even when Mango is closed.">
              {#if pushDevices > 0}<span>Active on {counted(pushDevices, 'device')}</span>{/if}
            </What>
            {#if pushUnable}
              <p class="muted">{pushUnable}</p>
            {:else}
              <div class="how">
                {@render toggle(pushOn, 'Push notifications', flipPush)}
                <button class="btn" disabled={!pushDevices || pushBusy} onclick={testPush}>Send test</button>
              </div>
            {/if}
            {#if pushNote}<p class="muted" role="status">{pushNote}</p>{/if}
          </div>
          <div class="set" data-tips>
            <What label="Problem alerts" tip="Alerts you once when a source fails for 3 days, a backup fails or the disk is full. Sent to the address and devices above." />
            <div class="how">{@render toggle(pref('notify.problems', false), 'Problem alerts', () => flip('notify.problems'))}</div>
          </div>
        </section>
      {:else if tab.id === 'downloads'}
        <section class="card">
          <CardHead title="Downloads" />
          <div class="set" data-tips>
            <What label="File format" tip="Applies to new downloads only." />
            <div class="how">
              <select class="btn" aria-label="File format" value={pref('downloads.format', 'cbz')} onchange={(e) => save('downloads.format', e.currentTarget.value)}>
                <option value="cbz">CBZ</option>
                <option value="folder">Image folder</option>
              </select>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Delete after reading" />
            <div class="how">{@render toggle(pref('downloads.deleteAfterReading', false), 'Delete after reading', () => flip('downloads.deleteAfterReading'))}</div>
          </div>
          <div class="set" data-tips>
            <What label="Parallel page downloads" tip="Use fewer for sources that limit requests, more for fast ones." />
            <div class="how">
              <select class="btn" aria-label="Parallel page downloads" value={String(pref('downloads.pagesAtOnce', 2))} onchange={(e) => save('downloads.pagesAtOnce', Number(e.currentTarget.value))}>
                {#each [1, 2, 3, 4, 6] as n (n)}<option value={String(n)}>{n}</option>{/each}
              </select>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Download queue" />
            <div class="how"><a class="btn" href="#/downloads"><Icon name="download" size={18} />Open queue</a></div>
          </div>
          <div class="set" data-tips>
            <What label="Export downloads" tip="Saves all downloaded chapters as one .zip, organized by title. Works with the local folder of Mango and other Mihon-compatible apps.">
              <span>{files?.chapters ? `${counted(files.chapters, 'chapter')} from ${counted(files.titles, 'title')}, ${sized(files.bytes)}` : files ? 'No downloads yet' : ''}</span>
            </What>
            <div class="how">
              {#if files?.chapters}
                <a class="btn" href="api/export/files" download><Icon name="upload" size={18} />Export</a>
              {:else}
                <button class="btn" disabled><Icon name="upload" size={18} />Export</button>
              {/if}
            </div>
          </div>
        </section>

        <section class="card">
          <CardHead title="Storage" />
          <div class="set" data-tips>
            <What label="Page cache" tip={`Pages kept from online reading. They are downloaded again when needed.${session.account ? ' Not counted toward your storage.' : ''}`}>
              <span>{cachedBytes ? sized(cachedBytes) : 'Empty'}</span>
            </What>
            <div class="how">
              <button class="btn" disabled={!cachedBytes} onclick={clearCache}><Icon name="refresh" size={18} />Clear cache</button>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Read chapters" tip="Deletes only the files. The chapters stay in your library, marked as read.">
              <span>{readFiles?.chapters ? `${counted(readFiles.chapters, 'downloaded chapter')}, ${sized(readFiles.bytes)}` : 'None'}</span>
            </What>
            <div class="how">
              <Sure ask="Really delete?" label="Delete the files of read chapters" disabled={!readFiles?.chapters} onsure={clearRead}><Icon name="trash" size={18} />Delete files</Sure>
            </div>
          </div>
          <div class="set" data-tips>
            <What label="Removed titles" tip="Downloads of titles that are no longer in your library. Reading progress is kept.">
              <span>{orphans.length ? orphans.map((o) => `${o.title} (${counted(o.chapters, 'chapter')}, ${sized(o.bytes)})`).join(', ') : 'None'}</span>
            </What>
            <div class="how">
              <Sure ask="Really delete?" label="Delete the files of removed titles" disabled={!orphans.length} onsure={clearOrphans}><Icon name="trash" size={18} />Delete files</Sure>
            </div>
          </div>
        </section>
      {:else if tab.id === 'sources'}
        <section class="card">
          <CardHead title="Sources" />
          {#if localDir}
            <div class="set stack" data-tips>
              <What label="Local folder" tip="Use one folder per title. Each chapter is a .cbz, .cbr, .zip, .rar, .epub or .pdf file, or a folder of images. Titles appear under Browse, in Local." />
              <code>{localDir}</code>
            </div>
          {/if}
          <div class="set" data-tips>
            {#if session.limited}
              <What label="Extensions and repositories"><span>Managed by an admin</span></What>
            {:else}
              <What label="Extensions and repositories" />
              <div class="how"><a class="btn" href="#/extensions"><Icon name="puzzle" size={18} />Manage extensions</a></div>
            {/if}
          </div>
        </section>

        {#if session.admin}
          <section class="card">
            <CardHead title="Cloudflare" />
            <form class="set" data-tips onsubmit={saveSolver}>
              <What label="FlareSolverr address" tip="Used to pass Cloudflare checks on protected sources. Any compatible service works. Leave empty to disable; checks can then be completed manually in the web view on the source’s page." />
              <label class="field grow">
                <span class="sr">FlareSolverr address</span>
                <input type="url" bind:value={solver.url} placeholder="http://localhost:8191" autocomplete="off" />
              </label>
              <label class="field seconds">
                <span class="sr">Timeout in seconds</span>
                <input type="number" bind:value={solver.timeoutSecs} min="5" max="300" title="Timeout in seconds" />
              </label>
              <button class="btn ink">Save</button>
            </form>
            {#if solverError || solverSaved}
              <div class="set stack" data-tips>
                <Notice error={solverError} />
                {#if solverSaved}<p class="muted" role="status">Saved</p>{/if}
              </div>
            {/if}
          </section>
        {/if}

        {#if lacks('proxy')}
          <section class="card">
            <CardHead title="Proxy" />
            <div class="set" data-tips>
              <What label="Proxy" tip="Lets sources reach sites that block this server’s address." />
              <div class="how"><Locked /></div>
            </div>
          </section>
        {:else if proxyOpen}
          <section class="card">
            <CardHead title="Proxy" />
            <form class="whole" onsubmit={saveProxy}>
              <div class="set" data-tips>
                <What label="Proxy address" tip="HTTP or SOCKS5 proxy for sources that block this server’s address. Leave empty to disable." />
                <label class="field grow">
                  <span class="sr">Proxy address</span>
                  <input type="text" bind:value={proxy.url} placeholder="http://proxy:8888 or socks5://proxy:1080" autocomplete="off" spellcheck="false" />
                </label>
              </div>
              <div class="set" data-tips>
                <What label="Sites" tip="Only these domains and their subdomains use the proxy. Leave empty to include all sites." />
                <label class="field grow">
                  <span class="sr">Sites</span>
                  <input type="text" bind:value={proxy.sites} placeholder="example.org, example.net" autocomplete="off" spellcheck="false" />
                </label>
                {#if !signsIn}<button class="btn ink">Save</button>{/if}
              </div>
              {#if signsIn}
                <div class="set" data-tips>
                  <What label="Credentials" tip="Only if the SOCKS5 proxy requires authentication." />
                  <label class="field grow">
                    <span class="sr">Proxy user name</span>
                    <input type="text" bind:value={proxy.username} placeholder="User name" autocomplete="off" spellcheck="false" />
                  </label>
                  <label class="field grow">
                    <span class="sr">Proxy password</span>
                    <input
                      type="password"
                      bind:value={proxy.password}
                      placeholder={proxyMoved && proxy.username.trim() ? 'Enter the password again' : proxy.hasPassword && !proxyMoved ? 'Saved' : 'Password'}
                      required={proxyMoved && !!proxy.username.trim()}
                      autocomplete="new-password"
                    />
                  </label>
                  <button class="btn ink">Save</button>
                </div>
              {/if}
            </form>
            {#if proxyError || proxySaved}
              <div class="set stack" data-tips>
                <Notice error={proxyError} />
                {#if proxySaved}<p class="muted" role="status">Saved</p>{/if}
              </div>
            {/if}
          </section>
        {/if}

        <section class="card">
          <CardHead title="Reading apps" />
          {#if lacks('opds')}
            <div class="set" data-tips>
              <What label="OPDS catalog" tip="Lets OPDS-compatible apps browse and download your library." />
              <div class="how"><Locked /></div>
            </div>
          {:else}
            <div class="set stack" data-tips>
              <What label="OPDS catalog" tip={`Lets OPDS-compatible apps browse and download your library.${session.login ? ' Sign in with your user name and an app password.' : ''}`} />
              <code>{home}opds</code>
            </div>
            {#if session.login}
              <div class="set stack" data-tips>
                <What label="KOReader progress sync" tip="In KOReader, open Progress sync, choose Custom sync server and enter this address. Sign in with your user name and an app password." />
                <code>{home}opds/kosync</code>
              </div>
            {/if}
            <div class="set" data-tips>
              <What label="Track progress from reading apps" tip="Updates progress as pages are opened. Apps that preload pages may mark chapters as read early." />
              <div class="how">{@render toggle(pref('opds.progress', true), 'Track progress from reading apps', () => save('opds.progress', !pref('opds.progress', true)))}</div>
            </div>
          {/if}
        </section>

        <section class="card">
          <CardHead title="Backups" />
          <div class="set" data-tips>
            <What label="Import backup" tip="Restores a library, categories and reading progress from a Mihon-compatible backup file." />
            <div class="how"><a class="btn" href="#/import"><Icon name="download" size={18} />Choose file</a></div>
          </div>
          <div class="set" data-tips>
            <What label="Export backup" tip="Creates a .tachibk file with your library, categories, progress, history and tracker links. Mihon-compatible apps can read it." />
            <div class="how"><a class="btn" href="api/export" download><Icon name="upload" size={18} />Download</a></div>
          </div>
          <div class="set" data-tips>
            <What label="Automatic backups" tip="Stored on this server. The oldest are deleted once the limit is reached. No backup is made if nothing has changed.">
              {#if backupFailed}<span role="status" class="bad">Last backup failed {ago(backupFailed.at)}: {backupFailed.error}{pref('backup.hours', 0) ? ' Retrying automatically.' : ''}</span>{/if}
              {#if backupNote}<span role="status">{backupNote}</span>{/if}
            </What>
            <div class="how">
              <select class="btn" aria-label="Backup frequency" value={String(pref('backup.hours', 0))} onchange={(e) => save('backup.hours', Number(e.currentTarget.value))}>
                <option value="0">Off</option>
                <option value="24">Daily</option>
                <option value="72">Every 3 days</option>
                <option value="168">Weekly</option>
              </select>
              <select class="btn" aria-label="Backups to keep" value={String(pref('backup.keep', 3))} onchange={(e) => save('backup.keep', Number(e.currentTarget.value))}>
                {#each [1, 3, 7, 14, 30] as n (n)}<option value={String(n)}>Keep {n}</option>{/each}
              </select>
              <button class="btn" disabled={backingUp} onclick={backUpNow}>{backingUp ? 'Backing up…' : 'Back up now'}</button>
            </div>
          </div>
          {#if backups.length}
            <ul class="rows">
              {#each backups as backup (backup.name)}
                <li>
                  <span class="main"><strong>{new Date(backup.madeAt * 1000).toLocaleString()}</strong><span>{sized(backup.bytes)}</span></span>
                  <span class="tools">
                    <a class="btn" href="api/backups/{backup.name}" download><Icon name="download" size={18} />Download</a>
                    <Sure icon ask="Really delete?" label="Delete the backup of {new Date(backup.madeAt * 1000).toLocaleString()}" onsure={() => removeBackup(backup.name)}><Icon name="trash" /></Sure>
                  </span>
                </li>
              {/each}
            </ul>
          {/if}
        </section>
        <section class="card">
          <CardHead title="Remote backups" />
          <div class="set" data-tips>
            <What label="Destination" tip="Copies each new backup to a WebDAV folder, such as Nextcloud or a NAS, or to S3-compatible storage. Backups deleted here are also deleted there.">
              {#if remoteKept && remoteLast}
                <span role="status" class:bad={!remoteLast.ok}>
                  {remoteLast.ok ? `Last copied ${new Date(remoteLast.at * 1000).toLocaleString()}` : `Last copy failed: ${remoteLast.error ?? 'no response'}`}
                </span>
              {:else if remoteKept}
                <span role="status">Saved. The next backup will be copied.</span>
              {/if}
            </What>
            <div class="how">
              <select class="btn" aria-label="Backup destination" bind:value={remote.kind}>
                <option value="">None</option>
                <option value="webdav">WebDAV</option>
                <option value="s3">S3-compatible storage</option>
              </select>
            </div>
          </div>
          {#if remote.kind}
            <form class="whole" onsubmit={saveRemote}>
              <div class="set" data-tips>
                <What label={remote.kind === 'webdav' ? 'Folder' : 'Bucket'} tip={remote.kind === 'webdav' ? 'Created automatically if it does not exist.' : 'If your provider has no region, use us-east-1 or auto. The folder is optional.'} />
                <label class="field grow">
                  <span class="sr">{remote.kind === 'webdav' ? 'Folder URL' : 'Endpoint URL'}</span>
                  <input type="url" bind:value={remote.url} placeholder={remote.kind === 'webdav' ? 'https://cloud.example.org/remote.php/dav/files/me/Mango' : 'https://s3.example.org'} autocomplete="off" spellcheck="false" required />
                </label>
                {#if remote.kind === 's3'}
                  <label class="field grow">
                    <span class="sr">Bucket name</span>
                    <input type="text" bind:value={remote.bucket} placeholder="Bucket" autocomplete="off" spellcheck="false" required />
                  </label>
                  <label class="field">
                    <span class="sr">Bucket region</span>
                    <input type="text" bind:value={remote.region} placeholder="Region" autocomplete="off" spellcheck="false" />
                  </label>
                  <label class="field">
                    <span class="sr">Bucket folder</span>
                    <input type="text" bind:value={remote.prefix} placeholder="Folder (optional)" autocomplete="off" spellcheck="false" />
                  </label>
                {/if}
              </div>
              <div class="set" data-tips>
                <What label="Credentials" tip={`${remote.kind === 'webdav' ? 'Use an app password if your provider supports it.' : 'Use an access key with write permission to the bucket.'} Saving tests the connection with a temporary file.`} />
                <label class="field grow">
                  <span class="sr">{remote.kind === 'webdav' ? 'User name' : 'Access key'}</span>
                  <input type="text" bind:value={remote.user} placeholder={remote.kind === 'webdav' ? 'User name' : 'Access key'} autocomplete="off" spellcheck="false" />
                </label>
                <label class="field grow">
                  <span class="sr">{remote.kind === 'webdav' ? 'Password' : 'Secret key'}</span>
                  <input
                    type="password"
                    bind:value={remote.secret}
                    placeholder={remoteMoved && remote.user.trim()
                      ? `Enter the ${remote.kind === 'webdav' ? 'password' : 'secret key'} again`
                      : remote.secretSet && !remoteMoved
                        ? 'Saved'
                        : remote.kind === 'webdav'
                          ? 'Password'
                          : 'Secret key'}
                    required={remoteMoved && !!remote.user.trim()}
                    autocomplete="new-password"
                  />
                </label>
                <button class="btn ink" disabled={remoteBusy}>{remoteBusy ? 'Checking…' : 'Save'}</button>
              </div>
            </form>
          {/if}
          {#if remoteKept && !remote.kind}
            <div class="set" data-tips>
              <What label="Still copying to the previous destination" />
              <div class="how"><Sure ask="Really disable?" label="Disable remote backups" onsure={stopRemote}>Disable</Sure></div>
            </div>
          {:else if remoteKept}
            <div class="set" data-tips>
              <What label="Disable remote backups" tip="Existing copies are not deleted." />
              <div class="how"><Sure ask="Really disable?" label="Disable remote backups" onsure={stopRemote}>Disable</Sure></div>
            </div>
          {/if}
          {#if remoteError}
            <div class="set stack" data-tips><Notice error={remoteError} /></div>
          {/if}
        </section>
      {:else if tab.id === 'trackers'}
        {#if lacks('trackers')}
          <section class="card">
            <CardHead title="Your plan" />
            <div class="set" data-tips>
              <What label="Trackers are not included in your plan" tip="You can still sign out of connected trackers." />
              <div class="how"><Locked /></div>
            </div>
          </section>
        {/if}
        <section class="card">
          <CardHead title="Sync" />
          <div class="set" data-tips>
            <What label="Import progress from trackers" tip="After each library update, marks chapters as read if a tracker is ahead of Mango." />
            <div class="how">{@render toggle(pref('trackers.pull', false), 'Import progress from trackers', () => flip('trackers.pull'))}</div>
          </div>
        </section>
        <Notice error={trackersError} retry={loadTrackers} />
        {#each trackers as t (t.id)}
          <section class="card">
            <CardHead title={t.name} />
            {#if t.signedIn}
              <div class="set" data-tips>
                <What label={t.userName ? `Signed in as ${t.userName}` : 'Signed in'} tip={`Link titles from their own page, or the whole library at once. Reading then updates ${t.name}.`} />
                <div class="how">
                  {#if !lacks('trackers')}<a class="btn" href="#/link/{t.id}"><Icon name="link" size={18} />Link library</a>{/if}
                  <button class="btn" disabled={working === t.id} onclick={() => tracking(t, () => send('DELETE', `/trackers/${t.id}/login`))}>Sign out</button>
                </div>
              </div>
            {:else if lacks('trackers')}
              <div class="set" data-tips>
                <What label="Not signed in" />
                <div class="how"><Locked /></div>
              </div>
            {:else if t.login === 'password'}
              <form class="set" data-tips onsubmit={(e) => signIn(e, t)}>
                <label class="field grow">
                  <span class="sr">{t.name} user name</span>
                  <input bind:value={typed[t.id].name} placeholder={t.name === 'Kitsu' ? 'Email' : 'User name'} autocomplete="off" required />
                </label>
                <label class="field grow">
                  <span class="sr">{t.name} password</span>
                  <input type="password" bind:value={typed[t.id].secret} placeholder="Password" autocomplete="off" required />
                </label>
                <button class="btn ink" disabled={working === t.id}>Sign in</button>
              </form>
              <div class="set stack" data-tips><p class="muted">Your password is sent to {t.name} once and is not stored.</p></div>
            {:else if t.login === 'token'}
              <div class="set stack" data-tips>
                <What label="1. Create an API client"><span>In {t.name}, open Settings › Developer, create a client with this redirect URL and enter its ID.</span></What>
                <code>{ANILIST_PIN}</code>
                <div class="how">
                  <label class="field">
                    <span class="sr">Client ID</span>
                    <input value={clientOf(t)} inputmode="numeric" placeholder="Client ID" autocomplete="off" onchange={(e) => setClient(t, e.currentTarget.value)} />
                  </label>
                  {#if clientOf(t)}
                    <a class="btn" href="https://anilist.co/api/v2/oauth/authorize?client_id={encodeURIComponent(clientOf(t))}&response_type=token" target="_blank" rel="noreferrer">
                      <Icon name="globe" size={18} />Get a token
                    </a>
                  {/if}
                </div>
              </div>
              <form class="set" data-tips onsubmit={(e) => signIn(e, t)}>
                <label class="field grow">
                  <span class="sr">{t.name} token</span>
                  <input bind:value={typed[t.id].secret} placeholder="2. Paste the token from {t.name}" autocomplete="off" required />
                </label>
                <button class="btn ink" disabled={working === t.id}>Sign in</button>
              </form>
            {:else}
              <div class="set stack" data-tips>
                <What label="1. Create an API client"><span>In {t.name}, open Account Settings › API, create a client of type “other” with this redirect URL and enter its ID.</span></What>
                <code>{home}</code>
                <div class="how">
                  <label class="field">
                    <span class="sr">Client ID</span>
                    <input value={clientOf(t)} placeholder="Client ID" autocomplete="off" onchange={(e) => setClient(t, e.currentTarget.value)} />
                  </label>
                  <button class="btn ink" disabled={!clientOf(t) || working === t.id} onclick={() => leaveFor(t)}><Icon name="globe" size={18} />2. Sign in to {t.name}</button>
                </div>
              </div>
              <form class="set" data-tips onsubmit={(e) => finish(e, t)}>
                <What label="Not redirected back?" tip={`After signing in to ${t.name}, copy the address from the browser’s address bar and paste it here.`} />
                <label class="field grow">
                  <span class="sr">Redirect address</span>
                  <input bind:value={typed[t.id].secret} placeholder="https://…?code=…" autocomplete="off" required />
                </label>
                <button class="btn" disabled={working === t.id}>Finish</button>
              </form>
            {/if}
          </section>
        {/each}
      {:else if tab.id === 'account'}
        {#if session.account}
          <section class="card">
            <CardHead title="Plan and billing" />
            <div class="set" data-tips>
              <What label={plan.is ? `${plan.is.name} plan` : 'Your account'} />
              <div class="how"><a class="btn spot" href={session.account}>Manage account</a></div>
            </div>
            {#if plan.is?.storage}
              <div class="set stack" data-tips>
                <What label="Storage" tip="Includes downloads and imports. Cached pages are not counted.">
                  {#if plan.is.full}<span class="bad">Storage is full. New downloads are paused.</span>{/if}
                </What>
                <Storage storage={plan.is.storage} full={plan.is.full} />
                {#if plan.is.full}
                  <div class="how">
                    <a class="btn ink" href={session.account}><Icon name="up" size={18} stroke={3} />Upgrade storage</a>
                    <a class="btn" href="#/settings/downloads"><Icon name="trash" size={18} />Free up space</a>
                  </div>
                {/if}
              </div>
            {/if}
            {#if leftOut.length}
              <div class="set" data-tips>
                <What label="Not included in your plan"><span>{leftOut.join(', ')}</span></What>
                <div class="how"><Locked label="Compare plans" /></div>
              </div>
            {/if}
          </section>
        {/if}
        {#if session.login}
          <section class="card">
            <CardHead title="Password" />
            <form class="set" data-tips onsubmit={changePassword}>
              <input class="sr" type="text" name="username" autocomplete="username" value={session.name ?? 'mango'} tabindex="-1" aria-hidden="true" readonly />
              {#if session.password}
                <label class="field grow">
                  <span class="sr">Current password</span>
                  <input type="password" bind:value={current} placeholder="Current password" autocomplete="current-password" required />
                </label>
              {/if}
              <label class="field grow">
                <span class="sr">New password</span>
                <input type="password" bind:value={renewed} placeholder="New password (8+ characters)" autocomplete="new-password" minlength="8" required />
              </label>
              <button class="btn ink">{session.password ? 'Change password' : 'Set password'}</button>
            </form>
            {#if accountError || changed}
              <div class="set stack" data-tips>
                <Notice error={accountError} />
                {#if changed}<p class="muted" role="status">Password changed. All other browsers were signed out.</p>{/if}
              </div>
            {/if}
          </section>

          <WaysIn />

          <!-- It goes with the password: without one there is nothing for a code to follow. -->
          {#if session.password}
            <section class="card">
              <CardHead title="Two-factor authentication (2FA)" />
              {#if twoStep?.on}
                <div class="set stack" data-tips>
                  <What label="Enabled" tip="Signing in requires your password and a code from your authenticator app. Reading apps use an app password instead.">
                    <span>{counted(twoStep.codesLeft, 'recovery code')} left</span>
                  </What>
                </div>
                <form class="set" data-tips onsubmit={newRecovery}>
                  <input class="sr" type="text" name="username" autocomplete="username" value={session.name ?? 'mango'} tabindex="-1" aria-hidden="true" readonly />
                  <label class="field grow">
                    <span class="sr">Your password</span>
                    <input type="password" bind:value={twoStepPassword} placeholder="Password" autocomplete="current-password" required />
                  </label>
                  <button class="btn">New recovery codes</button>
                  <button class="btn" type="button" onclick={leaveTwoStep}>Turn off</button>
                </form>
              {:else if enrollment}
                <div class="set stack" data-tips>
                  <What label="Add Mango to your authenticator app"><span>Scan the QR code, open the link on your phone or enter the key manually. Then enter the 6-digit code.</span></What>
                  <!-- The picture is drawn here from Mango's own link, never from what a page sent. -->
                  <div class="qr">{@html enrollment.picture}</div>
                  <a href={enrollment.uri}>Open in authenticator app</a>
                  <Secret values={[enrollment.secret]} label="Setup key" />
                </div>
                <form class="set" data-tips onsubmit={confirmTwoStep}>
                  <label class="field grow">
                    <span class="sr">Authentication code</span>
                    <input type="text" bind:value={twoStepCode} placeholder="6-digit code" inputmode="numeric" autocomplete="one-time-code" required />
                  </label>
                  <button class="btn ink">Turn on</button>
                  <button class="btn" type="button" onclick={() => (enrollment = null)}>Cancel</button>
                </form>
              {:else}
                <div class="set" data-tips>
                  <What label="Disabled" tip="Requires a code from an authenticator app in addition to your password." />
                  <div class="how"><button class="btn" disabled={!twoStep} onclick={startTwoStep}>Set up</button></div>
                </div>
              {/if}
              {#if recovery.length}
                <div class="set stack" data-tips>
                  <What label="Recovery codes"><span>Each code works once if you lose your phone. Store them safely. They are shown only now.</span></What>
                  <Secret
                    values={recovery}
                    label="Recovery codes"
                    file="mango-recovery-codes.txt"
                    heading="Mango recovery codes for {session.name ?? 'your account'}. Each one signs in once, in place of a code from the authenticator app."
                  />
                </div>
              {/if}
              {#if twoStepError}<div class="set stack" data-tips><Notice error={twoStepError} /></div>{/if}
            </section>
          {/if}

          <section class="card">
            <CardHead title="Signed-in devices" />
            {#if devices.length}
              <ul class="rows">
                {#each devices as device (device.id)}
                  <li>
                    <span class="main">
                      <strong>{browserName(device.agent)}{device.this ? ' · current' : ''}</strong>
                      <span>Signed in {ago(device.createdAt)} · last used {ago(device.seenAt)}</span>
                    </span>
                    {#if !device.this}
                      <span class="tools"><button class="btn" onclick={() => withDevices(() => send('DELETE', `/auth/devices/${device.id}`))}>Sign out</button></span>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
            {#if devicesError}<div class="set stack" data-tips><Notice error={devicesError} /></div>{/if}
          </section>

          <section class="card">
            <CardHead title="App passwords" tip="Reading apps sign in with one of these instead of your password. Revoking one signs out only that app. API tokens are for scripts and have full access to your account unless made read only." />
            {#if madeApp?.password}
              <div class="set stack" data-tips>
                <What label={`${madeApp.api ? 'Token' : 'Password'} for ${madeApp.name}`}><span>Copy it now. It is shown only once.{madeApp.api ? ' Send it as Authorization: Bearer with each request.' : ''}</span></What>
                <Secret values={[madeApp.password]} label="{madeApp.api ? 'Token' : 'Password'} for {madeApp.name}" />
              </div>
            {/if}
            {#if apps.length}
              <ul class="rows">
                {#each apps as app (app.id)}
                  <li>
                    <span class="main"><strong>{app.name}{app.readOnly ? ' · API token, read only' : app.api ? ' · API token' : ''}</strong><span>Created {ago(app.createdAt)} · {app.usedAt ? `last used ${ago(app.usedAt)}` : 'never used'}</span></span>
                    <span class="tools"><Sure ask="Really revoke?" label="Revoke {app.name}" onsure={() => removeApp(app.id)}>Revoke</Sure></span>
                  </li>
                {/each}
              </ul>
            {/if}
            <form class="set" data-tips onsubmit={addApp}>
              <label class="field grow">
                <span class="sr">Name</span>
                <input type="text" bind:value={appName} placeholder="Name (e.g. KOReader)" autocomplete="off" maxlength="80" required />
              </label>
              <button class="btn" type="button" aria-pressed={appApi} onclick={() => (appApi = !appApi)}>
                {#if appApi}<Icon name="check" size={18} stroke={3} />{/if}For scripts (API)
              </button>
              {#if appApi}
                <button class="btn" type="button" aria-pressed={appReads} onclick={() => (appReads = !appReads)}>
                  {#if appReads}<Icon name="check" size={18} stroke={3} />{/if}Read only
                </button>
              {/if}
              <button class="btn ink">{appApi ? 'Create token' : 'Create password'}</button>
            </form>
            {#if appsError}<div class="set stack" data-tips><Notice error={appsError} /></div>{/if}
          </section>

          <section class="card">
            <CardHead title="Current session" />
            <div class="set" data-tips>
              <What label={`Signed in as ${session.name}`} />
              <div class="how"><button class="btn" onclick={() => signOut().catch(fail)}>Sign out</button></div>
            </div>
          </section>

          {#if session.admin}
            <section class="card">
              <CardHead title="Accounts" tip="Each account has its own library, extensions, progress, downloads and settings. Admins can manage accounts." />
              {#each users as user (user.id)}
                <div class="set" data-tips>
                  <What label={user.name}>
                    <span>{user.admin ? 'Admin' : 'Reader'}{user.name === session.name ? ' · you' : ''}{user.twoStep ? ' · 2FA' : ''}{user.passkeys ? ' · passkey' : ''} · added {ago(user.createdAt)}</span>
                  </What>
                  {#if rekeyed === user.id}
                    <form class="how" onsubmit={(event) => setKey(event, user.id)}>
                      <label class="field grow">
                        <span class="sr">New password for {user.name}</span>
                        <input type="password" bind:value={rekey} placeholder="New password" autocomplete="new-password" minlength="8" required />
                      </label>
                      <button class="btn ink">Save</button>
                      <button class="btn" type="button" onclick={() => (rekeyed = null)}>Cancel</button>
                    </form>
                  {:else if user.name !== session.name}
                    <div class="how">
                      <button class="btn" onclick={() => ((rekeyed = user.id), (rekey = ''))}>Reset password</button>
                      {#if user.twoStep}
                        <!-- For a holder who lost both the phone and the recovery codes. -->
                        <Sure ask="Really turn off 2FA?" label="Turn off 2FA for {user.name}" onsure={() => withUsers(() => send('PUT', `/users/${user.id}`, { twoStep: false }))}>Turn off 2FA</Sure>
                      {/if}
                      {#if !user.admin}
                        <button class="btn" aria-expanded={limiting === user.id} onclick={() => (limiting = limiting === user.id ? null : user.id)}>Limits</button>
                      {/if}
                      {#if user.id !== 1}
                        <Sure
                          ask={user.admin ? 'Really make reader?' : 'Really make admin?'}
                          label="{user.admin ? 'Make reader' : 'Make admin'}: {user.name}"
                          onsure={() => withUsers(() => send('PUT', `/users/${user.id}`, { admin: !user.admin }))}
                        >
                          {user.admin ? 'Make reader' : 'Make admin'}
                        </Sure>
                        <Sure ask="Really delete the account and its library?" label="Delete {user.name}" onsure={() => withUsers(() => send('DELETE', `/users/${user.id}`))}>Delete</Sure>
                      {/if}
                    </div>
                  {/if}
                </div>
                {#if limiting === user.id && !user.admin}<AccountLimits id={user.id} name={user.name} close={() => (limiting = null)} />{/if}
              {/each}
              <form class="set" data-tips onsubmit={addUser}>
                <label class="field grow">
                  <span class="sr">Name</span>
                  <input type="text" bind:value={newcomer.name} placeholder="Name" autocomplete="off" maxlength="32" required />
                </label>
                <label class="field grow">
                  <span class="sr">Password</span>
                  <input
                    type="password"
                    bind:value={newcomer.password}
                    placeholder="Password (8+ characters)"
                    autocomplete="new-password"
                    minlength="8"
                    required
                  />
                </label>
                <span class="check"><span aria-hidden="true">Admin</span><Switch on={newcomer.admin} label="Admin" onflip={(on) => (newcomer.admin = on)} /></span>
                <button class="btn ink">Add account</button>
              </form>
              {#if usersError}
                <div class="set stack" data-tips><Notice error={usersError} /></div>
              {/if}
            </section>

            {#if session.signup}
              <section class="card">
                <CardHead title="Invitations" tip="Each invitation creates one reader account on the main page and expires after a week." />
                {#if made?.code}
                  <div class="set stack" data-tips>
                    <What label="Send this link. It is shown only once."><span>Or enter this code manually: {made.code}</span></What>
                    <div class="how wide">
                      <label class="field grow">
                        <span class="sr">Invitation link</span>
                        <input type="text" value={inviteLink} readonly onfocus={(event) => event.currentTarget.select()} />
                      </label>
                      <button class="btn ink" onclick={copyInvite}>{linkCopied ? 'Copied' : 'Copy link'}</button>
                    </div>
                  </div>
                {/if}
                {#each invites as invite (invite.id)}
                  <div class="set" data-tips>
                    <What label={invite.note || 'No note'}>
                      <span>{inviteState(invite)}</span>
                    </What>
                    <div class="how">
                      {#if invite.usedAt}
                        <button class="btn" onclick={() => removeInvite(invite.id)}>Remove</button>
                      {:else}
                        <Sure ask="Really revoke?" onsure={() => removeInvite(invite.id)}>Revoke</Sure>
                      {/if}
                    </div>
                  </div>
                {/each}
                <form class="set" data-tips onsubmit={addInvite}>
                  <label class="field grow">
                    <span class="sr">Note</span>
                    <input type="text" bind:value={invitee} placeholder="Note (visible to admins only)" autocomplete="off" maxlength="80" />
                  </label>
                  <button class="btn ink">Create invitation</button>
                </form>
                {#if invitesError}
                  <div class="set stack" data-tips><Notice error={invitesError} /></div>
                {/if}
              </section>
            {/if}
          {/if}
        {:else}
          <p class="warn"><strong>Sign-in is disabled.</strong> Anyone who can reach this address can use Mango. Remove <code>MANGO_LOGIN=off</code> to require a password.</p>
        {/if}
      {:else if v}
        <section class="card">
          <CardHead title="Tour" />
          <div class="set" data-tips>
            <What label="Guided tour" tip="Shows the introduction again, and the tap zones when you next open a chapter." />
            <div class="how"><button class="btn" onclick={againTour}>Start tour</button></div>
          </div>
        </section>

        <section class="card">
          <CardHead title="Version" />
          <div class="set" data-tips>
            <What label={`Mango ${v.current}`} tip={v.checkHours ? `Checks for updates every ${v.checkHours} hours.` : 'Automatic update checks are off.'}>
              <span>{[v.commit, v.platform, v.docker ? 'Docker' : ''].filter(Boolean).join(' · ')}</span>
            </What>
            <div class="how">
              <button class="btn" disabled={checking || !v.canCheck} onclick={check}><Icon name="refresh" size={18} />{checking ? 'Checking…' : 'Check for updates'}</button>
            </div>
          </div>
          <div class="set stack" data-tips>
            {#if v.updateAvailable && v.latest}
              <div class="warn" role="status">
                <p><strong>Mango {v.latest.version} is available.</strong></p>
                {#if v.docker}
                  <p>Pull the new image and restart the container: <code>docker compose pull && docker compose up -d</code></p>
                {:else if v.latest.download}
                  <p>Stop Mango, extract the download over the existing files and start it again. Your data is kept.</p>
                  <p><a class="btn spot" href={v.latest.download.url} rel="noreferrer"><Icon name="download" size={18} />{v.latest.download.name}</a></p>
                {:else}
                  <p>No download is available for {v.platform}. <a href={v.latest.url} target="_blank" rel="noreferrer">Open the release</a>.</p>
                {/if}
              </div>
            {:else if v.checkedAt && !v.error}
              <p class="muted" role="status">Up to date. Checked {ago(v.checkedAt)}.</p>
            {/if}
            {#if v.error}<p class="muted" role="status">{v.error}</p>{/if}
            {#if !v.canCheck}
              <p class="muted">Update checks are not available in this build. Set <code>MANGO_RELEASES_REPO</code> to <code>owner/name</code> to enable them.</p>
            {/if}
            <Notice error={versionError} />
            {#if oldJava && session.admin}
              <div class="warn" role="status">
                <p><strong>Java needs an update.</strong></p>
                <p>{oldJava} Extensions run on it. Restart Mango afterward.</p>
              </div>
            {/if}
          </div>
        </section>

        {#if v.releases.length}
          {@const shown = worthShowing(v.releases, v.current)}
          <section class="card">
            <CardHead title="What’s new" />
            <ul class="rows releases">
              {#each shown as release, i (release.version)}
                {@const text = changes(release.notes)}
                <li>
                  <span class="main">
                    <strong>{release.name}</strong>
                    <span>{[day(release.publishedAt), release.prerelease ? 'pre-release' : '', release.version === v.current ? 'current' : ''].filter(Boolean).join(' · ')}</span>
                    {#if text}
                      <!-- Open by itself only for an update, not for notes of the Mango already running. -->
                      <details open={i === 0 && release.version !== v.current}>
                        <summary>What changed</summary>
                        <!-- Escaped before it is read as Markdown: only the tags markdown() makes get here. -->
                        <div class="notes">{@html markdown(text)}</div>
                      </details>
                    {/if}
                  </span>
                  <a class="btn" href={release.url} target="_blank" rel="noreferrer">Release notes</a>
                </li>
              {/each}
            </ul>
            <div class="set all">
              <a class="btn" href={allReleases(shown[0])} target="_blank" rel="noreferrer">All releases</a>
            </div>
          </section>
        {/if}
      {:else}
        <p class="muted">{version ? `Mango ${version}` : ''}</p>
      {/if}
    </div>
  </div>
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
    align-items: start;
    gap: 36px;
  }

  /* ---------- the groups ---------- */

  .rail {
    position: sticky;
    top: 16px;
    display: flex;
    flex-direction: column;
    border: var(--frame);
    background: var(--surface);
    box-shadow: var(--sh-5);
  }

  .rail a {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    min-height: 48px;
    padding: 0 14px;
    border-bottom: var(--row);
    font-size: 13px;
    font-weight: 900;
    letter-spacing: calc(0.08em * var(--loose));
    text-transform: var(--capitals);
    white-space: nowrap;
  }

  .rail a:last-child {
    border-bottom: 0;
  }

  .rail a[aria-current='page'] {
    background: var(--ink);
    color: var(--paper);
  }

  .rail a:focus-visible {
    outline-offset: -5px;
  }

  .rail .tag {
    margin-left: auto;
  }

  .pane {
    display: flex;
    flex-direction: column;
    gap: 24px;
    min-width: 0;
  }

  /* ---------- a card of settings, one per row ---------- */

  @media (prefers-reduced-motion: no-preference) {
    .pane > :global(.card),
    .pane > :global(.group) {
      animation: rise 0.24s cubic-bezier(0.2, 0.8, 0.3, 1) backwards;
    }

    .pane > :global(:nth-child(3)) {
      animation-delay: 0.03s;
    }

    .pane > :global(:nth-child(4)) {
      animation-delay: 0.06s;
    }

    .pane > :global(:nth-child(n + 5)) {
      animation-delay: 0.09s;
    }
  }

  .how {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  /* In a stacked row, as wide as the row: for a field that holds a whole address. */
  .how.wide {
    align-self: stretch;
  }

  /* ---------- controls ---------- */

  .swatch[aria-pressed='true'] {
    box-shadow: var(--sh-4);
  }

  .picker {
    gap: 10px;
  }

  input[type='color'] {
    width: 36px;
    height: 28px;
    padding: 0;
    border: var(--frame-thin);
    background: none;
  }

  .sample {
    display: inline-flex;
    align-items: center;
    min-height: 44px;
    padding: 0 14px;
    border: 2px solid;
    font-weight: 700;
  }

  .warn {
    max-width: 640px;
    padding: 12px 14px;
    border: var(--frame);
    background: var(--paper);
  }

  .warn p + p {
    margin-top: 8px;
  }

  .swap {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: min(560px, 100%);
    font-size: 12px;
    font-weight: 900;
    letter-spacing: calc(0.08em * var(--loose));
    text-transform: var(--capitals);
  }

  textarea {
    width: 100%;
    padding: 10px;
    border: var(--frame-thin);
    background: var(--paper);
    color: var(--ink);
    font: 13px/1.4 ui-monospace, Consolas, monospace;
    letter-spacing: 0;
    text-transform: none;
  }

  code {
    overflow-wrap: anywhere;
  }

  /* An authenticator scans dark on light, whatever the theme. */
  .qr {
    width: 196px;
    max-width: 100%;
    padding: 6px;
    border: var(--frame);
    background: #fff;
  }

  .qr :global(svg) {
    display: block;
    width: 100%;
    height: auto;
  }

  /* ---------- lists inside a card ---------- */

  li {
    flex-wrap: wrap;
    padding: 6px 16px;
  }

  /* Keeps a name whole: the buttons beside it drop to the next line first. */
  li .main {
    flex-basis: 140px;
  }

  .releases li {
    align-items: flex-start;
  }

  .releases li:last-child {
    border-bottom: 0;
  }

  .keys {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  kbd {
    min-width: 30px;
    padding: 3px 8px;
    border: var(--frame-thin);
    background: var(--paper);
    font-family: inherit;
    font-size: 13px;
    font-weight: 700;
    text-align: center;
  }

  .rename {
    flex-direction: row;
    flex-wrap: wrap;
    gap: 8px;
  }

  .releases details {
    margin-top: 8px;
  }

  .releases summary {
    cursor: pointer;
    font-weight: 700;
  }

  /* What markdown() makes from the notes: kept to the size of the text around it. */
  .notes {
    margin-top: 6px;
    overflow-wrap: break-word;
  }

  .notes :global(:is(p, ul, ol, h3, h4, h5, h6)) {
    margin: 0 0 0.6em;
  }

  .notes :global(:is(h3, h4, h5, h6)) {
    font-size: 13px;
    letter-spacing: calc(0.08em * var(--loose));
    text-transform: var(--capitals);
  }

  .notes :global(ul) {
    padding-left: 1.2em;
  }

  .notes :global(li + li) {
    margin-top: 4px;
  }

  .all {
    border-top: var(--row);
  }

  .rename .field {
    flex: 1 1 220px;
  }

  .seconds {
    flex: 0 0 96px;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    font-weight: 700;
  }

  /* ---------- Obi ---------- */

  .tile {
    display: flex;
    flex: 1 1 100px;
    flex-direction: column;
    justify-content: space-between;
    max-width: 132px;
    padding: 0;
    border: 0;
    box-shadow: inset 0 0 0 1px var(--rule);
    font-size: 13px;
    font-weight: 700;
    text-align: left;
  }

  .tile[aria-pressed='true'] {
    outline: 3px solid var(--ink);
    outline-offset: 2px;
  }

  .tile:focus-visible {
    outline: 3px dashed var(--ink);
    outline-offset: 5px;
  }

  .word {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 36px;
    padding: 0 10px;
    line-height: 1.15;
  }

  .strip {
    height: 13px;
  }

  .parts {
    display: flex;
    height: 18px;
    box-shadow: inset 0 0 0 1px var(--rule);
  }

  .parts > span {
    flex: 1;
  }

  /* Seven in a line, or four and three, or as many as a phone has room for. */
  :global(:root[data-design='obi']) .how:has(> .tile) {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(100px, 1fr));
    align-self: stretch;
    gap: 14px;

    & > .tile {
      max-width: none;
    }

    @container pane (min-width: 480px) {
      grid-template-columns: repeat(4, minmax(0, 150px));
    }

    @container pane (min-width: 800px) {
      grid-template-columns: repeat(7, minmax(0, 132px));
    }
  }

  /* A control stays near its name, however wide the window. */
  :global(:root[data-design='obi']) .pane {
    max-width: 1100px;
    container: pane / inline-size;
  }

  :global(:root[data-design='obi']) .rows {
    grid-template-columns: minmax(0, 1fr);
  }

  /* The groups are a plain list, the one open is ink. */

  :global(:root[data-design='obi']) .rail {
    border: 0;
    background: none;

    & a {
      font-size: 15px;
      font-weight: 700;
    }
  }

  :global(:root[data-design='obi']) .pane {
    gap: 34px;

    /* The list of groups says which one is open: said again only to who cannot see it. */
    & > .section-head {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
  }

  /* On a narrow screen the groups turn into one strip that scrolls sideways. */
  @media (max-width: 760px) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
      gap: 20px;
    }

    .rail {
      top: var(--safe-top);
      z-index: 2;
      flex-direction: row;
      overflow-x: auto;
      box-shadow: none;
      scrollbar-width: none;
    }

    /* A row of choices takes the whole line, each choice an equal share of it. */
    .how:has(> .seg) {
      flex: 1 1 100%;
    }

    /* The lines between them are the ink showing through, so they hold when the row has to wrap. */
    .seg {
      flex: 1;
      flex-wrap: wrap;
      gap: 2px;
      background: var(--ink);
    }

    .seg button {
      flex: 1 0 auto;
      padding: 0 6px;
      border-right: 0;
    }

    .rail a {
      border-right: var(--row);
      border-bottom: 0;
    }

    .rail a:last-child {
      border-right: 0;
    }

    :global(:root[data-design='obi']) .rail {
      margin: 0 calc(-1 * var(--gutter));
      padding: 0 var(--gutter);
      border-bottom: var(--part);
      background: var(--paper);

      & a {
        border-right: 0;
      }
    }
  }
</style>
