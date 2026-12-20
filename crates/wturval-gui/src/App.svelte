<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import AxesView from './components/AxesView.svelte';
  import BrassToggle from './components/BrassToggle.svelte';
  import ButtonsView from './components/ButtonsView.svelte';
  import DiagnosticsView from './components/DiagnosticsView.svelte';
  import IntegrationsView from './components/IntegrationsView.svelte';
  import LcdView from './components/LcdView.svelte';
  import { store } from './lib/store.svelte';
  import type { NavTab } from './lib/types';

  const NAV: { id: NavTab; label: string }[] = [
    { id: 'buttons', label: 'Штурвал и кнопки' },
    { id: 'lcd', label: 'Экран LCD 640×150' },
    { id: 'axes', label: 'Секстант 6DoF' },
    { id: 'integrations', label: 'Интеграции' },
    { id: 'diagnostics', label: 'Диагностика' },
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

  let addingProfile = $state(false);
  let newProfileName = $state('');

  const silentPwmOn = $derived(store.config ? !store.config.lcd.use_hw_pwm : true);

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

  function profilePortLabel(name: string, port: number | null): string {
    if (port !== null) return String(port);
    const low = name.toLowerCase();
    if (low === 'plasticity') return '38415';
    if (low === 'godot') return '38414';
    if (low.startsWith('nomad')) return '38416';
    if (low === 'blender') return '38412';
    return 'OS';
  }
</script>

<div class="app-shell flex flex-col">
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

  <!-- Header -->
  <header class="relative z-10 px-5 py-2.5 border-b border-[rgba(236,207,104,0.25)] flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-wrap items-baseline gap-3">
      <span class="serif text-[21px] font-bold tracking-[0.14em] text-[#febc90]">WTURVAL</span>
      <span class="text-[12px] text-[rgba(236,207,104,0.8)]">
        SpaceMouse Enterprise · Морской эстамп v7
      </span>
    </div>

    <div class="flex items-center gap-2.5">
      {#if !store.daemon}
        <button
          type="button"
          class="btn-primary py-1 px-3 text-[12px]"
          disabled={store.daemonBusy}
          onclick={() => store.launchDaemon()}
        >
          {store.daemonBusy ? 'Запуск...' : 'Запустить демон'}
        </button>
      {/if}
      <span
        class={[
          'hid-chip mono',
          { 'is-warn': store.daemon && !store.daemon.hid_connected, 'is-off': !store.daemon },
        ]}
        title={store.daemon?.hid_connected ? 'Демон и мышь подключены' : 'Нет активного подключения'}
      >
        <span
          class={[
            'hid-dot',
            { 'is-warn': store.daemon && !store.daemon.hid_connected, 'is-off': !store.daemon },
          ]}
        ></span>
        {store.daemon?.hid_connected ? 'HID · 38413' : store.daemon ? 'IPC · 38413' : 'Оффлайн'}
      </span>
    </div>
  </header>

  <!-- Main layout -->
  <div class="relative z-10 flex-1 min-h-0 p-4 flex gap-4 overflow-hidden">
    <!-- Left sidebar: Судовой журнал -->
    <aside class="panel w-[224px] shrink-0 p-3.5 flex flex-col gap-3.5 overflow-y-auto">
      <div class="section-head">Судовой журнал</div>

      <nav class="flex flex-col gap-1" aria-label="Разделы конфигуратора">
        {#each NAV as item}
          <button
            type="button"
            class={['nav-btn', { active: store.activeTab === item.id }]}
            onclick={() => (store.activeTab = item.id)}
          >
            {item.label}
          </button>
        {/each}
      </nav>

      {#if store.config}
        <div class="pt-2.5 border-t border-[rgba(130,88,62,0.35)] flex flex-col gap-2">
          <div class="flex items-center justify-between">
            <span class="text-[12px] font-semibold text-[#febc90]">Профили</span>
            <div class="flex gap-1.5">
              <button
                type="button"
                class="text-[11px] text-[#eccf68] hover:underline"
                onclick={() => (addingProfile = !addingProfile)}
              >
                {addingProfile ? 'Отмена' : '+ Новый'}
              </button>
              {#if store.config.profiles.length > 1}
                <button
                  type="button"
                  class="text-[12px] text-[var(--text-muted)] hover:text-[#ffb299]"
                  title="Удалить текущий профиль"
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
                onclick={() => store.selectProfile(idx)}
              >
                <span class="truncate">{profile.name}</span>
                <span class="mono text-[10.5px] opacity-75 ml-1.5 shrink-0">
                  {profilePortLabel(profile.name, profile.udp_port)}
                </span>
              </button>
            {/each}
          </div>

          {#if addingProfile}
            <div class="flex gap-1.5 pt-1">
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

          {#if store.activeProfile}
            <div class="pt-2 border-t border-[rgba(130,88,62,0.28)] space-y-1.5">
              <div class="flex items-center justify-between">
                <span class="text-[11.5px] font-semibold text-[#febc90]">Слой</span>
                <div class="flex gap-1.5">
                  <button
                    type="button"
                    class="text-[11px] text-[#eccf68] hover:underline"
                    onclick={() => store.addLayer()}
                  >
                    + Слой
                  </button>
                  {#if store.activeProfile.layers.length > 1}
                    <button
                      type="button"
                      class="text-[12px] text-[var(--text-muted)] hover:text-[#ffb299]"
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
                    class="px-2 py-0.5 rounded text-[11px] border transition-colors truncate max-w-full"
                    style:background={store.layerIdx === idx ? 'rgba(63, 43, 29, 0.78)' : 'rgba(12, 7, 4, 0.5)'}
                    style:border-color={store.layerIdx === idx ? '#eccf68' : 'rgba(130, 88, 62, 0.35)'}
                    style:color={store.layerIdx === idx ? '#fae59b' : '#ccb598'}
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

      <!-- Bottom Silent PWM toggle + Save bar -->
      <div class="mt-auto pt-3 border-t border-[rgba(130,88,62,0.35)] space-y-3">
        {#if store.config}
          <BrassToggle
            checked={silentPwmOn}
            label="Silent PWM"
            ontoggle={(next) => {
              if (store.config) store.config.lcd.use_hw_pwm = !next;
            }}
          />
        {/if}

        <div class="space-y-1.5">
          {#if store.dirty}
            <div class="text-[11px] text-[#febc90]">Есть несохранённые изменения</div>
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
      </div>
    </aside>

    <!-- Active content pane -->
    <main class="flex-1 min-w-0 min-h-0 flex flex-col overflow-hidden">
      {#if store.loading}
        <div class="panel p-6 text-[var(--text-secondary)]">Загрузка конфигурации...</div>
      {:else if store.loadError}
        <div class="panel p-6 space-y-2">
          <div class="serif text-[17px] font-bold text-[#ffb299]">Не удалось загрузить config.toml</div>
          <p class="mono text-[12.5px] text-[var(--text-secondary)]">{store.loadError}</p>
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
