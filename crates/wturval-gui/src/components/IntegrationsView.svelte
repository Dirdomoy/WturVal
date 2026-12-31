<script lang="ts">
  import { installIntegration } from '../lib/api';
  import { t } from '../lib/i18n.svelte';
  import { store } from '../lib/store.svelte';
  import type { IntegrationStatus } from '../lib/types';

  let busyId = $state<string | null>(null);
  let selectedGodotProject = $state<string>('');
  let selectedBlenderDir = $state<string>('');
  let lastResult = $state<Record<string, { ok: boolean; text: string }>>({});

  function formatDetails(item: IntegrationStatus): string {
    switch (item.id) {
      case 'blender':
        return item.installed ? t('intBlenderInstalled') : t('intBlenderReady');
      case 'godot':
        return item.projects.length === 0
          ? t('intGodotNone')
          : t('intGodotFound', { n: item.projects.length });
      case 'plasticity':
        return item.installed
          ? t('intBridgeInstalled')
          : item.detected
            ? t('intBridgeReady')
            : t('intPlasticityMissing');
      case 'nomad':
        return item.installed
          ? t('intBridgeInstalled')
          : item.detected
            ? t('intBridgeReady')
            : t('intNomadMissing');
      default:
        return item.details;
    }
  }

  $effect(() => {
    const godot = store.integrations.find((i) => i.id === 'godot');
    if (godot && godot.projects.length > 0 && !selectedGodotProject) {
      selectedGodotProject = godot.projects[0];
    }
    const blender = store.integrations.find((i) => i.id === 'blender');
    if (blender && blender.projects.length > 0 && !selectedBlenderDir) {
      selectedBlenderDir = blender.projects[0];
    }
  });

  async function install(id: string, targetPath?: string): Promise<void> {
    busyId = id;
    try {
      const msg = await installIntegration(id, targetPath);
      lastResult[id] = { ok: true, text: msg };
      store.notify('ok', msg);
      await store.refreshIntegrations();
    } catch (e) {
      const err = e instanceof Error ? e.message : String(e);
      lastResult[id] = { ok: false, text: err };
      store.notify('error', err);
    } finally {
      busyId = null;
    }
  }
</script>

<div class="space-y-4 overflow-y-auto h-full pr-1">
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div>
      <h2 class="serif text-[20px] font-bold text-[#eccf68]">{t('intTitle')}</h2>
      <p class="text-[12.5px] text-[var(--text-secondary)]">
        {t('intSubtitle')}
      </p>
    </div>
    <button type="button" class="btn-secondary" onclick={() => store.refreshIntegrations()}>
      {t('rescan')}
    </button>
  </div>

  <div class="space-y-3">
    {#each store.integrations as item}
      <section class="panel p-4 space-y-2.5">
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="space-y-1 min-w-0 flex-1">
            <div class="flex items-center gap-2.5 flex-wrap">
              <span
                class={[
                  'hid-dot',
                  { 'is-warn': !item.installed && item.detected, 'is-off': !item.detected },
                ]}
                aria-hidden="true"
              ></span>
              <h3 class="serif text-[17px] font-bold text-[#f3e3cc]">{item.name}</h3>
              {#if item.installed}
                <span class="badge badge-ok">{t('intInstalled')}</span>
              {:else if item.detected}
                <span class="badge badge-warn">{t('intNotInstalled')}</span>
              {:else}
                <span class="badge badge-muted">{t('intNotFound')}</span>
              {/if}
              {#if !item.artifact_ready}
                <span class="badge badge-danger">{t('intArtifactMissing')}</span>
              {/if}
            </div>
            <p class="text-[12px] text-[var(--text-secondary)]">{formatDetails(item)}</p>
            {#if item.target_path && item.id !== 'godot'}
              <p class="mono text-[11px] text-[var(--text-muted)] truncate">
                {item.target_path}
              </p>
            {/if}
          </div>

          <button
            type="button"
            class={item.installed ? 'btn-secondary' : 'btn-primary'}
            disabled={busyId === item.id ||
              !item.artifact_ready ||
              (item.id === 'godot'
                ? !selectedGodotProject
                : item.id === 'blender'
                  ? !selectedBlenderDir && !item.target_path
                  : !item.detected)}
            onclick={() =>
              install(
                item.id,
                item.id === 'godot'
                  ? selectedGodotProject
                  : item.id === 'blender'
                    ? selectedBlenderDir || item.target_path || undefined
                    : item.target_path ?? undefined,
              )}
          >
            {#if busyId === item.id}
              {t('intInstalling')}
            {:else if item.installed}
              {t('intUpdate')}
            {:else}
              {t('intInstall')}
            {/if}
          </button>
        </div>

        {#if item.id === 'blender' && item.projects.length > 1}
          <div>
            <label class="field-label" for="blender-dir">{t('blenderVersion')}</label>
            <select id="blender-dir" class="field" bind:value={selectedBlenderDir}>
              {#each item.projects as bdir}
                <option value={bdir}>{bdir}</option>
              {/each}
            </select>
          </div>
        {/if}

        {#if item.id === 'godot' && item.projects.length > 0}
          <div>
            <label class="field-label" for="godot-proj">{t('godotProject')}</label>
            <select id="godot-proj" class="field" bind:value={selectedGodotProject}>
              {#each item.projects as proj}
                <option value={proj}>{proj}</option>
              {/each}
            </select>
          </div>
        {/if}

        {#if lastResult[item.id]}
          <p
            class="text-[12px] px-2.5 py-1.5 rounded-[var(--radius-sm)] border"
            style:background={lastResult[item.id].ok ? 'var(--ok-soft)' : 'var(--wax-soft)'}
            style:border-color={lastResult[item.id].ok ? 'rgba(78, 168, 155, 0.4)' : 'rgba(184, 52, 64, 0.5)'}
            style:color={lastResult[item.id].ok ? '#9be4d9' : '#fff2e8'}
          >
            {lastResult[item.id].text}
          </p>
        {/if}
      </section>
    {/each}
  </div>
</div>
