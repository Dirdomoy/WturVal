<script lang="ts">
  import { store } from '../lib/store.svelte';
  import type { OutputMode } from '../lib/types';

  const AXIS_LABELS: [string, string][] = [
    ['Tx', 'Влево / Вправо'],
    ['Ty', 'Вверх / Вниз'],
    ['Tz', 'Вперёд / Назад'],
    ['Rx', 'Наклон (Pitch)'],
    ['Ry', 'Крен (Roll)'],
    ['Rz', 'Поворот (Yaw)'],
  ];

  let procDraft = $state('');

  const profile = $derived(store.activeProfile);
  const liveMag = $derived.by(() => {
    const a = store.daemon?.last_axes;
    if (!a) return 0;
    const t = Math.hypot(a[0], a[1], a[2]);
    const r = Math.hypot(a[3], a[4], a[5]);
    return Math.min(1, Math.max(t, r));
  });

  function evalCurve(x: number): number {
    if (!profile) return x;
    const dz = Math.min(0.9, Math.max(0, profile.axis.deadzone));
    if (x <= dz) return 0;
    const norm = Math.min(1, (x - dz) / Math.max(0.001, 1 - dz));
    if (profile.axis.curve.type === 'exponential') {
      return Math.pow(norm, Math.max(0.2, profile.axis.curve.power));
    }
    return norm;
  }

  const curvePath = $derived.by(() => {
    const pts: string[] = [];
    const w = 280;
    const h = 156;
    const padX = 24;
    const padY = 14;
    const steps = 64;
    for (let i = 0; i <= steps; i++) {
      const x = i / steps;
      const y = evalCurve(x);
      const sx = padX + x * (w - padX * 2);
      const sy = h - padY - y * (h - padY * 2);
      pts.push(`${i === 0 ? 'M' : 'L'} ${sx.toFixed(1)} ${sy.toFixed(1)}`);
    }
    return pts.join(' ');
  });

  const dzWidthPx = $derived.by(() => {
    const dz = profile ? Math.min(0.9, Math.max(0, profile.axis.deadzone)) : 0.04;
    return dz * (280 - 48);
  });

  function addProcess(): void {
    if (!profile) return;
    const clean = procDraft.trim();
    if (!clean) return;
    if (!profile.process_names.includes(clean)) {
      profile.process_names.push(clean);
    }
    procDraft = '';
  }

  function removeProcess(idx: number): void {
    if (!profile) return;
    profile.process_names.splice(idx, 1);
  }
</script>

