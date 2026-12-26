<script lang="ts">
  // The reader's settings as rows of controls. Settings shows them for a kind of
  // series, the reader for the chapter that is open: which, the caller decides.
  import Switch from './Switch.svelte';
  import CardHead from './CardHead.svelte';
  import What from './What.svelte';
  import { BY_DEVICE, GROUPS, type Field, type Prefs } from './reader';

  /** `device` names the kind of device the screen settings are kept for, when they are kept apart. */
  let { value, onchange, device }: { value: Prefs; onchange: (patch: Partial<Prefs>) => void; device?: string } = $props();

  const set = (key: keyof Prefs, to: unknown) => onchange({ [key]: to } as Partial<Prefs>);
  // Undefined lets a setting go, back to what lies under it.
  const reset = (fields: Field[]) => onchange(Object.fromEntries(fields.map((field) => [field.key, undefined])) as Partial<Prefs>);
</script>

{#each GROUPS as group (group.title)}
  {@const fields = group.fields.filter((field) => !field.when || field.when(value))}
  {#if fields.length}
    <section class="card group">
      <CardHead title={group.title}>
        <button class="reset" aria-label="Reset {group.title}" onclick={() => reset(group.fields)}>Reset</button>
      </CardHead>
      {#each fields as field (field.key)}
        <div class="set" data-tips>
          <What label={field.label} tip={field.hint} tag={device && BY_DEVICE.includes(field.key) ? device : ''} />
          {#if field.type === 'choice'}
            <select class="btn" aria-label={field.label} value={value[field.key]} onchange={(e) => set(field.key, e.currentTarget.value)}>
              {#each field.options as [option, label] (option)}<option value={option}>{label}</option>{/each}
            </select>
          {:else if field.type === 'range'}
            <span class="dial">
              <input
                type="range"
                min={field.min}
                max={field.max}
                step={field.step}
                value={value[field.key]}
                aria-label={field.label}
                oninput={(e) => set(field.key, Number(e.currentTarget.value))}
              />
              <output>{value[field.key]}{field.unit}</output>
            </span>
          {:else if field.type === 'switch'}
            <Switch on={!!value[field.key]} label={field.label} onflip={(on) => set(field.key, on)} />
          {:else}
            <input type="color" aria-label={field.label} value={value[field.key]} oninput={(e) => set(field.key, e.currentTarget.value)} />
          {/if}
        </div>
      {/each}
    </section>
  {/if}
{/each}

<style>
  .reset {
    min-height: 36px;
    margin: 0 -10px 0 auto;
    padding: 0 10px;
    border: 0;
    background: none;
    font-size: 11px;
    font-weight: 900;
    letter-spacing: calc(0.14em * var(--loose));
    text-transform: var(--capitals);
    text-decoration: underline;
  }

  .reset:focus-visible {
    outline-color: var(--paper);
    outline-offset: -4px;
  }

  .dial {
    display: flex;
    flex: 1 1 200px;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .dial input {
    flex: 1;
    min-width: 0;
    height: 44px;
    accent-color: var(--ink);
  }

  output {
    min-width: 68px;
    font-weight: 900;
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  input[type='color'] {
    width: 52px;
    height: 36px;
    padding: 0;
    border: var(--frame-thin);
    background: none;
  }
</style>
