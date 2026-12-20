<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import type { LcdCellConfig } from '../lib/types';

  interface Props {
    cells: LcdCellConfig[];
    profileName: string;
    layerName: string;
    layerIndex: number;
    layerCount: number;
    waveFps: number;
    cellNumPx: number;
    speedLabel?: string;
    selectedKeyId?: string | null;
    getSteerAngle?: () => number;
    onselect?: (cellIdx: number) => void;
  }

  let {
    cells,
    profileName,
    layerName,
    layerIndex,
    layerCount,
    waveFps,
    cellNumPx,
    speedLabel = '1.0×',
    selectedKeyId = null,
    getSteerAngle,
    onselect,
  }: Props = $props();

  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let rafId: number | null = null;
  let seaPhase = 0;
  let lastSea = 0;
  let reduced = false;

  const BAYER = [
    [0, 8, 2, 10],
    [12, 4, 14, 6],
    [3, 11, 1, 9],
    [15, 7, 13, 5],
  ];

  const showBuoy = $derived(cellNumPx >= 1);
  const buoySize = $derived(Math.max(12, Math.min(20, Math.round(cellNumPx * 1.15))));
  const buoyFont = $derived(Math.max(7.5, Math.min(11, Math.round(cellNumPx * 0.65))));

  function inkFor(hex: string | null): string {
    const clean = (hex ?? '#ECCF68').replace('#', '');
    if (clean.length !== 6) return '#140d09';
    const r = parseInt(clean.slice(0, 2), 16);
    const g = parseInt(clean.slice(2, 4), 16);
    const b = parseInt(clean.slice(4, 6), 16);
    const luma = 0.299 * r + 0.587 * g + 0.114 * b;
    return luma < 120 ? '#fff3e8' : '#140d09';
  }

  function renderSea(): void {
    const canvas = canvasEl;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const W = canvas.width;
    const H = canvas.height;
    const img = ctx.createImageData(W, H);
    const d = img.data;
    for (let p = 0; p < d.length; p += 4) {
      d[p] = 12;
      d[p + 1] = 7;
      d[p + 2] = 4;
      d[p + 3] = 255;
    }

    const layers = [
      { baseY: H * 0.32, amp: H * 0.085, freq: 0.055, speed: 0.45, phaseOff: 0.0, crest: [158, 126, 66], body: [63, 43, 29], fade: H * 0.24 },
      { baseY: H * 0.49, amp: H * 0.105, freq: 0.072, speed: 0.72, phaseOff: 2.1, crest: [78, 168, 155], body: [98, 66, 45], fade: H * 0.26 },
      { baseY: H * 0.65, amp: H * 0.095, freq: 0.088, speed: 1.02, phaseOff: 4.3, crest: [212, 182, 96], body: [76, 51, 34], fade: H * 0.22 },
    ];
    const maxY = Math.floor(H * 0.88);
    const angle = getSteerAngle ? getSteerAngle() : 0;
    for (const L of layers) {
      const move = seaPhase * L.speed + angle * 0.015;
      for (let x = 0; x < W; x++) {
        const ph = x * L.freq - move + L.phaseOff;
        const profile = Math.sin(ph) + 0.32 * Math.sin(2 * ph - 0.6) + 0.16 * Math.sin(ph * 0.52 + 1.3);
        const crestY = L.baseY - L.amp * profile;
        const yStart = Math.max(0, Math.floor(crestY));
        const yEnd = Math.min(maxY, Math.ceil(crestY + L.fade));
        for (let y = yStart; y < yEnd; y++) {
          const dy = y - crestY;
          if (dy < 0) continue;
          const bVal = BAYER[y & 3][x & 3];
          const i = (y * W + x) * 4;
          if (dy < 1.35) {
            if (bVal < 13) {
              d[i] = L.crest[0];
              d[i + 1] = L.crest[1];
              d[i + 2] = L.crest[2];
              d[i + 3] = 255;
            }
          } else if (1 - dy / L.fade > (bVal + 0.5) / 16) {
            const boost = dy < 3.2 ? 1.18 : 1.0;
            d[i] = Math.min(255, Math.round(L.body[0] * boost));
            d[i + 1] = Math.min(255, Math.round(L.body[1] * boost));
            d[i + 2] = Math.min(255, Math.round(L.body[2] * boost));
            d[i + 3] = 255;
          }
        }
      }
    }
    ctx.putImageData(img, 0, 0);
  }

  function loop(ts: number): void {
    const fps = Math.max(0, Math.min(12, Math.round(waveFps)));
    if (!reduced && fps > 0) {
      const interval = 1000 / fps;
      if (ts - lastSea >= interval) {
        seaPhase += 0.11 * (5 / fps);
        renderSea();
        lastSea = ts;
      }
    }
    rafId = requestAnimationFrame(loop);
  }

  onMount(() => {
    reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
    renderSea();
    if (!reduced) {
      rafId = requestAnimationFrame(loop);
    }
  });

  onDestroy(() => {
    if (rafId !== null) cancelAnimationFrame(rafId);
  });
</script>

<div class="lcd-frame">
  <canvas bind:this={canvasEl} class="lcd-sea" width="200" height="52" aria-hidden="true"></canvas>

  <div class="lcd-row">
    {#each cells.slice(0, 6) as cell, idx}
      {@const col = cell.accent ?? '#ECCF68'}
      {@const keyId = `key${idx + 1}`}
      <button
        type="button"
        class={['lcd-cell', { selected: selectedKeyId === keyId }]}
        style:--c-col={col}
        style:--c-ink={inkFor(col)}
        onclick={() => onselect?.(idx)}
      >
        <span class="buoy-pill">
          {#if showBuoy}
            <span
              class="buoy-dot mono"
              style:width={`${buoySize}px`}
              style:height={`${buoySize}px`}
              style:font-size={`${buoyFont}px`}
            >
              {idx + 1}
            </span>
          {/if}
          <span class="truncate">{cell.label || '—'}</span>
          <span class="buoy-wl" aria-hidden="true"></span>
        </span>
      </button>
    {/each}
  </div>

  <div class="lcd-row">
    {#each cells.slice(6, 12) as cell, idx}
      {@const realIdx = idx + 6}
      {@const col = cell.accent ?? '#ECCF68'}
      {@const keyId = `key${realIdx + 1}`}
      <button
        type="button"
        class={['lcd-cell', { selected: selectedKeyId === keyId }]}
        style:--c-col={col}
        style:--c-ink={inkFor(col)}
        onclick={() => onselect?.(realIdx)}
      >
        <span class="buoy-pill">
          {#if showBuoy}
            <span
              class="buoy-dot mono"
              style:width={`${buoySize}px`}
              style:height={`${buoySize}px`}
              style:font-size={`${buoyFont}px`}
            >
              {realIdx + 1}
            </span>
          {/if}
          <span class="truncate">{cell.label || '—'}</span>
          <span class="buoy-wl" aria-hidden="true"></span>
        </span>
      </button>
    {/each}
  </div>

  <div class="lcd-status-bar">
    <span class="serif font-semibold text-[#f3e3cc] truncate">
      {profileName} • {layerName} ({layerIndex + 1}/{Math.max(1, layerCount)})
    </span>
    <span class="mono font-semibold text-[#9be4d9] shrink-0 ml-2">
      {waveFps > 0 ? `${waveFps} FPS` : 'Статика'} · {speedLabel}
    </span>
  </div>
</div>
