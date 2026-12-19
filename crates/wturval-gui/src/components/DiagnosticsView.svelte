<script lang="ts">
  import { store } from '../lib/store.svelte';

  const AXES = ['Tx', 'Ty', 'Tz', 'Rx', 'Ry', 'Rz'];
  const d = $derived(store.daemon);
</script>

<div class="space-y-4 overflow-y-auto h-full pr-1">
  <div class="flex flex-wrap items-center justify-between gap-2">
    <div>
      <h2 class="text-[18px] font-semibold">Диагностика в реальном времени</h2>
      <p class="text-[12.5px] text-[var(--text-secondary)]">
        Живые показания wturval-daemon по локальному IPC (127.0.0.1:38413)
      </p>
    </div>
    <div class="flex gap-2">
      <button type="button" class="btn-secondary" disabled={!d} onclick={() => store.sendControl('toggle_led')}>
        Переключить LED
      </button>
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
        <div class="text-[14px] font-semibold text-[#fcd34d]">Демон сейчас не запущен</div>
        <p class="text-[12.5px] text-[var(--text-secondary)]">
          Запустите <code class="font-[var(--font-mono)] text-[var(--text-primary)]">wturval-daemon.exe</code>,
          чтобы видеть статус HID/LCD, активное окно и движение осей. Редактирование и сохранение конфига работают и без него.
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
    <h3 class="text-[14px] font-semibold mb-3">Состояние устройства и профилей</h3>
    <div class="grid grid-cols-2 lg:grid-cols-4 gap-3 text-[12.5px]">
      <div class="panel-inset p-3">
        <div class="text-[11px] text-[var(--text-muted)] mb-1">USB HID (MI_01)</div>
        <span class={d?.hid_connected ? 'badge badge-ok' : 'badge badge-danger'}>
          {d?.hid_connected ? 'Подключено' : 'Нет связи'}
        </span>
      </div>
      <div class="panel-inset p-3">
        <div class="text-[11px] text-[var(--text-muted)] mb-1">Экран LCD (MI_00)</div>
        <span class={d?.lcd_connected ? 'badge badge-ok' : 'badge badge-warn'}>
          {d?.lcd_connected ? 'Подключено' : 'Нет связи'}
        </span>
      </div>
      <div class="panel-inset p-3">
        <div class="text-[11px] text-[var(--text-muted)] mb-1">Активный процесс</div>
        <div class="font-[var(--font-mono)] text-[12px] truncate">{d?.active_process ?? '—'}</div>
      </div>
      <div class="panel-inset p-3">
        <div class="text-[11px] text-[var(--text-muted)] mb-1">Профиль / слой</div>
        <div class="font-medium truncate">
          {d ? `${d.profile_name} · ${d.layer_name}` : '—'}
        </div>
      </div>
    </div>

    <div class="flex flex-wrap gap-2 mt-3 pt-3 border-t border-[var(--border-subtle)] text-[11.5px]">
      <span class={d?.led_on ? 'badge badge-accent' : 'badge badge-muted'}>
        LED: {d ? (d.led_on ? 'Вкл' : 'Выкл') : '—'}
      </span>
      <span class={d?.lock_rotation ? 'badge badge-danger' : 'badge badge-muted'}>R-LOCK</span>
      <span class={d?.lock_translation ? 'badge badge-warn' : 'badge badge-muted'}>T-LOCK</span>
      <span class={d?.dominant_axis ? 'badge badge-accent' : 'badge badge-muted'}>DOM</span>
      <span class="badge badge-muted tabular-nums">
        Silent PWM: {d ? `${Math.round(d.soft_brightness * 100)}%` : '—'}
      </span>
      <span class="badge badge-muted">Режим: {d?.idle_phase ?? '—'}</span>
    </div>
  </section>

  <!-- 6DoF live bipolar bars -->
  <section class="panel p-4 space-y-2.5">
    <h3 class="text-[14px] font-semibold">Отклонение осей 6DoF</h3>
    {#each AXES as axis, idx}
      {@const val = d?.last_axes[idx] ?? 0}
      {@const pct = Math.min(50, Math.abs(val) * 50)}
      <div class="grid grid-cols-[44px_1fr_64px] items-center gap-3">
        <span class="font-[var(--font-mono)] text-[12px] font-semibold text-[var(--accent)]">{axis}</span>
        <div class="relative h-3.5 rounded-full bg-[var(--bg-canvas)] border border-[var(--border-subtle)] overflow-hidden">
          <div class="absolute inset-y-0 left-1/2 w-px bg-[var(--border-strong)]"></div>
          <div
            class="absolute inset-y-0 rounded-full transition-[width,left] duration-75"
            style:left={val >= 0 ? '50%' : `${50 - pct}%`}
            style:width={`${pct}%`}
            style:background={idx < 3 ? 'var(--accent)' : '#818cf8'}
          ></div>
        </div>
        <span class="text-right font-[var(--font-mono)] text-[12px] tabular-nums text-[var(--text-secondary)]">
          {val >= 0 ? `+${val.toFixed(2)}` : val.toFixed(2)}
        </span>
      </div>
    {/each}
  </section>

  <!-- Pressed buttons & config path -->
  <section class="panel p-4 space-y-2.5">
    <div class="flex items-center justify-between">
      <h3 class="text-[14px] font-semibold">Нажатые кнопки</h3>
      <span class="text-[11.5px] text-[var(--text-muted)] tabular-nums">
        {d?.pressed_buttons.length ?? 0} активных
      </span>
    </div>
    {#if d && d.pressed_buttons.length > 0}
      <div class="flex flex-wrap gap-1.5">
        {#each d.pressed_buttons as btn}
          <span class="badge badge-accent font-[var(--font-mono)]">{btn}</span>
        {/each}
      </div>
    {:else}
      <p class="text-[12px] text-[var(--text-muted)]">Нажмите любую кнопку на SpaceMouse, чтобы увидеть её ID.</p>
    {/if}
    <div class="pt-2 border-t border-[var(--border-subtle)] text-[11.5px] text-[var(--text-muted)]">
      Конфиг: <code class="font-[var(--font-mono)] text-[var(--text-secondary)]">{store.configPath || '—'}</code>
    </div>
  </section>
</div>
