<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onDestroy, onMount } from 'svelte';
  import AxesView from './components/AxesView.svelte';
  import ButtonsView from './components/ButtonsView.svelte';
  import DiagnosticsView from './components/DiagnosticsView.svelte';
  import HelpTip from './components/HelpTip.svelte';
  import IntegrationsView from './components/IntegrationsView.svelte';
  import LcdView from './components/LcdView.svelte';
  import { i18n, t } from './lib/i18n.svelte';
  import { store } from './lib/store.svelte';
  import type { NavTab } from './lib/types';

  const NAV: { id: NavTab; key: 'navButtons' | 'navLcd' | 'navAxes' | 'navIntegrations' | 'navDiagnostics' }[] = [
    { id: 'buttons', key: 'navButtons' },
    { id: 'lcd', key: 'navLcd' },
    { id: 'axes', key: 'navAxes' },
    { id: 'integrations', key: 'navIntegrations' },
    { id: 'diagnostics', key: 'navDiagnostics' },
  ];

  const OUTER_TICKS = Array.from({ length: 72 }, (_, i) => {
    const a = (i * 5 * Math.PI) / 180;
    const maj = i % 6 === 0;
    const r1 = maj ? 280 : 288;
    return {
      x1: (540 + Math.sin(a) * r1).toFixed(1),
      y1: (440 - Math.cos(a) * r1).toFixed(1),
      x2: (540 + Math.sin(a) * 295).toFixed(1),
      y2: (440 - Math.cos(a) * 295).toFixed(1),
    };
  });

  const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
  let addingProfile = $state(false);
  let newProfileName = $state('');
  let renamingProfile = $state(false);
  let renameProfileValue = $state('');
  let renamingLayer = $state(false);
  let renameLayerValue = $state('');
  let isMaximized = $state(false);
  let alive = true;
  let unlistenResize: (() => void) | null = null;

  onMount(() => {
    void store.init();
    if (isTauri) {
      const win = getCurrentWindow();
      void win
        .isMaximized()
        .then((m) => {
          if (alive) isMaximized = m;
        })
        .catch(() => {});
      void win
        .onResized(async () => {
          const m = await win.isMaximized().catch(() => false);
          if (alive) isMaximized = m;
        })
        .then((unlisten) => {
          if (alive) {
            unlistenResize = unlisten;
          } else {
            unlisten();
          }
        })
        .catch(() => {});
    }
  });

  onDestroy(() => {
    alive = false;
    unlistenResize?.();
    unlistenResize = null;
    store.destroy();
  });

  function onHeaderMouseDown(e: MouseEvent): void {
    if (!isTauri || e.button !== 0) return;
    if ((e.target as HTMLElement | null)?.closest('button, a, input, select, [data-no-drag]')) {
      return;
    }
    const win = getCurrentWindow();
    if (e.detail === 2) {
      void win.toggleMaximize();
    } else {
      void win.startDragging();
    }
  }

  function minimizeWindow(): void {
    if (isTauri) void getCurrentWindow().minimize();
  }

  function toggleMaximizeWindow(): void {
    if (isTauri) void getCurrentWindow().toggleMaximize();
  }

  function closeWindow(): void {
    if (isTauri) void getCurrentWindow().close();
  }

  function confirmAddProfile(): void {
    const clean = newProfileName.trim();
    if (!clean) return;
    store.addProfile(clean);
    newProfileName = '';
    addingProfile = false;
  }

  function startRenameProfile(): void {
    if (!store.activeProfile || store.isGlobalProfile) return;
    addingProfile = false;
    renamingProfile = true;
    renameProfileValue = store.activeProfile.name;
  }

  function confirmRenameProfile(): void {
    store.renameActiveProfile(renameProfileValue);
    renamingProfile = false;
  }

  function startRenameLayer(): void {
    if (!store.activeLayer) return;
    renamingLayer = true;
    renameLayerValue = store.activeLayer.name;
  }

  function confirmRenameLayer(): void {
    store.renameActiveLayer(renameLayerValue);
    renamingLayer = false;
  }

  function selectProfileRow(idx: number): void {
    renamingProfile = false;
    renamingLayer = false;
    store.selectProfile(idx);
  }

  function selectLayerPill(idx: number): void {
    renamingLayer = false;
    store.selectLayer(idx);
  }

  function profileModeLabel(mode: string): string {
    if (mode === 'native3d') return '3D';
    if (mode === 'emulate2d') return '2D';
    return t('modeOff');
  }