{#if profile}
  <div class="space-y-4 overflow-y-auto h-full pr-1">
    <!-- Profile routing & output mode -->
    <section class="panel p-4 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 class="text-[16px] font-semibold">Профиль и вывод 6DoF</h2>
          <p class="text-[12px] text-[var(--text-secondary)]">
            Автопереключение по имени исполняемого файла активного окна
          </p>
        </div>
        <div class="seg-group">
          {#each [['native3d', 'Native 3D'], ['emulate2d', '2D-эмуляция'], ['disabled', 'Выключено']] as [mode, title]}
            <button
              type="button"
              class="seg-btn"
              class:active={profile.output_mode === mode}
              onclick={() => (profile.output_mode = mode as OutputMode)}
            >
              {title}
            </button>
          {/each}
        </div>
      </div>

      <div class="grid grid-cols-1 lg:grid-cols-[1fr_180px] gap-3">
        <div>
          <label class="field-label" for="proc-add">Процессы (пустой список = глобальный fallback)</label>
          <div class="flex gap-2">
            <input
              id="proc-add"
              class="field flex-1"
              type="text"
              placeholder="Plasticity.exe, blender.exe..."
              bind:value={procDraft}
              onkeydown={(e) => {
                if (e.key === 'Enter') addProcess();
              }}
            />
            <button type="button" class="btn-secondary" onclick={addProcess}>Добавить</button>
          </div>
          {#if profile.process_names.length > 0}
            <div class="flex flex-wrap gap-1.5 mt-2">
              {#each profile.process_names as proc, idx}
                <span class="badge badge-muted gap-1.5">
                  <span class="font-[var(--font-mono)] font-normal">{proc}</span>
                  <button
                    type="button"
                    class="text-[var(--text-muted)] hover:text-[var(--danger)]"
                    aria-label={`Удалить ${proc}`}
                    onclick={() => removeProcess(idx)}
                  >
                    ×
                  </button>
                </span>
              {/each}
            </div>
          {/if}
        </div>

        <div>
          <label class="field-label" for="udp-port">UDP-порт (пусто = авто)</label>
          <input
            id="udp-port"
            class="field tabular-nums"
            type="number"
            min="1024"
            max="65535"
            placeholder="Авто"
            disabled={profile.output_mode !== 'native3d'}
            value={profile.udp_port ?? ''}
            oninput={(e) => {
              const raw = (e.currentTarget as HTMLInputElement).value.trim();
              profile.udp_port = raw ? Number(raw) : null;
            }}
          />
        </div>
      </div>
    </section>

    <!-- Response curve & global controls -->
    <div class="grid grid-cols-1 lg:grid-cols-[312px_1fr] gap-4">
      <section class="panel p-4 flex flex-col gap-2">
        <div class="flex items-center justify-between">
          <h3 class="text-[14px] font-semibold">Кривая отклика</h3>
          <span class="text-[11px] text-[var(--text-muted)] tabular-nums">
            Вход: {Math.round(liveMag * 100)}%
          </span>
        </div>
        <div class="panel-inset p-1 flex items-center justify-center">
          <svg viewBox="0 0 280 156" class="w-full h-auto" role="img" aria-label="График кривой отклика 6DoF">
            <!-- Axes box -->
            <rect x="24" y="14" width="232" height="128" fill="none" stroke="#252c39" stroke-width="1" />
            <!-- Deadzone band -->
            <rect x="24" y="14" width={dzWidthPx} height="128" fill="rgba(245, 158, 11, 0.12)" />
            <!-- Linear reference -->
            <line x1="24" y1="142" x2="256" y2="14" stroke="#2f3747" stroke-dasharray="3 3" stroke-width="1" />
            <!-- Active response curve -->
            <path d={curvePath} fill="none" stroke="#38bdf8" stroke-width="2.2" stroke-linecap="round" />
            <!-- Live input dot -->
            {#if liveMag > 0.005}
              <circle
                cx={24 + liveMag * 232}
                cy={142 - evalCurve(liveMag) * 128}
                r="4.2"
                fill="#22c55e"
                stroke="#0b1410"
                stroke-width="1.2"
              />
            {/if}
            <text x="24" y="153" fill="#64748b" font-size="9">0</text>
            <text x="256" y="153" text-anchor="end" fill="#64748b" font-size="9">100%</text>
          </svg>
        </div>
        <p class="text-[11px] text-[var(--text-muted)]">
          Изотропный векторный расчёт: диагональные движения сохраняют точный угол без «залипания» к осям.
        </p>
      </section>

      <section class="panel p-4 space-y-3.5">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div>
            <div class="flex justify-between text-[12px] mb-1">
              <span class="text-[var(--text-secondary)]">Общая скорость</span>
              <span class="tabular-nums font-medium">{profile.axis.global_speed.toFixed(2)}×</span>
            </div>
            <input
              type="range"
              class="w-full"
              min="0.1"
              max="3"
              step="0.05"
              bind:value={profile.axis.global_speed}
              oninput={() => store.schedulePreview(80)}
            />
          </div>

          <div>
            <div class="flex justify-between text-[12px] mb-1">
              <span class="text-[var(--text-secondary)]">Мёртвая зона</span>
              <span class="tabular-nums font-medium">{Math.round(profile.axis.deadzone * 100)}%</span>
            </div>
            <input
              type="range"
              class="w-full"
              min="0"
              max="0.3"
              step="0.01"
              bind:value={profile.axis.deadzone}
            />
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-4 pt-1">
          <div class="seg-group">
            <button
              type="button"
              class="seg-btn"
              class:active={profile.axis.curve.type === 'linear'}
              onclick={() => (profile.axis.curve = { type: 'linear' })}
            >
              Линейная
            </button>
            <button
              type="button"
              class="seg-btn"
              class:active={profile.axis.curve.type === 'exponential'}
              onclick={() => (profile.axis.curve = { type: 'exponential', power: 1.5 })}
            >
              Экспонента
            </button>
          </div>

          {#if profile.axis.curve.type === 'exponential'}
            <div class="flex-1 min-w-[160px]">
              <div class="flex justify-between text-[12px] mb-1">
                <span class="text-[var(--text-secondary)]">Степень (Power)</span>
                <span class="tabular-nums font-medium">{profile.axis.curve.power.toFixed(2)}</span>
              </div>
              <input
                type="range"
                class="w-full"
                min="0.5"
                max="3.5"
                step="0.05"
                bind:value={profile.axis.curve.power}
              />
            </div>
          {/if}
        </div>

        <div class="flex flex-wrap gap-5 pt-2 border-t border-[var(--border-subtle)] text-[12.5px]">
          <label class="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              bind:checked={profile.axis.lock_rotation}
              onchange={() => store.schedulePreview(60)}
            />
            <span>Блок вращения (R-LOCK)</span>
          </label>
          <label class="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              bind:checked={profile.axis.lock_translation}
              onchange={() => store.schedulePreview(60)}
            />
            <span>Блок перемещения (T-LOCK)</span>
          </label>
          <label class="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              bind:checked={profile.axis.dominant_axis}
              onchange={() => store.schedulePreview(60)}
            />
            <span>Доминантная ось (DOM)</span>
          </label>
        </div>
      </section>
    </div>

    <!-- Per-axis sensitivity and inversion -->
    <section class="panel p-4">
      <h3 class="text-[14px] font-semibold mb-3">Чувствительность и инверсия по осям</h3>
      <div class="divide-y divide-[var(--border-subtle)]">
        {#each AXIS_LABELS as [code, desc], idx}
          <div class="py-2.5 grid grid-cols-[54px_150px_1fr_56px_94px] items-center gap-3">
            <span class="font-[var(--font-mono)] text-[12.5px] font-semibold text-[var(--accent)]">{code}</span>
            <span class="text-[12px] text-[var(--text-secondary)]">{desc}</span>
            <input
              type="range"
              min="0"
              max="3"
              step="0.05"
              bind:value={profile.axis.sensitivity[idx]}
            />
            <span class="text-[12px] text-right tabular-nums">
              {profile.axis.sensitivity[idx].toFixed(2)}×
            </span>
            <label class="flex items-center justify-end gap-2 cursor-pointer text-[12px] text-[var(--text-secondary)]">
              <input type="checkbox" bind:checked={profile.axis.invert[idx]} />
              <span>Инверт</span>
            </label>
          </div>
        {/each}
      </div>
    </section>
  </div>
{/if}
