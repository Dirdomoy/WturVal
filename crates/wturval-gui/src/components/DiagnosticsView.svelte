<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import BrassToggle from './BrassToggle.svelte';
  import HelpTip from './HelpTip.svelte';
  import { store } from '../lib/store.svelte';

  const AXES = ['Tx', 'Ty', 'Tz', 'Rx', 'Ry', 'Rz'];
  const d = $derived(store.daemon);

  function formatIdlePhase(phase?: string): string {
    if (!phase) return '—';
    if (phase === 'Active') return 'Активен';
    if (phase === 'Sleep') return 'Сон';
    if (phase.startsWith('Screensaver')) return 'Заставка';
    return phase;
  }

  let barEls = $state<(HTMLDivElement | null)[]>([null, null, null, null, null, null]);
  let valEls = $state<(HTMLSpanElement | null)[]>([null, null, null, null, null, null]);
  const displayAxes = [0, 0, 0, 0, 0, 0];
  const lastValTexts = ['', '', '', '', '', ''];
  let targetAxes = [0, 0, 0, 0, 0, 0];
  let rafId: number | null = null;
  let lastTs: number | null = null;
  let unsubAxes: (() => void) | null = null;

  function stepBars(ts: number): void {
    const dt = lastTs === null ? 1 / 60 : Math.min(0.05, Math.max(0.001, (ts - lastTs) / 1000));
    lastTs = ts;
    const alpha = 1 - Math.exp(-20 * dt);

    let moving = false;
    for (let i = 0; i < 6; i++) {
      const diff = targetAxes[i] - displayAxes[i];
      if (Math.abs(diff) >= 0.0015) {
        displayAxes[i] += diff * alpha;
        moving = true;
      } else {
        displayAxes[i] = targetAxes[i];
      }
      const val = displayAxes[i];
      const clamped = Math.max(-1, Math.min(1, val));
      const bar = barEls[i];
      if (bar) {
        bar.style.transform = `scaleX(${clamped.toFixed(4)})`;
      }
      const label = valEls[i];
      const txt = val >= 0 ? `+${val.toFixed(2)}` : val.toFixed(2);
      if (label && txt !== lastValTexts[i]) {
        lastValTexts[i] = txt;
        label.textContent = txt;
      }
    }
    if (moving) {
      rafId = requestAnimationFrame(stepBars);
    } else {
      rafId = null;
      lastTs = null;
    }
  }

  $effect(() => {
    if (store.guiActive && rafId === null) {
      lastTs = null;
      rafId = requestAnimationFrame(stepBars);
    }
  });

  onMount(() => {
    unsubAxes = store.onAxes((a) => {
      targetAxes = [a[0], a[1], a[2], a[3], a[4], a[5]];
      if (store.shouldAnimateAxes() && rafId === null) {
        lastTs = null;
        rafId = requestAnimationFrame(stepBars);
      }
    });
  });

  onDestroy(() => {
    unsubAxes?.();
    if (rafId !== null) cancelAnimationFrame(rafId);
  });
</script>

