<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import AxesView from './components/AxesView.svelte';
  import ButtonsView from './components/ButtonsView.svelte';
  import DiagnosticsView from './components/DiagnosticsView.svelte';
  import IntegrationsView from './components/IntegrationsView.svelte';
  import LcdView from './components/LcdView.svelte';
  import { store } from './lib/store.svelte';
  import type { NavTab } from './lib/types';

  const NAV: { id: NavTab; label: string }[] = [
    { id: 'buttons', label: 'Кнопки' },
    { id: 'lcd', label: 'Экран LCD' },
    { id: 'axes', label: 'Оси 6DoF' },
    { id: 'integrations', label: 'Интеграции' },
    { id: 'diagnostics', label: 'Диагностика' },
  ];

  let addingProfile = $state(false);
  let newProfileName = $state('');

  onMount(() => {
    void store.init();
  });

  onDestroy(() => {
    store.destroy();
  });

  function confirmAddProfile(): void {
    const clean = newProfileName.trim();
    if (!clean) return;
    store.addProfile(clean);
    newProfileName = '';
    addingProfile = false;
  }
</script>

<div class="h-full flex bg-[var(--bg-canvas)] text-[var(--text-primary)] overflow-hidden">
  <!-- Left navigation rail -->
  <aside class="w-[236px] shrink-0 bg-[var(--bg-surface)] border-r border-[var(--border-subtle)] flex flex-col p-3 gap-3">
    <!-- Brand & daemon status -->
    <div class="flex items-center justify-between gap-2 px-1 py-1">
      <div class="flex items-center gap-2">
        <svg viewBox="0 0 24 24" class="w-5 h-5 shrink-0" aria-hidden="true">
          <rect x="2" y="2" width="20" height="20" rx="5" fill="#111317" stroke="#2a303d" stroke-width="1.5" />
          <circle cx="12" cy="12" r="5.5" fill="none" stroke="#38bdf8" stroke-width="2" />
          <circle cx="12" cy="12" r="2.4" fill="#1f242e" />
        </svg>
        <span class="font-semibold text-[14px] tracking-[-0.01em]">WturVal</span>
      </div>
      <span
        class={store.daemon?.hid_connected
          ? 'badge badge-ok'
          : store.daemon
            ? 'badge badge-warn'
            : 'badge badge-muted'}
        title={store.daemon?.hid_connected ? 'Демон и мышь подключены' : 'Нет активного подключения'}
      >
        {store.daemon?.hid_connected ? 'HID' : store.daemon ? 'IPC' : 'Оффлайн'}
      </span>
    </div>

    {#if !store.daemon}
      <button
        type="button"
        class="btn-primary w-full py-1.5"
        disabled={store.daemonBusy}
        onclick={() => store.launchDaemon()}
      >
        {store.daemonBusy ? 'Запуск...' : 'Запустить демон'}
      </button>
    {/if}

    <!-- Profile selector -->
    {#if store.config}
      <div class="panel-inset p-2.5 space-y-2">
        <div class="flex items-center justify-between">
          <span class="text-[11px] font-semibold text-[var(--text-secondary)]">Профиль</span>
          <div class="flex gap-1">
            <button
              type="button"
              class="text-[11px] text-[var(--accent)] hover:underline"
              onclick={() => (addingProfile = !addingProfile)}
            >
              {addingProfile ? 'Отмена' : '+ Новый'}
            </button>
            {#if store.config.profiles.length > 1}
              <button
                type="button"
                class="text-[11px] text-[var(--text-muted)] hover:text-[var(--danger)] ml-1"
                title="Удалить текущий профиль"
                onclick={() => store.deleteActiveProfile()}
              >
                ×
              </button>
            {/if}
          </div>
        </div>

        <select
          class="field py-1.5"
          value={store.profileIdx}
          onchange={(e) => store.selectProfile(Number((e.currentTarget as HTMLSelectElement).value))}
        >
          {#each store.config.profiles as profile, idx}
            <option value={idx}>{profile.name}</option>
          {/each}
        </select>

        {#if addingProfile}
          <div class="flex gap-1.5">
            <input
              class="field py-1 text-[12px] flex-1"
              type="text"
              placeholder="Имя профиля"
              bind:value={newProfileName}
              onkeydown={(e) => {
                if (e.key === 'Enter') confirmAddProfile();
              }}
            />
            <button type="button" class="btn-primary py-1 px-2 text-[11.5px]" onclick={confirmAddProfile}>
              ОК
            </button>
          </div>
        {/if}

        <!-- Layers -->
        {#if store.activeProfile}
          <div class="pt-1.5 border-t border-[var(--border-subtle)] space-y-1.5">
            <div class="flex items-center justify-between">
              <span class="text-[11px] font-semibold text-[var(--text-secondary)]">Слой</span>
              <div class="flex gap-1.5">
                <button
                  type="button"
                  class="text-[11px] text-[var(--accent)] hover:underline"
                  onclick={() => store.addLayer()}
                >
                  + Слой
                </button>
                {#if store.activeProfile.layers.length > 1}
                  <button
                    type="button"
                    class="text-[11px] text-[var(--text-muted)] hover:text-[var(--danger)]"
                    title="Удалить текущий слой"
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
                  class="px-2 py-1 rounded text-[11.5px] border transition-colors truncate max-w-full"
                  style:background={store.layerIdx === idx ? 'var(--accent-soft)' : 'transparent'}
                  style:border-color={store.layerIdx === idx ? 'var(--accent)' : 'var(--border-subtle)'}
                  style:color={store.layerIdx === idx ? 'var(--accent)' : 'var(--text-secondary)'}
                  onclick={() => store.selectLayer(idx)}
                >
                  {l.name}
                </button>
              {/each}
            </div>
          </div>
        {/if}
      </div>
    {/if}

    <!-- Main tabs -->
    <nav class="flex flex-col gap-1 flex-1" aria-label="Разделы конфигуратора">
      {#each NAV as item}
        <button
          type="button"
          class="flex items-center gap-2.5 px-2.5 py-2 rounded-[var(--radius-sm)] text-[13px] font-medium text-left transition-colors"
          style:background={store.activeTab === item.id ? 'var(--bg-elevated)' : 'transparent'}
          style:color={store.activeTab === item.id ? 'var(--text-primary)' : 'var(--text-secondary)'}
          onclick={() => (store.activeTab = item.id)}
        >
          <svg viewBox="0 0 24 24" class="w-4 h-4 shrink-0" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            {#if item.id === 'buttons'}
              <rect x="3" y="5" width="18" height="14" rx="3" />
              <circle cx="9" cy="12" r="2" />
              <path d="M15 9h2M15 12h2M15 15h2" />
            {:else if item.id === 'lcd'}
              <rect x="2" y="6" width="20" height="12" rx="2" />
              <path d="M6 10h4M14 10h4M6 14h12" />
            {:else if item.id === 'axes'}
              <path d="M4 18c4 0 5-12 16-12" />
              <path d="M4 4v14h16" />
            {:else if item.id === 'integrations'}
              <path d="M12 2L2 7l10 5 10-5-10-5z" />
              <path d="M2 17l10 5 10-5M2 12l10 5 10-5" />
            {:else}
              <path d="M3 12h4l3-7 4 14 3-7h4" />
            {/if}
          </svg>
          <span>{item.label}</span>
        </button>
      {/each}
    </nav>

    <!-- Bottom save bar -->
    <div class="pt-2.5 border-t border-[var(--border-subtle)] space-y-2">
      {#if store.dirty}
        <div class="text-[11px] text-[#fcd34d] px-1">Есть несохранённые изменения</div>
      {/if}
      <div class="flex gap-1.5">
        <button
          type="button"
          class="btn-primary flex-1"
          disabled={!store.dirty || store.saving}
          onclick={() => store.save()}
        >
          {store.saving ? 'Сохранение...' : 'Сохранить'}
        </button>
        <button
          type="button"
          class="btn-secondary px-2.5"
          disabled={!store.dirty || store.saving}
          title="Сбросить изменения"
          onclick={() => store.revert()}
        >
          Сброс
        </button>
      </div>
    </div>
  </aside>

  <!-- Main content area -->
  <main class="flex-1 min-w-0 p-4 overflow-hidden flex flex-col gap-3">
    {#if store.loading}
      <div class="panel p-6 text-[var(--text-secondary)]">Загрузка конфигурации...</div>
    {:else if store.loadError}
      <div class="panel p-6 space-y-2">
        <div class="text-[15px] font-semibold text-[#fca5a5]">Не удалось загрузить config.toml</div>
        <p class="text-[12.5px] font-[var(--font-mono)] text-[var(--text-secondary)]">{store.loadError}</p>
        <button type="button" class="btn-secondary" onclick={() => store.init()}>Повторить</button>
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

  <!-- Toast notification -->
  {#if store.toast}
    <div
      role="status"
      class="fixed bottom-4 right-4 px-3.5 py-2 rounded-[var(--radius-md)] border text-[12.5px] font-medium max-w-[420px]"
      style:background={store.toast.kind === 'ok'
        ? '#0f2419'
        : store.toast.kind === 'warn'
          ? '#261c0b'
          : '#2b1215'}
      style:border-color={store.toast.kind === 'ok'
        ? 'rgba(34, 197, 94, 0.45)'
        : store.toast.kind === 'warn'
          ? 'rgba(245, 158, 11, 0.45)'
          : 'rgba(239, 68, 68, 0.45)'}
      style:color={store.toast.kind === 'ok'
        ? '#86efac'
        : store.toast.kind === 'warn'
          ? '#fcd34d'
          : '#fca5a5'}
    >
      {store.toast.text}
    </div>
  {/if}
</div>
