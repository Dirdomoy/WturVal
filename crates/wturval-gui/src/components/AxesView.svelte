<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import BrassToggle from './BrassToggle.svelte';
  import HelpTip from './HelpTip.svelte';
  import { t } from '../lib/i18n.svelte';
  import { store } from '../lib/store.svelte';
  import type { OutputMode } from '../lib/types';

  const AXIS_DEFS = [
    { code: 'Tx', key: 'axisTx' },
    { code: 'Ty', key: 'axisTy' },
    { code: 'Tz', key: 'axisTz' },
    { code: 'Rx', key: 'axisRx' },
    { code: 'Ry', key: 'axisRy' },
    { code: 'Rz', key: 'axisRz' },
  ] as const;

  const SVG_W = 280;
  const SVG_H = 156;
  const PAD_X = 24;
  const PAD_Y = 14;
  const PLOT_W = SVG_W - PAD_X * 2;
  const PLOT_H = SVG_H - PAD_Y * 2;
  const MAX_CUSTOM_POINTS = 8;
  const DEFAULT_CUSTOM_POINTS: [number, number][] = [
    [0.3, 0.14],
    [0.7, 0.52],
  ];

  let procDraft = $state('');
  let lastCustomPoints: [number, number][] | null = null;
  let svgEl = $state<SVGSVGElement | null>(null);
  let dragIdx = $state<number | null>(null);

  const profile = $derived(store.activeProfile);
  const effectiveAxis = $derived(profile ? store.resolveAxisConfig(profile) : null);
  const curveInherited = $derived(Boolean(profile && !store.isGlobalProfile && profile.inherit_curve));
  const axesInherited = $derived(Boolean(profile && !store.isGlobalProfile && profile.inherit_axes));

  let dotEl = $state<SVGCircleElement | null>(null);
  let magTextEl = $state<HTMLSpanElement | null>(null);
  let displayMag = 0;
  let lastMagText = '';
  let targetMag = 0;
  let rafId: number | null = null;
  let lastTs: number | null = null;
  let unsubAxes: (() => void) | null = null;

  function round2(n: number): number {
    return Math.round(n * 100) / 100;
  }

  function evalCustomCurve(u: number, rawPoints: readonly [number, number][]): number {
    if (!Number.isFinite(u) || u <= 0) return 0;
    if (u >= 1) return 1;

    const interior: [number, number][] = [];
    for (const p of rawPoints) {
      if (interior.length >= MAX_CUSTOM_POINTS) break;
      if (Number.isFinite(p[0]) && Number.isFinite(p[1])) {
        interior.push([
          Math.max(0.01, Math.min(0.99, p[0])),
          Math.max(0, Math.min(1, p[1])),
        ]);
      }
    }
    interior.sort((a, b) => a[0] - b[0]);

    const xs: number[] = [0];
    const ys: number[] = [0];
    for (const [px, py] of interior) {
      if (px - xs[xs.length - 1] >= 0.005 && 1 - px >= 0.005) {
        xs.push(px);
        ys.push(py);
      }
    }
    xs.push(1);
    ys.push(1);

    const n = xs.length;
    if (n === 2) return u;

    const d = new Array<number>(n - 1);
    for (let k = 0; k < n - 1; k++) {
      d[k] = (ys[k + 1] - ys[k]) / (xs[k + 1] - xs[k]);
    }

    const m = new Array<number>(n);
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for (let k = 1; k < n - 1; k++) {
      m[k] = d[k - 1] * d[k] <= 0 ? 0 : 0.5 * (d[k - 1] + d[k]);
    }
    for (let k = 0; k < n - 1; k++) {
      if (Math.abs(d[k]) < 1e-6) {
        m[k] = 0;
        m[k + 1] = 0;
      } else {
        const a = m[k] / d[k];
        const b = m[k + 1] / d[k];
        const sq = a * a + b * b;
        if (sq > 9) {
          const tau = 3 / Math.sqrt(sq);
          m[k] = tau * a * d[k];
          m[k + 1] = tau * b * d[k];
        }
      }
    }

    let seg = n - 2;
    for (let k = 0; k < n - 1; k++) {
      if (u <= xs[k + 1]) {
        seg = k;
        break;
      }
    }
    const h = xs[seg + 1] - xs[seg];
    const s = Math.max(0, Math.min(1, (u - xs[seg]) / h));
    const s2 = s * s;
    const s3 = s2 * s;
    const val =
      (2 * s3 - 3 * s2 + 1) * ys[seg] +
      (s3 - 2 * s2 + s) * h * m[seg] +
      (-2 * s3 + 3 * s2) * ys[seg + 1] +
      (s3 - s2) * h * m[seg + 1];
    return Math.max(0, Math.min(1, val));
  }

  function stepDot(ts: number): void {
    const dt = lastTs === null ? 1 / 60 : Math.min(0.05, Math.max(0.001, (ts - lastTs) / 1000));
    lastTs = ts;
    const alpha = 1 - Math.exp(-20 * dt);

    displayMag += (targetMag - displayMag) * alpha;
    if (Math.abs(targetMag - displayMag) < 0.0015) {
      displayMag = targetMag;
    }
    const magStr = t('inputPct', { pct: Math.round(displayMag * 100) });
    if (magTextEl && magStr !== lastMagText) {
      lastMagText = magStr;
      magTextEl.textContent = magStr;
    }
    if (dotEl) {
      if (displayMag > 0.005) {
        const x = PAD_X + displayMag * PLOT_W;
        const y = SVG_H - PAD_Y - evalCurve(displayMag) * PLOT_H;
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
      const tLen = Math.hypot(a[0], a[1], a[2]);
      const rLen = Math.hypot(a[3], a[4], a[5]);
      targetMag = Math.min(1, Math.max(tLen, rLen));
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
    if (!effectiveAxis) return x;
    const dz = Math.min(0.9, Math.max(0, effectiveAxis.deadzone));
    if (x <= dz) return 0;
    const norm = Math.min(1, (x - dz) / Math.max(0.001, 1 - dz));
    if (effectiveAxis.curve.type === 'exponential') {
      return Math.pow(norm, Math.max(0.2, effectiveAxis.curve.power));
    }
    if (effectiveAxis.curve.type === 'custom') {
      return evalCustomCurve(norm, effectiveAxis.curve.points);
    }
    return norm;
  }

  const dzRatio = $derived(effectiveAxis ? Math.min(0.9, Math.max(0, effectiveAxis.deadzone)) : 0.04);
  const dzWidthPx = $derived(dzRatio * PLOT_W);

  const curvePath = $derived.by(() => {
    const pts: string[] = [];
    const steps = 72;
    for (let i = 0; i <= steps; i++) {
      const x = i / steps;
      const y = evalCurve(x);
      const sx = PAD_X + x * PLOT_W;
      const sy = SVG_H - PAD_Y - y * PLOT_H;
      pts.push(`${i === 0 ? 'M' : 'L'} ${sx.toFixed(1)} ${sy.toFixed(1)}`);
    }
    return pts.join(' ');
  });

  function pointToSvg(px: number, py: number): { sx: number; sy: number } {
    const activeX = dzRatio + px * (1 - dzRatio);
    return {
      sx: PAD_X + activeX * PLOT_W,
      sy: SVG_H - PAD_Y - py * PLOT_H,
    };
  }

  function svgClientToPlot(clientX: number, clientY: number): [number, number] | null {
    if (!svgEl) return null;
    const rect = svgEl.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    const vx = ((clientX - rect.left) / rect.width) * SVG_W;
    const vy = ((clientY - rect.top) / rect.height) * SVG_H;
    const activeStart = PAD_X + dzRatio * PLOT_W;
    const activeW = Math.max(1, (1 - dzRatio) * PLOT_W);
    const px = Math.max(0.02, Math.min(0.98, (vx - activeStart) / activeW));
    const py = Math.max(0, Math.min(1, (SVG_H - PAD_Y - vy) / PLOT_H));
    return [round2(px), round2(py)];
  }

  function selectCurveMode(mode: 'linear' | 'exponential' | 'custom'): void {
    if (!profile) return;
    if (profile.axis.curve.type === 'custom') {
      lastCustomPoints = profile.axis.curve.points.map(([x, y]) => [x, y]);
    }
    if (mode === 'linear') {
      profile.axis.curve = { type: 'linear' };
    } else if (mode === 'exponential') {
      profile.axis.curve = { type: 'exponential', power: 1.5 };
    } else {
      let seed: [number, number][];
      if (lastCustomPoints && lastCustomPoints.length > 0) {
        seed = lastCustomPoints.map(([x, y]) => [x, y]);
      } else if (profile.axis.curve.type === 'exponential') {
        const p = profile.axis.curve.power;
        seed = [
          [0.35, round2(Math.pow(0.35, p))],
          [0.7, round2(Math.pow(0.7, p))],
        ];
      } else {
        seed = [
          [0.33, 0.33],
          [0.67, 0.67],
        ];
      }
      profile.axis.curve = { type: 'custom', points: seed };
    }
  }

  function resetCustomPoints(): void {
    if (!profile || profile.axis.curve.type !== 'custom') return;
    const fresh: [number, number][] = DEFAULT_CUSTOM_POINTS.map(([x, y]) => [x, y]);
    profile.axis.curve.points = fresh;
    lastCustomPoints = fresh.map(([x, y]) => [x, y]);
  }

  function removeCustomPoint(idx: number): void {
    if (!profile || profile.axis.curve.type !== 'custom') return;
    profile.axis.curve.points.splice(idx, 1);
    dragIdx = null;
  }

  function onHandlePointerDown(idx: number, e: PointerEvent): void {
    if (e.button !== 0 || !profile || profile.axis.curve.type !== 'custom') return;
    e.stopPropagation();
    dragIdx = idx;
    svgEl?.setPointerCapture?.(e.pointerId);
  }

  function toggleInheritCurve(next: boolean): void {
    if (!profile || store.isGlobalProfile) return;
    const g = store.globalProfile?.axis;
    if (!next && g) {
      profile.axis.deadzone = g.deadzone;
      profile.axis.curve = structuredClone($state.snapshot(g.curve));
    }
    profile.inherit_curve = next;
  }

  function toggleInheritAxes(next: boolean): void {
    if (!profile || store.isGlobalProfile) return;
    const g = store.globalProfile?.axis;
    if (!next && g) {
      profile.axis.global_speed = g.global_speed;
      profile.axis.sensitivity = [...g.sensitivity] as [number, number, number, number, number, number];
      profile.axis.invert = [...g.invert] as [boolean, boolean, boolean, boolean, boolean, boolean];
      profile.axis.dominant_axis = g.dominant_axis;
      profile.axis.lock_rotation = g.lock_rotation;
      profile.axis.lock_translation = g.lock_translation;
    }
    profile.inherit_axes = next;
    store.schedulePreview(60);
  }

  function onPlotPointerDown(e: PointerEvent): void {
    if (curveInherited) return;
    if (e.button !== 0 || !profile || profile.axis.curve.type !== 'custom') return;
    if (profile.axis.curve.points.length >= MAX_CUSTOM_POINTS) return;
    const pt = svgClientToPlot(e.clientX, e.clientY);
    if (!pt) return;
    const pts = profile.axis.curve.points;
    if (pts.some(([px]) => Math.abs(px - pt[0]) < 0.025)) return;
    pts.push(pt);
    pts.sort((a, b) => a[0] - b[0]);
    const newIdx = pts.findIndex(([px, py]) => px === pt[0] && py === pt[1]);
    dragIdx = newIdx >= 0 ? newIdx : null;
    if (dragIdx !== null) {
      svgEl?.setPointerCapture?.(e.pointerId);
    }
  }

  function onSvgPointerMove(e: PointerEvent): void {
    if (dragIdx === null || !profile || profile.axis.curve.type !== 'custom') return;
    const pt = svgClientToPlot(e.clientX, e.clientY);
    if (!pt) return;
    const pts = profile.axis.curve.points;
    if (dragIdx < 0 || dragIdx >= pts.length) return;
    const prevX = dragIdx > 0 ? pts[dragIdx - 1][0] + 0.02 : 0.02;
    const nextX = dragIdx < pts.length - 1 ? pts[dragIdx + 1][0] - 0.02 : 0.98;
    const clampedX = round2(Math.max(prevX, Math.min(nextX, pt[0])));
    pts[dragIdx] = [clampedX, pt[1]];
  }

  function onSvgPointerUp(e: PointerEvent): void {
    if (dragIdx === null) return;
    dragIdx = null;
    if (svgEl?.hasPointerCapture?.(e.pointerId)) {
      svgEl.releasePointerCapture(e.pointerId);
    }
  }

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

{#if profile && effectiveAxis}
  <div class="space-y-4 overflow-y-auto h-full pr-1">
    <!-- Profile routing & output mode -->
    <section class="panel p-4 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 class="serif text-[18px] font-bold text-[#eccf68]">
            {t('sextantTitle', { name: profile.name })}
          </h2>
          <p class="text-[12px] text-[var(--text-secondary)]">
            {store.isGlobalProfile ? t('globalProfileDesc') : t('sextantSubtitle')}
          </p>
        </div>
        <div class="flex items-center gap-2">
          <div class="seg-group">
            {#each [['native3d', t('mode3d')], ['emulate2d', t('mode2d')], ['disabled', t('modeDisabled')]] as [mode, title]}
              <button
                type="button"
                class={['seg-btn', { active: profile.output_mode === mode }]}
                onclick={() => (profile.output_mode = mode as OutputMode)}
              >
                {title}
              </button>
            {/each}
          </div>
          <HelpTip text={t('modeHelp')} />
        </div>
      </div>

      {#if !store.isGlobalProfile}
        <div class="grid grid-cols-1 lg:grid-cols-[1fr_180px] gap-3">
          <div>
            <div class="flex items-center gap-1.5 mb-1">
              <label class="field-label mb-0" for="proc-add">{t('profileAppsLabel')}</label>
              <HelpTip text={t('profileAppsHelp')} />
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
              <button type="button" class="btn-secondary" onclick={addProcess}>{t('add')}</button>
            </div>
            {#if profile.process_names.length > 0}
              <div class="flex flex-wrap gap-1.5 mt-2">
                {#each profile.process_names as proc, idx}
                  <span class="badge badge-muted gap-1.5">
                    <span class="mono font-normal">{proc}</span>
                    <button
                      type="button"
                      class="text-[var(--text-muted)] hover:text-[#ffb299]"
                      aria-label={t('removeItemAria', { name: proc })}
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
              <label class="field-label mb-0" for="udp-port">{t('pluginPortLabel')}</label>
              <HelpTip text={t('pluginPortHelp')} />
            </div>
            <input
              id="udp-port"
              class="field mono"
              type="number"
              min="1024"
              max="65535"
              placeholder={t('auto')}
              disabled={profile.output_mode !== 'native3d'}
              value={profile.udp_port ?? ''}
              oninput={(e) => {
                const raw = (e.currentTarget as HTMLInputElement).value.trim();
                profile.udp_port = raw ? Number(raw) : null;
              }}
            />
          </div>
        </div>
      {/if}
    </section>

    <!-- Response curve & global controls (isotropic 3D vector curve preserves diagonal angle) -->
    <div class="grid grid-cols-1 lg:grid-cols-[312px_1fr] gap-4">
      <section class="panel p-4 flex flex-col gap-2">
        <div class="flex items-center justify-between gap-2">
          <span class="inline-flex items-center gap-1.5">
            <h3 class="serif text-[16px] font-bold text-[#eccf68]">{t('responseCurveTitle')}</h3>
            <HelpTip text={t('responseCurveHelp')} />
          </span>
          {#if !curveInherited && effectiveAxis.curve.type === 'custom' && dragIdx !== null && effectiveAxis.curve.points[dragIdx]}
            {@const pt = effectiveAxis.curve.points[dragIdx]}
            <span class="mono text-[11px] text-[#eccf68]">
              {Math.round(pt[0] * 100)}% → {Math.round(pt[1] * 100)}%
            </span>
          {:else}
            <span bind:this={magTextEl} class="mono text-[11px] text-[#9be4d9]">
              {t('inputPct', { pct: 0 })}
            </span>
          {/if}
        </div>
        <div class="panel-inset p-1 flex items-center justify-center">
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <svg
            bind:this={svgEl}
            viewBox="0 0 280 156"
            class={['w-full h-auto select-none', { 'cursor-crosshair': !curveInherited && effectiveAxis.curve.type === 'custom' }]}
            role="img"
            aria-label={t('curveChartAria')}
            onpointerdown={onPlotPointerDown}
            onpointermove={onSvgPointerMove}
            onpointerup={onSvgPointerUp}
            onpointercancel={onSvgPointerUp}
          >
            <rect x="24" y="14" width="232" height="128" fill="none" stroke="rgba(130, 88, 62, 0.42)" stroke-width="1" />
            {#if effectiveAxis.curve.type === 'custom'}
              {#each [0.25, 0.5, 0.75] as frac}
                {@const gx = PAD_X + (dzRatio + frac * (1 - dzRatio)) * PLOT_W}
                {@const gy = SVG_H - PAD_Y - frac * PLOT_H}
                <line x1={gx.toFixed(1)} y1="14" x2={gx.toFixed(1)} y2="142" stroke="rgba(130, 88, 62, 0.22)" stroke-width="0.8" />
                <line x1="24" y1={gy.toFixed(1)} x2="256" y2={gy.toFixed(1)} stroke="rgba(130, 88, 62, 0.22)" stroke-width="0.8" />
              {/each}
            {/if}
            <rect x="24" y="14" width={dzWidthPx} height="128" fill="rgba(147, 43, 53, 0.24)" />
            <line x1="24" y1="142" x2="256" y2="14" stroke="rgba(254, 188, 144, 0.28)" stroke-dasharray="3 3" stroke-width="1" />
            <path d={curvePath} fill="none" stroke="#eccf68" stroke-width="2.2" stroke-linecap="round" />

            {#if effectiveAxis.curve.type === 'custom'}
              <!-- Fixed endpoints -->
              <circle cx={PAD_X + dzWidthPx} cy="142" r="3" fill="#82583e" stroke="#eccf68" stroke-width="1" />
              <circle cx="256" cy="14" r="3" fill="#82583e" stroke="#eccf68" stroke-width="1" />

              {#each effectiveAxis.curve.points as pt, idx}
                {@const pos = pointToSvg(pt[0], pt[1])}
                <g
                  class={curveInherited ? 'pointer-events-none opacity-60' : 'cursor-grab active:cursor-grabbing'}
                  role="button"
                  tabindex="-1"
                  aria-label={`Point ${idx + 1}`}
                  onpointerdown={(e) => onHandlePointerDown(idx, e)}
                  oncontextmenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    if (!curveInherited) removeCustomPoint(idx);
                  }}
                  ondblclick={(e) => {
                    e.stopPropagation();
                    if (!curveInherited) removeCustomPoint(idx);
                  }}
                >
                  <circle cx={pos.sx} cy={pos.sy} r="12" fill="transparent" />
                  <circle
                    cx={pos.sx}
                    cy={pos.sy}
                    r={dragIdx === idx ? 6.5 : 5.2}
                    fill={dragIdx === idx ? '#9be4d9' : '#eccf68'}
                    stroke="#0c0704"
                    stroke-width="1.6"
                  />
                </g>
              {/each}
            {/if}

            <circle
              bind:this={dotEl}
              cx="0"
              cy="0"
              r="4.5"
              fill="#4ea89b"
              stroke="#0c0704"
              stroke-width="1.2"
              style="opacity: 0; transform-box: view-box; will-change: transform; pointer-events: none;"
            />
            <text x="24" y="153" fill="#988068" font-size="9">0</text>
            <text x="256" y="153" text-anchor="end" fill="#988068" font-size="9">100%</text>
          </svg>
        </div>
        <p class="text-[11px] text-[var(--text-muted)]">
          {!curveInherited && effectiveAxis.curve.type === 'custom' ? t('customPointsHint') : t('curveChartDesc')}
        </p>
      </section>

      <section class="panel p-4 space-y-4">
        {#if !store.isGlobalProfile}
          <div class="flex flex-wrap items-center justify-between gap-3 pb-2.5 border-b border-[rgba(130,88,62,0.3)]">
            <div class="flex items-center gap-2">
              <BrassToggle
                checked={curveInherited}
                label={t('inheritCurveToggle')}
                ontoggle={toggleInheritCurve}
              />
              {#if curveInherited}
                <span class="badge badge-ok">{t('axesUsingGlobalBadge')}</span>
              {/if}
            </div>
            <div class="flex items-center gap-2">
              <BrassToggle
                checked={axesInherited}
                label={t('inheritAxesToggle')}
                ontoggle={toggleInheritAxes}
              />
              {#if axesInherited}
                <span class="badge badge-ok">{t('axesUsingGlobalBadge')}</span>
              {/if}
            </div>
          </div>
        {/if}

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div class:opacity-60={axesInherited}>
            <div class="flex justify-between text-[12px] mb-1">
              <span class="inline-flex items-center gap-1.5 text-[var(--text-secondary)]">
                <span>{t('globalSpeed')}</span>
                <HelpTip text={t('globalSpeedHelp')} />
              </span>
              <span class="mono text-[#eccf68]">{effectiveAxis.global_speed.toFixed(2)}×</span>
            </div>
            <input
              type="range"
              class="w-full"
              min="0.1"
              max="3"
              step="0.05"
              disabled={axesInherited}
              value={effectiveAxis.global_speed}
              oninput={(e) => {
                profile.axis.global_speed = Number((e.currentTarget as HTMLInputElement).value);
                store.schedulePreview(80);
              }}
            />
          </div>

          <div class:opacity-60={curveInherited}>
            <div class="flex justify-between text-[12px] mb-1">
              <span class="inline-flex items-center gap-1.5 text-[var(--text-secondary)]">
                <span>{t('deadzone')}</span>
                <HelpTip text={t('deadzoneHelp')} />
              </span>
              <span class="mono text-[#febc90]">{Math.round(effectiveAxis.deadzone * 100)}%</span>
            </div>
            <input
              type="range"
              class="w-full"
              min="0"
              max="0.3"
              step="0.01"
              disabled={curveInherited}
              value={effectiveAxis.deadzone}
              oninput={(e) => {
                profile.axis.deadzone = Number((e.currentTarget as HTMLInputElement).value);
              }}
            />
          </div>
        </div>

        <div class={['flex flex-wrap items-center gap-4 pt-1', { 'opacity-60': curveInherited }]}>
          <div class="inline-flex items-center gap-2">
            <div class="seg-group">
              <button
                type="button"
                disabled={curveInherited}
                class={['seg-btn', { active: effectiveAxis.curve.type === 'linear' }]}
                onclick={() => selectCurveMode('linear')}
              >
                {t('curveLinear')}
              </button>
              <button
                type="button"
                disabled={curveInherited}
                class={['seg-btn', { active: effectiveAxis.curve.type === 'exponential' }]}
                onclick={() => selectCurveMode('exponential')}
              >
                {t('curveSmooth')}
              </button>
              <button
                type="button"
                disabled={curveInherited}
                class={['seg-btn', { active: effectiveAxis.curve.type === 'custom' }]}
                onclick={() => selectCurveMode('custom')}
              >
                {t('curveCustom')}
              </button>
            </div>
            <HelpTip text={t('curveTypeHelp')} />
          </div>

          {#if effectiveAxis.curve.type === 'exponential'}
            <div class="flex-1 min-w-[160px]">
              <div class="flex justify-between text-[12px] mb-1">
                <span class="inline-flex items-center gap-1.5 text-[var(--text-secondary)]">
                  <span>{t('accelSmoothness')}</span>
                  <HelpTip text={t('accelSmoothnessHelp')} />
                </span>
                <span class="mono">{effectiveAxis.curve.power.toFixed(2)}</span>
              </div>
              <input
                type="range"
                class="w-full"
                min="0.5"
                max="3.5"
                step="0.05"
                disabled={curveInherited}
                value={effectiveAxis.curve.power}
                oninput={(e) => {
                  if (profile.axis.curve.type === 'exponential') {
                    profile.axis.curve.power = Number((e.currentTarget as HTMLInputElement).value);
                  }
                }}
              />
            </div>
          {:else if effectiveAxis.curve.type === 'custom'}
            <div class="flex-1 min-w-[180px] flex items-center justify-between gap-2">
              <span class="mono text-[12px] text-[var(--text-secondary)]">
                {t('customPointsCount', { n: effectiveAxis.curve.points.length })}
              </span>
              <button
                type="button"
                disabled={curveInherited}
                class="btn-secondary py-1 px-2.5 text-[11.5px]"
                onclick={resetCustomPoints}
              >
                {t('revert')}
              </button>
            </div>
          {/if}
        </div>

        <div class={['flex flex-wrap gap-6 pt-3 border-t border-[rgba(130,88,62,0.35)]', { 'opacity-60': axesInherited }]}>
          <div class="inline-flex items-center gap-1.5">
            <BrassToggle
              checked={effectiveAxis.lock_rotation}
              disabled={axesInherited}
              label={t('actionLockRot')}
              ontoggle={(next) => {
                profile.axis.lock_rotation = next;
                store.schedulePreview(60);
              }}
            />
            <HelpTip text={t('lockRotationHelp')} />
          </div>
          <div class="inline-flex items-center gap-1.5">
            <BrassToggle
              checked={effectiveAxis.lock_translation}
              disabled={axesInherited}
              label={t('actionLockTrans')}
              ontoggle={(next) => {
                profile.axis.lock_translation = next;
                store.schedulePreview(60);
              }}
            />
            <HelpTip text={t('lockTranslationHelp')} />
          </div>
          <div class="inline-flex items-center gap-1.5">
            <BrassToggle
              checked={effectiveAxis.dominant_axis}
              disabled={axesInherited}
              label={t('actionDomAxis')}
              ontoggle={(next) => {
                profile.axis.dominant_axis = next;
                store.schedulePreview(60);
              }}
            />
            <HelpTip text={t('dominantAxisHelp')} />
          </div>
        </div>
      </section>
    </div>

    <!-- Per-axis sensitivity and inversion -->
    <section class={['panel p-4', { 'opacity-65': axesInherited }]}>
      <div class="section-head mb-2 flex items-center gap-1.5">
        <span>{t('perAxisTitle')}</span>
        <HelpTip text={t('perAxisHelp')} />
      </div>
      <div class="divide-y divide-[rgba(130,88,62,0.28)]">
        {#each AXIS_DEFS as axisDef, idx}
          <div class="py-2.5 grid grid-cols-[54px_150px_1fr_56px_94px] items-center gap-3">
            <span class="mono text-[12.5px] font-bold text-[#eccf68]">{axisDef.code}</span>
            <span class="text-[12px] text-[var(--text-secondary)]">{t(axisDef.key)}</span>
            <input
              type="range"
              min="0"
              max="3"
              step="0.05"
              disabled={axesInherited}
              value={effectiveAxis.sensitivity[idx]}
              oninput={(e) => {
                profile.axis.sensitivity[idx] = Number((e.currentTarget as HTMLInputElement).value);
              }}
            />
            <span class="mono text-[12px] text-right">
              {effectiveAxis.sensitivity[idx].toFixed(2)}×
            </span>
            <label class="flex items-center justify-end gap-2 cursor-pointer text-[12px] text-[var(--text-secondary)]">
              <input
                type="checkbox"
                disabled={axesInherited}
                checked={effectiveAxis.invert[idx]}
                oninput={(e) => {
                  profile.axis.invert[idx] = (e.currentTarget as HTMLInputElement).checked;
                }}
              />
              <span>{t('invert')}</span>
            </label>
          </div>
        {/each}
      </div>
    </section>
  </div>
{/if}