</script>

<div class={['app-shell flex flex-col', { 'is-maximized': isMaximized, 'is-bg-paused': !store.guiActive }]}>
  <!-- Slowly rotating portolan arcs & astrolabe degree ring -->
  <svg viewBox="0 0 1200 720" class="bg-arcs" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
    <g class="sail-rays" stroke="#82583e" stroke-width="0.7" fill="none" opacity="0.6">
      <line x1="540" y1="-260" x2="540" y2="1140" />
      <line x1="-160" y1="440" x2="1240" y2="440" />
      <line x1="40" y1="-60" x2="1040" y2="940" />
      <line x1="40" y1="940" x2="1040" y2="-60" />
    </g>
    <g class="sail-cw" stroke="#eccf68" stroke-width="0.9" fill="none">
      <circle cx="540" cy="440" r="390" stroke-dasharray="5 10" />
      <circle cx="540" cy="440" r="295" stroke-dasharray="3 7" />
      <g stroke="#eccf68" stroke-width="1">
        {#each OUTER_TICKS as t}
          <line x1={t.x1} y1={t.y1} x2={t.x2} y2={t.y2} />
        {/each}
      </g>
    </g>
    <g class="sail-ccw" stroke="#febc90" stroke-width="0.75" fill="none" opacity="0.75">
      <circle cx="540" cy="440" r="215" stroke-dasharray="16 7 3 7" />
    </g>
    <g class="sail-rose-east" stroke="#eccf68" stroke-width="0.7" fill="none" opacity="0.45">
      <circle cx="1050" cy="220" r="140" stroke-dasharray="4 9" />
      <circle cx="1050" cy="220" r="95" stroke-dasharray="12 7" />
      <path d="M1050 60 L1050 380 M890 220 L1210 220" stroke="#82583e" />
    </g>
  </svg>

  <!-- Custom Admiralty v7 titlebar -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <header
    class="titlebar relative z-20 px-3.5 flex items-center justify-between gap-3"
    data-tauri-drag-region
    onmousedown={onHeaderMouseDown}
  >
    <div class="flex items-center gap-2.5 min-w-0 pointer-events-none select-none">
      <svg viewBox="0 0 24 24" class="w-5 h-5 shrink-0" fill="none" aria-hidden="true">
        <g stroke="#82583e" stroke-width="1.6" stroke-linecap="round">
          <line x1="12" y1="2.2" x2="12" y2="21.8" />
          <line x1="2.2" y1="12" x2="21.8" y2="12" />
          <line x1="5.1" y1="5.1" x2="18.9" y2="18.9" />
          <line x1="18.9" y1="5.1" x2="5.1" y2="18.9" />
        </g>
        <circle cx="12" cy="12" r="6.6" stroke="#eccf68" stroke-width="1.8" fill="none" />
        <circle cx="12" cy="12" r="2.6" fill="#140d09" stroke="#eccf68" stroke-width="1.4" />
        <circle cx="12" cy="2.5" r="1.45" fill="#932b35" stroke="#eccf68" stroke-width="0.6" />
      </svg>
      <span class="serif text-[19px] font-bold tracking-[0.14em] text-[#febc90] leading-none">WTURVAL</span>
      <span class="text-[rgba(236,207,104,0.42)] leading-none" aria-hidden="true">·</span>
      <span class="text-[12px] text-[rgba(236,207,104,0.8)] truncate leading-none">
        SpaceMouse Enterprise
      </span>
    </div>

    <div class="flex items-center gap-2 shrink-0" data-no-drag>
      <div class="seg-group" title={t('langTip')}>
        <button
          type="button"
          class={['seg-btn py-0.5 px-2 text-[11px] mono', { active: i18n.lang === 'ru' }]}
          onclick={() => store.setLanguage('ru')}
        >
          RU
        </button>
        <button
          type="button"
          class={['seg-btn py-0.5 px-2 text-[11px] mono', { active: i18n.lang === 'en' }]}
          onclick={() => store.setLanguage('en')}
        >
          EN
        </button>
      </div>
      {#if store.daemon}
        <button
          type="button"
          class="btn-danger py-1 px-2.5 text-[11.5px]"
          disabled={store.daemonBusy}
          onclick={() => store.haltDaemon()}
        >
          {store.daemonBusy ? t('stopping') : t('stopDaemon')}
        </button>
      {:else}
        <button
          type="button"
          class="btn-primary py-1 px-2.5 text-[11.5px]"
          disabled={store.daemonBusy}
          onclick={() => store.launchDaemon()}
        >
          {store.daemonBusy ? t('starting') : t('startDaemon')}
        </button>
      {/if}
      <span
        class={[
          'hid-chip mono',
          { 'is-warn': store.daemon && !store.daemon.hid_connected, 'is-off': !store.daemon },
        ]}
        title={store.daemon?.hid_connected
          ? t('hidTipOk')
          : store.daemon
            ? t('hidTipWarn')
            : t('hidTipOff')}
      >
        <span
          class={[
            'hid-dot',
            { 'is-warn': store.daemon && !store.daemon.hid_connected, 'is-off': !store.daemon },
          ]}
        ></span>
        {store.daemon?.hid_connected ? t('hidConnected') : store.daemon ? t('hidNotFound') : t('daemonOff')}
      </span>

      {#if isTauri}
        <span class="titlebar-sep" aria-hidden="true"></span>
        <div class="flex items-center gap-1">
          <button
            type="button"
            class="win-btn"
            aria-label={t('winMinimize')}
            title={t('winMinimizeTitle')}
            onclick={minimizeWindow}
          >
            <svg viewBox="0 0 12 12" class="w-3 h-3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" aria-hidden="true">
              <path d="M2 6h8" />
            </svg>
          </button>
          <button
            type="button"
            class="win-btn"
            aria-label={isMaximized ? t('winRestore') : t('winMaximize')}
            title={isMaximized ? t('winRestoreTitle') : t('winMaximizeTitle')}
            onclick={toggleMaximizeWindow}
          >
            {#if isMaximized}
              <svg viewBox="0 0 12 12" class="w-3 h-3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" aria-hidden="true">
                <rect x="2" y="4" width="6.2" height="6.2" rx="1" />
                <path d="M4.2 4V2.8a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H8.2" />
              </svg>
            {:else}
              <svg viewBox="0 0 12 12" class="w-3 h-3" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
                <rect x="2.2" y="2.2" width="7.6" height="7.6" rx="1" />
              </svg>
            {/if}
          </button>
          <button
            type="button"
            class="win-btn win-btn-close"
            aria-label={t('winClose')}
            title={t('winCloseTitle')}
            onclick={closeWindow}
          >
            <svg viewBox="0 0 12 12" class="w-3 h-3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" aria-hidden="true">
              <path d="M2.5 2.5l7 7M9.5 2.5l-7 7" />
            </svg>
          </button>
        </div>
      {/if}
    </div>
  </header>

  <!-- Main layout -->
  <div class="relative z-10 flex-1 min-h-0 p-4 flex gap-4 overflow-hidden">
    <!-- Left sidebar -->
    <aside class="panel w-[224px] shrink-0 p-3.5 flex flex-col gap-3.5 overflow-y-auto">
      <div class="section-head">{t('navTitle')}</div>

      <nav class="flex flex-col gap-1" aria-label={t('navAria')}>
        {#each NAV as item}
          <button
            type="button"
            class={['nav-btn', { active: store.activeTab === item.id }]}
            onclick={() => (store.activeTab = item.id)}
          >
            {t(item.key)}
          </button>
        {/each}
      </nav>

      {#if store.config}
        <div class="pt-2.5 border-t border-[rgba(130,88,62,0.35)] flex flex-col gap-2">
          <div class="flex items-center justify-between">
            <span class="text-[12px] font-semibold text-[#febc90]">{t('profiles')}</span>
            <div class="flex items-center gap-1.5">
              <button
                type="button"
                class="text-[11px] text-[#eccf68] hover:underline"
                onclick={() => {
                  renamingProfile = false;
                  addingProfile = !addingProfile;
                }}
              >
                {addingProfile ? t('cancel') : t('newProfileBtn')}
              </button>
              {#if !store.isGlobalProfile}
                <button
                  type="button"
                  class="text-[var(--text-muted)] hover:text-[#eccf68] p-0.5 leading-none"
                  title={t('renameProfileTitle')}
                  aria-label={t('renameProfileTitle')}
                  onclick={startRenameProfile}
                >
                  <svg viewBox="0 0 12 12" class="w-3 h-3" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <path d="M8.5 1.8l1.7 1.7-6.3 6.3-2.2.5.5-2.2z" />
                  </svg>
                </button>
              {/if}
              {#if store.config.profiles.length > 1 && !store.isGlobalProfile}
                <button
                  type="button"
                  class="text-[12px] text-[var(--text-muted)] hover:text-[#ffb299]"
                  title={t('deleteProfileTitle')}
                  onclick={() => store.deleteActiveProfile()}
                >
                  ×
                </button>
              {/if}
            </div>
          </div>

          <div class="flex flex-col gap-1">
            {#each store.config.profiles as profile, idx}
              <button
                type="button"
                class={['prof-btn', { active: store.profileIdx === idx }]}
                title={idx === store.globalProfileIndex ? t('globalBadge') : t('doubleClickRenameHint')}
                onclick={() => selectProfileRow(idx)}
                ondblclick={() => {
                  selectProfileRow(idx);
                  startRenameProfile();
                }}
              >
                <span class="inline-flex items-center gap-1.5 truncate">
                  {#if idx === store.globalProfileIndex}
                    <span class="w-1.5 h-1.5 rounded-full bg-[#4ea89b] shrink-0" title={t('globalBadge')}></span>
                  {/if}
                  <span class="truncate">{profile.name}</span>
                </span>
                <span class="mono text-[10.5px] opacity-75 ml-1.5 shrink-0">
                  {idx === store.globalProfileIndex ? t('globalBadge') : profileModeLabel(profile.output_mode)}
                </span>
              </button>
            {/each}
          </div>

          {#if addingProfile}
            <div class="flex gap-1.5 pt-1">
              <input
                class="field py-1 text-[12px] flex-1"
                type="text"
                placeholder={t('profileNamePlaceholder')}
                bind:value={newProfileName}
                onkeydown={(e) => {
                  if (e.key === 'Enter') confirmAddProfile();
                }}
              />
              <button type="button" class="btn-primary py-1 px-2 text-[11.5px]" onclick={confirmAddProfile}>
                {t('ok')}
              </button>
            </div>
          {/if}

          {#if renamingProfile}
            <div class="flex gap-1 pt-1">
              <input
                class="field py-1 text-[12px] flex-1 min-w-0"
                type="text"
                maxlength="32"
                placeholder={t('profileNamePlaceholder')}
                bind:value={renameProfileValue}
                onkeydown={(e) => {
                  if (e.key === 'Enter') confirmRenameProfile();
                  else if (e.key === 'Escape') renamingProfile = false;
                }}
              />
              <button type="button" class="btn-primary py-1 px-2 text-[11.5px]" onclick={confirmRenameProfile}>
                {t('ok')}
              </button>
              <button
                type="button"
                class="btn-secondary py-1 px-1.5 text-[11.5px]"
                title={t('cancel')}
                onclick={() => (renamingProfile = false)}
              >
                ×
              </button>
            </div>
          {/if}

          {#if store.activeProfile}
            <div class="pt-2 border-t border-[rgba(130,88,62,0.28)] space-y-1.5">
              <div class="flex items-center justify-between">
                <span class="inline-flex items-center gap-1.5">
                  <span class="text-[11.5px] font-semibold text-[#febc90]">{t('layer')}</span>
                  <HelpTip text={t('layerHelp')} />
                </span>
                <div class="flex items-center gap-1.5">
                  <button
                    type="button"
                    class="text-[11px] text-[#eccf68] hover:underline"
                    onclick={() => {
                      renamingLayer = false;
                      store.addLayer();
                    }}
                  >
                    {t('addLayerBtn')}
                  </button>
                  <button
                    type="button"
                    class="text-[var(--text-muted)] hover:text-[#eccf68] p-0.5 leading-none"
                    title={t('renameLayerTitle')}
                    aria-label={t('renameLayerTitle')}
                    onclick={startRenameLayer}
                  >
                    <svg viewBox="0 0 12 12" class="w-3 h-3" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                      <path d="M8.5 1.8l1.7 1.7-6.3 6.3-2.2.5.5-2.2z" />
                    </svg>
                  </button>
                  {#if store.activeProfile.layers.length > 1}
                    <button
                      type="button"
                      class="text-[12px] text-[var(--text-muted)] hover:text-[#ffb299]"
                      title={t('deleteLayerTitle')}
                      onclick={() => store.deleteActiveLayer()}
                    >
                      ×
                    </button>
                  {/if}
                </div>
              </div>
              <div class="flex flex-wrap gap-1">
                {#each store.activeProfile.layers as l, idx}
                  <button
                    type="button"
                    class="px-2 py-0.5 rounded text-[11px] border transition-colors truncate max-w-full"
                    style:background={store.layerIdx === idx ? 'rgba(63, 43, 29, 0.78)' : 'rgba(12, 7, 4, 0.5)'}
                    style:border-color={store.layerIdx === idx ? '#eccf68' : 'rgba(130, 88, 62, 0.35)'}
                    style:color={store.layerIdx === idx ? '#fae59b' : '#ccb598'}
                    title={t('doubleClickRenameHint')}
                    onclick={() => selectLayerPill(idx)}
                    ondblclick={() => {
                      selectLayerPill(idx);
                      startRenameLayer();
                    }}
                  >
                    {l.name}
                  </button>
                {/each}
              </div>
              {#if renamingLayer}
                <div class="flex gap-1 pt-1">
                  <input
                    class="field py-1 text-[12px] flex-1 min-w-0"
                    type="text"
                    maxlength="32"
                    placeholder={t('layerNamePlaceholder')}
                    bind:value={renameLayerValue}
                    onkeydown={(e) => {
                      if (e.key === 'Enter') confirmRenameLayer();
                      else if (e.key === 'Escape') renamingLayer = false;
                    }}
                  />
                  <button type="button" class="btn-primary py-1 px-2 text-[11.5px]" onclick={confirmRenameLayer}>
                    {t('ok')}
                  </button>
                  <button
                    type="button"
                    class="btn-secondary py-1 px-1.5 text-[11.5px]"
                    title={t('cancel')}
                    onclick={() => (renamingLayer = false)}
                  >
                    ×
                  </button>
                </div>
              {/if}
            </div>
          {/if}
        </div>
      {/if}

      <!-- Save bar -->
      <div class="mt-auto pt-3 border-t border-[rgba(130,88,62,0.35)] space-y-3">
        <div class="space-y-1.5">
          {#if store.dirty}
            <div class="text-[11px] text-[#febc90]">{t('unsavedChanges')}</div>
          {/if}
          <div class="flex gap-1.5">
            <button
              type="button"
              class="btn-primary flex-1"
              disabled={!store.dirty || store.saving}
              onclick={() => store.save()}
            >
              {store.saving ? t('saving') : t('save')}
            </button>
            <button
              type="button"
              class="btn-secondary px-2.5"
              disabled={!store.dirty || store.saving}
              title={t('revertTitle')}
              onclick={() => store.revert()}
            >
              {t('revert')}
            </button>
          </div>
        </div>
      </div>
    </aside>

    <!-- Active content pane -->
    <main class="flex-1 min-w-0 min-h-0 flex flex-col overflow-hidden">
      {#if store.loading}
        <div class="panel p-6 text-[var(--text-secondary)]">{t('loadingConfig')}</div>
      {:else if store.loadError}
        <div class="panel p-6 space-y-2">
          <div class="serif text-[17px] font-bold text-[#ffb299]">{t('loadConfigError')}</div>
          <p class="mono text-[12.5px] text-[var(--text-secondary)]">{store.loadError}</p>
          <button type="button" class="btn-secondary" onclick={() => store.init()}>{t('retry')}</button>
        </div>
      {:else if store.activeTab === 'buttons'}
        <ButtonsView />
      {:else if store.activeTab === 'lcd'}
        <LcdView />
      {:else if store.activeTab === 'axes'}
        <AxesView />
      {:else if store.activeTab === 'integrations'}
        <IntegrationsView />
      {:else}
        <DiagnosticsView />
      {/if}
    </main>
  </div>

  <!-- Toast notification -->
  {#if store.toast}
    <div
      role="status"
      class="fixed bottom-4 right-4 z-50 px-3.5 py-2 rounded-[var(--radius-md)] border text-[12.5px] font-semibold max-w-[420px]"
      style:background={store.toast.kind === 'ok'
        ? 'rgba(18, 34, 31, 0.94)'
        : store.toast.kind === 'warn'
          ? 'rgba(38, 24, 16, 0.94)'
          : 'rgba(62, 16, 22, 0.94)'}
      style:border-color={store.toast.kind === 'ok'
        ? 'rgba(78, 168, 155, 0.55)'
        : store.toast.kind === 'warn'
          ? 'rgba(236, 207, 104, 0.48)'
          : 'rgba(184, 52, 64, 0.65)'}
      style:color={store.toast.kind === 'ok'
        ? '#9be4d9'
        : store.toast.kind === 'warn'
          ? '#fae59b'
          : '#fff2e8'}
    >
      {store.toast.text}
    </div>
  {/if}
</div>