<div class="space-y-4 overflow-y-auto h-full pr-1">
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div>
      <h2 class="serif text-[20px] font-bold text-[#eccf68]">Диагностика в реальном времени</h2>
      <p class="text-[12.5px] text-[var(--text-secondary)]">
        Текущее состояние службы, мыши и датчиков
      </p>
    </div>
    <div class="flex flex-wrap items-center gap-3">
      <BrassToggle
        checked={d?.led_on ?? false}
        label="LED"
        disabled={!d}
        ontoggle={() => store.sendControl('toggle_led')}
      />
      <button type="button" class="btn-secondary" disabled={!d} onclick={() => store.sendControl('next_layer')}>
        Следующий слой
      </button>
      {#if d}
        <button
          type="button"
          class="btn-danger"
          disabled={store.daemonBusy}
          onclick={() => store.haltDaemon()}
        >
          {store.daemonBusy ? 'Остановка...' : 'Остановить демон'}
        </button>
      {/if}
    </div>
  </div>

  {#if !d}
    <section class="panel p-5 flex flex-wrap items-center justify-between gap-3">
      <div class="space-y-1">
        <div class="serif text-[16px] font-bold text-[#febc90]">Демон сейчас не запущен</div>
        <p class="text-[12.5px] text-[var(--text-secondary)]">
          Запустите демон, чтобы видеть статус мыши, активное окно и движение осей. Редактирование и сохранение настроек работают и без него.
        </p>
      </div>
      <button
        type="button"
        class="btn-primary"
        disabled={store.daemonBusy}
        onclick={() => store.launchDaemon()}
      >
        {store.daemonBusy ? 'Запуск...' : 'Запустить демон'}
      </button>
    </section>
  {/if}

  <!-- Status overview -->
  <section class="panel p-4">
    <div class="section-head mb-3">Состояние устройства и профилей</div>
    <div class="grid grid-cols-2 lg:grid-cols-4 gap-3 text-[12.5px]">
      <div class="panel-inset p-3">
        <div class="text-[11px] text-[var(--text-muted)] mb-1.5">USB HID (MI_01)</div>
        <div class="flex items-center gap-2">
          <span class={['hid-dot', { 'is-off': !d?.hid_connected }]}></span>
          <span class="font-semibold" style:color={d?.hid_connected ? '#9be4d9' : '#fff2e8'}>
            {d?.hid_connected ? 'Подключено' : 'Нет связи'}
          </span>
        </div>
      </div>
      <div class="panel-inset p-3">
        <div class="text-[11px] text-[var(--text-muted)] mb-1.5">Экран LCD (MI_00)</div>
        <div class="flex items-center gap-2">
          <span class={['hid-dot', { 'is-warn': !d?.lcd_connected }]}></span>
          <span class="font-semibold" style:color={d?.lcd_connected ? '#9be4d9' : '#febc90'}>
            {d?.lcd_connected ? 'Подключено' : 'Нет связи'}
          </span>
        </div>
      </div>
      <div class="panel-inset p-3">
        <div class="text-[11px] text-[var(--text-muted)] mb-1.5">Активный процесс</div>
        <div class="mono text-[12px] truncate">{d?.active_process ?? '—'}</div>
      </div>
      <div class="panel-inset p-3">
        <div class="text-[11px] text-[var(--text-muted)] mb-1.5">Профиль / слой</div>
        <div class="font-semibold truncate">
          {d ? `${d.profile_name} · ${d.layer_name}` : '—'}
        </div>
      </div>
    </div>

    <div class="grid grid-cols-2 lg:grid-cols-4 gap-3 mt-3 text-[12px]">
      <div class="panel-inset p-3">
        <div class="flex items-center gap-1.5 text-[11px] text-[var(--text-muted)] mb-1">
          <span>HID интервал</span>
          <HelpTip text="Среднее время между пакетами сенсора при движении шайбы (в норме около 16 мс)." />
        </div>
        <div class="mono font-semibold text-[#f3e3cc]">
          {d && d.hid_gap_avg_ms > 0 ? `${d.hid_gap_avg_ms.toFixed(1)} мс` : '—'}
        </div>
      </div>
      <div class="panel-inset p-3">
        <div class="flex items-center gap-1.5 text-[11px] text-[var(--text-muted)] mb-1">
          <span>Пик HID (3с)</span>
          <HelpTip text="Максимальная задержка между пакетами сенсора за последние 3 секунды (в норме до 25 мс)." />
        </div>
        <div
          class="mono font-semibold"
          style:color={d && d.hid_gap_max_ms >= 30 ? '#ffb299' : '#9be4d9'}
        >
          {d && d.hid_gap_max_ms > 0 ? `${d.hid_gap_max_ms.toFixed(1)} мс` : '—'}
        </div>
      </div>
      <div class="panel-inset p-3">
        <div class="flex items-center gap-1.5 text-[11px] text-[var(--text-muted)] mb-1">
          <span>Burst FIFO (3с)</span>
          <HelpTip text="Максимум пакетов, накопившихся в очереди USB за раз (в норме 1–2 пакета)." />
        </div>
        <div class="mono font-semibold text-[#f3e3cc]">
          {d ? `${d.hid_burst_max} пак.` : '—'}
        </div>
      </div>
      <div class="panel-inset p-3">
        <div class="flex items-center gap-1.5 text-[11px] text-[var(--text-muted)] mb-1">
          <span>LCD USB bulk</span>
          <HelpTip text="Время отправки и сжатый размер последнего кадра, переданного на экран мыши." />
        </div>
        <div class="mono font-semibold text-[#f3e3cc]">
          {d && d.lcd_send_ms > 0
            ? `${d.lcd_send_ms.toFixed(1)} мс (${(d.lcd_packet_bytes / 1024).toFixed(1)} КБ)`
            : '—'}
        </div>
      </div>
    </div>

    <div class="flex flex-wrap gap-2 mt-3 pt-3 border-t border-[rgba(130,88,62,0.35)] text-[11.5px]">
      <span class={d?.led_on ? 'badge badge-ok' : 'badge badge-muted'}>
        LED: {d ? (d.led_on ? 'Вкл' : 'Выкл') : '—'}
      </span>
      <span class={d?.lock_rotation ? 'badge badge-danger' : 'badge badge-muted'}>R-LOCK</span>
      <span class={d?.lock_translation ? 'badge badge-danger' : 'badge badge-muted'}>T-LOCK</span>
      <span class={d?.dominant_axis ? 'badge badge-accent' : 'badge badge-muted'}>DOM</span>
      <span class="badge badge-muted mono">
        Silent PWM: {d ? `${Math.round(d.soft_brightness * 100)}%` : '—'}
      </span>
      <span class="badge badge-muted">Режим: {formatIdlePhase(d?.idle_phase)}</span>
    </div>
  </section>

  <!-- 6DoF live bipolar bars -->
  <section class="panel p-4 space-y-2.5">
    <div class="section-head">Отклонение осей 6DoF</div>
    {#each AXES as axis, idx}
      <div class="grid grid-cols-[44px_1fr_64px] items-center gap-3">
        <span class="mono text-[12px] font-bold text-[#eccf68]">{axis}</span>
        <div class="relative h-3.5 rounded-full bg-[#0c0704] border border-[rgba(130,88,62,0.42)] overflow-hidden">
          <div class="absolute inset-y-0 left-1/2 w-px bg-[rgba(236,207,104,0.45)]"></div>
          <div
            bind:this={barEls[idx]}
            class="absolute inset-y-0 rounded-full"
            style="left: 50%; width: 50%; transform-origin: left center; transform: scaleX(0); will-change: transform;"
            style:background={idx < 3 ? '#eccf68' : '#4ea89b'}
          ></div>
        </div>
        <span bind:this={valEls[idx]} class="text-right mono text-[12px] text-[var(--text-secondary)]">
          +0.00
        </span>
      </div>
    {/each}
  </section>

  <!-- Pressed buttons & config path -->
  <section class="panel p-4 space-y-2.5">
    <div class="flex items-center justify-between border-b border-[rgba(130,88,62,0.35)] pb-2">
      <h3 class="serif text-[16px] font-bold text-[#eccf68]">Нажатые кнопки</h3>
      <span class="mono text-[11.5px] text-[var(--text-muted)]">
        {store.pressedButtonIds.length} активных
      </span>
    </div>
    {#if store.pressedButtonIds.length > 0}
      <div class="flex flex-wrap gap-1.5">
        {#each store.pressedButtonIds as btn}
          <span class="badge badge-accent mono">{btn}</span>
        {/each}
      </div>
    {:else}
      <p class="text-[12px] text-[var(--text-muted)]">Нажмите любую кнопку на SpaceMouse для проверки.</p>
    {/if}
    <div class="pt-2 border-t border-[rgba(130,88,62,0.3)] text-[11.5px] text-[var(--text-muted)]">
      Конфиг: <code class="mono text-[var(--text-secondary)]">{store.configPath || '—'}</code>
    </div>
  </section>
</div>
