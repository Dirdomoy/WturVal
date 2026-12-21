<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import BrassToggle from './BrassToggle.svelte';
  import HelpTip from './HelpTip.svelte';
  import { store } from '../lib/store.svelte';
  import type { OutputMode } from '../lib/types';

  const AXIS_LABELS: [string, string][] = [
    ['Tx', 'Влево / Вправо'],
    ['Ty', 'Вверх / Вниз'],
    ['Tz', 'Вперёд / Назад'],
    ['Rx', 'Наклон вперёд / назад'],
    ['Ry', 'Крен влево / вправо'],
    ['Rz', 'Поворот вокруг оси'],
  ];

  let procDraft = $state('');

  const profile = $derived(store.activeProfile);

  let dotEl = $state<SVGCircleElement | null>(null);
  let magTextEl = $state<HTMLSpanElement | null>(null);
  let displayMag = 0;
  let lastMagText = '';
  let targetMag = 0;
  let rafId: number | null = null;
  let lastTs: number | null = null;
  let unsubAxes: (() => void) | null = null;

  function stepDot(ts: number): void {
    const dt = lastTs === null ? 1 / 60 : Math.min(0.05, Math.max(0.001, (ts - lastTs) / 1000));
    lastTs = ts;
    const alpha = 1 - Math.exp(-20 * dt);

    displayMag += (targetMag - displayMag) * alpha;
    if (Math.abs(targetMag - displayMag) < 0.0015) {
      displayMag = targetMag;
    }
    const magStr = `Вход: ${Math.round(displayMag * 100)}%`;
    if (magTextEl && magStr !== lastMagText) {
      lastMagText = magStr;
      magTextEl.textContent = magStr;
    }
    if (dotEl) {
      if (displayMag > 0.005) {
        const x = 24 + displayMag * 232;
        const y = 142 - evalCurve(displayMag) * 128;
        dotEl.style.opacity = '1';
        dotEl.style.transform = `translate(${x.toFixed(2)}px, ${y.toFixed(2)}px)`;
      } else {
        dotEl.style.opacity = '0';
      }
    }
    if (Math.abs(targetMag - displayMag) >= 0.0015) {
      rafId = requestAnimationFrame(stepDot);
    } else {
      rafId = null;
      lastTs = null;
    }
  }

  $effect(() => {
    if (store.guiActive && rafId === null) {
      lastTs = null;
      rafId = requestAnimationFrame(stepDot);
    }
  });

  onMount(() => {
    unsubAxes = store.onAxes((a) => {
      const t = Math.hypot(a[0], a[1], a[2]);
      const r = Math.hypot(a[3], a[4], a[5]);
      targetMag = Math.min(1, Math.max(t, r));
      if (store.shouldAnimateAxes() && rafId === null) {
        lastTs = null;
        rafId = requestAnimationFrame(stepDot);
      }
    });
  });

  onDestroy(() => {
    unsubAxes?.();
    if (rafId !== null) cancelAnimationFrame(rafId);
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
          <h2 class="serif text-[18px] font-bold text-[#eccf68]">Секстант 6DoF · {profile.name}</h2>
          <p class="text-[12px] text-[var(--text-secondary)]">
            Скорость, плавность и поведение шайбы для выбранной программы
          </p>
        </div>
        <div class="flex items-center gap-2">
          <div class="seg-group">
            {#each [['native3d', '3D-режим'], ['emulate2d', '2D-скролл'], ['disabled', 'Выключено']] as [mode, title]}
              <button
                type="button"
                class={['seg-btn', { active: profile.output_mode === mode }]}
                onclick={() => (profile.output_mode = mode as OutputMode)}
              >
                {title}
              </button>
            {/each}
          </div>
          <HelpTip text="3D-режим — полное вращение и перемещение камеры в 3D-программах.&#10;2D-скролл — шайба работает как прокрутка в обычных окнах и браузере.&#10;Выключено — движение шайбы игнорируется, кнопки продолжают работать." />
        </div>
      </div>

      <div class="grid grid-cols-1 lg:grid-cols-[1fr_180px] gap-3">
        <div>
          <div class="flex items-center gap-1.5 mb-1">
            <label class="field-label mb-0" for="proc-add">Программы для профиля</label>
            <HelpTip text="Профиль включается сам при переходе в указанную программу (например, blender.exe). Если список пуст — профиль работает для всех остальных окон." />
          </div>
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
                  <span class="mono font-normal">{proc}</span>
                  <button
                    type="button"
                    class="text-[var(--text-muted)] hover:text-[#ffb299]"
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
          <div class="flex items-center gap-1.5 mb-1">
            <label class="field-label mb-0" for="udp-port">Порт плагина</label>
            <HelpTip text="Локальный порт для связи с 3D-программой. Оставьте пустым — подбирается автоматически." />
          </div>
          <input
            id="udp-port"
            class="field mono"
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

    <!-- Response curve & global controls (isotropic 3D vector curve preserves diagonal angle) -->
    <div class="grid grid-cols-1 lg:grid-cols-[312px_1fr] gap-4">
      <section class="panel p-4 flex flex-col gap-2">
        <div class="flex items-center justify-between">
          <span class="inline-flex items-center gap-1.5">
            <h3 class="serif text-[16px] font-bold text-[#eccf68]">Кривая отклика</h3>
            <HelpTip text="Показывает, как сила отклонения шайбы (внизу) превращается в скорость камеры (слева). Плавный изгиб в начале делает микродвижения точнее." />
          </span>
          <span bind:this={magTextEl} class="mono text-[11px] text-[#9be4d9]">
            Вход: 0%
          </span>
        </div>
        <div class="panel-inset p-1 flex items-center justify-center">
          <svg viewBox="0 0 280 156" class="w-full h-auto" role="img" aria-label="График кривой отклика 6DoF">
            <rect x="24" y="14" width="232" height="128" fill="none" stroke="rgba(130, 88, 62, 0.42)" stroke-width="1" />
            <rect x="24" y="14" width={dzWidthPx} height="128" fill="rgba(147, 43, 53, 0.24)" />
            <line x1="24" y1="142" x2="256" y2="14" stroke="rgba(254, 188, 144, 0.28)" stroke-dasharray="3 3" stroke-width="1" />
            <path d={curvePath} fill="none" stroke="#eccf68" stroke-width="2.2" stroke-linecap="round" />
            <circle
              bind:this={dotEl}
              cx="0"
              cy="0"
              r="4.5"
              fill="#4ea89b"
              stroke="#0c0704"
              stroke-width="1.2"
              style="opacity: 0; transform-box: view-box; will-change: transform;"
            />
            <text x="24" y="153" fill="#988068" font-size="9">0</text>
            <text x="256" y="153" text-anchor="end" fill="#988068" font-size="9">100%</text>
          </svg>
        </div>
        <p class="text-[11px] text-[var(--text-muted)]">
          Показывает, насколько быстро движется камера при лёгком и сильном отклонении шайбы.
        </p>
      </section>

      <section class="panel p-4 space-y-4">
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div>
            <div class="flex justify-between text-[12px] mb-1">
              <span class="inline-flex items-center gap-1.5 text-[var(--text-secondary)]">
                <span>Общая скорость</span>
                <HelpTip text="Общий множитель скорости камеры. Увеличьте, если камера кажется медленной, или уменьшите для более точной работы." />
              </span>
              <span class="mono text-[#eccf68]">{profile.axis.global_speed.toFixed(2)}×</span>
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
              <span class="inline-flex items-center gap-1.5 text-[var(--text-secondary)]">
                <span>Мёртвая зона</span>
                <HelpTip text="Небольшая зона в центре шайбы, которая игнорируется. Помогает убрать случайные сдвиги камеры, когда рука просто лежит на шайбе." />
              </span>
              <span class="mono text-[#febc90]">{Math.round(profile.axis.deadzone * 100)}%</span>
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
          <div class="inline-flex items-center gap-2">
            <div class="seg-group">
              <button
                type="button"
                class={['seg-btn', { active: profile.axis.curve.type === 'linear' }]}
                onclick={() => (profile.axis.curve = { type: 'linear' })}
              >
                Линейная
              </button>
              <button
                type="button"
                class={['seg-btn', { active: profile.axis.curve.type === 'exponential' }]}
                onclick={() => (profile.axis.curve = { type: 'exponential', power: 1.5 })}
              >
                Плавный старт
              </button>
            </div>
            <HelpTip text="Линейная — скорость растёт равномерно.&#10;Плавный старт — в начале хода камера движется медленно и точно, а при сильном наклоне заметно ускоряется." />
          </div>

          {#if profile.axis.curve.type === 'exponential'}
            <div class="flex-1 min-w-[160px]">
              <div class="flex justify-between text-[12px] mb-1">
                <span class="inline-flex items-center gap-1.5 text-[var(--text-secondary)]">
                  <span>Плавность ускорения</span>
                  <HelpTip text="Меняет форму кривой на графике слева:&#10;• 1.0 — без ускорения (ровно);&#10;• 1.5–2.5 — точные микродвижения в начале и быстрый разгон при сильном наклоне;&#10;• ниже 1.0 — резкий отклик с самого лёгкого касания." />
                </span>
                <span class="mono">{profile.axis.curve.power.toFixed(2)}</span>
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

        <div class="flex flex-wrap gap-6 pt-3 border-t border-[rgba(130,88,62,0.35)]">
          <div class="inline-flex items-center gap-1.5">
            <BrassToggle
              checked={profile.axis.lock_rotation}
              label="Блок вращения"
              ontoggle={(next) => {
                profile.axis.lock_rotation = next;
                store.schedulePreview(60);
              }}
            />
            <HelpTip text="Отключает повороты камеры — шайба будет только сдвигать и приближать сцену." />
          </div>
          <div class="inline-flex items-center gap-1.5">
            <BrassToggle
              checked={profile.axis.lock_translation}
              label="Блок сдвига"
              ontoggle={(next) => {
                profile.axis.lock_translation = next;
                store.schedulePreview(60);
              }}
            />
            <HelpTip text="Отключает перемещение и приближение — шайба будет только вращать объект." />
          </div>
          <div class="inline-flex items-center gap-1.5">
            <BrassToggle
              checked={profile.axis.dominant_axis}
              label="Только 1 ось"
              ontoggle={(next) => {
                profile.axis.dominant_axis = next;
                store.schedulePreview(60);
              }}
            />
            <HelpTip text="Камера движется только в одном направлении, куда вы сильнее всего отклонили шайбу — удобно для ровного сдвига без случайного наклона." />
          </div>
        </div>
      </section>
    </div>

    <!-- Per-axis sensitivity and inversion -->
    <section class="panel p-4">
      <div class="section-head mb-2 flex items-center gap-1.5">
        <span>Чувствительность и инверсия по осям</span>
        <HelpTip text="Тонкая настройка скорости для каждого движения отдельно. Галочка «Инверсия» меняет направление оси на противоположное." />
      </div>
      <div class="divide-y divide-[rgba(130,88,62,0.28)]">
        {#each AXIS_LABELS as [code, desc], idx}
          <div class="py-2.5 grid grid-cols-[54px_150px_1fr_56px_94px] items-center gap-3">
            <span class="mono text-[12.5px] font-bold text-[#eccf68]">{code}</span>
            <span class="text-[12px] text-[var(--text-secondary)]">{desc}</span>
            <input
              type="range"
              min="0"
              max="3"
              step="0.05"
              bind:value={profile.axis.sensitivity[idx]}
            />
            <span class="mono text-[12px] text-right">
              {profile.axis.sensitivity[idx].toFixed(2)}×
            </span>
            <label class="flex items-center justify-end gap-2 cursor-pointer text-[12px] text-[var(--text-secondary)]">
              <input type="checkbox" bind:checked={profile.axis.invert[idx]} />
              <span>Инверсия</span>
            </label>
          </div>
        {/each}
      </div>
    </section>
  </div>
{/if}
