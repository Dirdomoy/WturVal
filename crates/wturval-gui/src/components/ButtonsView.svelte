<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import ActionEditor from './ActionEditor.svelte';
  import LcdSeaPreview from './LcdSeaPreview.svelte';
  import { pickCellIcon } from '../lib/api';
  import { t } from '../lib/i18n.svelte';
  import { store } from '../lib/store.svelte';
  import type { Action } from '../lib/types';

  interface KeyItem {
    id: string;
    idx: string;
    label: string;
    sub?: string;
    cls?: string;
    span2?: boolean;
  }

  const LEFT_TOP: KeyItem[] = [
    { id: 'menu', idx: '13', label: 'MENU' },
    { id: 'esc', idx: '14', label: 'ESC' },
    { id: 'alt', idx: '15', label: 'ALT' },
    { id: 'delete', idx: '16', label: 'DEL' },
  ];
  const LEFT_SHIFT_ROW: KeyItem[] = [
    { id: 'shift', idx: '17', label: 'SHIFT' },
    { id: 'tab', idx: '18', label: 'TAB' },
  ];
  const LEFT_BOT: KeyItem[] = [
    { id: 'ctrl', idx: '19', label: 'CTRL' },
    { id: 'enter', idx: '20', label: 'ENT' },
    { id: 'space', idx: '21', label: 'SPACE', span2: true },
  ];
  const RIGHT_KEYS: KeyItem[] = [
    { id: 'fit', idx: '22', label: 'FIT', cls: 'kc-brass' },
    { id: 'lock', idx: '23', label: 'LOCK', cls: 'kc-wax' },
    { id: 'v1', idx: '24', label: 'V1', cls: 'kc-patina' },
    { id: 'top', idx: '25', label: 'TOP', sub: 'BOT' },
    { id: 'v2', idx: '26', label: 'V2', cls: 'kc-patina' },
    { id: 'front', idx: '27', label: 'FRT', sub: 'BCK' },
    { id: 'v3', idx: '28', label: 'V3', cls: 'kc-patina' },
    { id: 'right', idx: '29', label: 'RGT', sub: 'LFT' },
    { id: 'roll', idx: '30', label: 'R+90', sub: 'R-90' },
    { id: 'iso1', idx: '31', label: 'ISO1', sub: 'ISO2' },
  ];

  const ACCENT_PRESETS = ['#ECCF68', '#FEBC90', '#4EA89B', '#932B35', '#9F7E32', '#82583E', '#F3E3CC'];

  const COMPASS_TICKS = Array.from({ length: 72 }, (_, i) => {
    const a = (i * 5 * Math.PI) / 180;
    const maj = i % 6 === 0;
    const r1 = maj ? 90 : 95;
    return {
      x1: (120 + Math.sin(a) * r1).toFixed(1),
      y1: (120 - Math.cos(a) * r1).toFixed(1),
      x2: (120 + Math.sin(a) * 102).toFixed(1),
      y2: (120 - Math.cos(a) * 102).toFixed(1),
      maj,
    };
  });

  const SPOKES = Array.from({ length: 8 }, (_, i) => i * 45);

  const layer = $derived(store.activeLayer);
  const profile = $derived(store.activeProfile);
  const cfg = $derived(store.config);
  const selectedMeta = $derived(store.selectedButton);
  const onGlobalL0 = $derived(store.isGlobalProfile && store.layerIdx === 0);
  const resolvedCells = $derived(Array.from({ length: 12 }, (_, i) => store.resolveLcdCell(i).cell));
  const effectiveAxis = $derived(profile ? store.resolveAxisConfig(profile) : null);
  const selectedBinding = $derived(selectedMeta ? store.resolveBinding(selectedMeta.id) : null);
  const selectedOrigin = $derived(selectedMeta ? store.getButtonOrigin(selectedMeta.id) : 'none');
  const lockLedOn = $derived(
    Boolean(
      store.daemon?.lock_rotation ||
        store.daemon?.lock_translation ||
        store.daemon?.dominant_axis,
    ),
  );
  const activeCellIdx = $derived(selectedMeta?.function_index ?? null);
  const activeRawCell = $derived(
    layer && activeCellIdx !== null ? layer.lcd_cells[activeCellIdx] ?? null : null,
  );
  const activeCell = $derived(activeCellIdx !== null ? resolvedCells[activeCellIdx] ?? null : null);

  // Live spring-physics helm & needle driven directly via GPU CSS transforms (zero Svelte rerenders)
  let stageEl = $state<HTMLDivElement | null>(null);
  let deckScale = $state(1);
  let wheelGroupEl = $state<SVGGElement | null>(null);
  let needleGroupEl = $state<SVGGElement | null>(null);
  let txTextEl = $state<HTMLElement | null>(null);
  let tyTextEl = $state<HTMLElement | null>(null);
  let rzTextEl = $state<HTMLElement | null>(null);

  let wheelAngleVal = 0;
  let needleAngleVal = 0;
  let needleVel = 0;
  let helmDxVal = 0;
  let helmDyVal = 0;
  let targetAngle = 0;
  let targetDx = 0;
  let targetDy = 0;
  let dragging = false;
  let dragStartX = 0;
  let dragStartY = 0;
  let rafId: number | null = null;
  let lastTs: number | null = null;
  let unsubAxes: (() => void) | null = null;
  let unsubButtons: (() => void) | null = null;
  let keyButtons = new Map<string, HTMLButtonElement>();
  let stageObserver: ResizeObserver | null = null;

  let lastTxText = '';
  let lastTyText = '';
  let lastRzText = '';

  function applyHelmDom(): void {
    if (wheelGroupEl) {
      wheelGroupEl.setAttribute(
        'transform',
        `translate(${helmDxVal.toFixed(2)} ${helmDyVal.toFixed(2)}) rotate(${wheelAngleVal.toFixed(2)} 120 120)`,
      );
    }
    if (needleGroupEl) {
      needleGroupEl.setAttribute(
        'transform',
        `rotate(${(needleAngleVal * 0.65).toFixed(2)} 120 120)`,
      );
    }
    const txS = String(Math.round(helmDxVal * 24));
    if (txTextEl && txS !== lastTxText) {
      lastTxText = txS;
      txTextEl.textContent = txS;
    }
    const tyS = String(Math.round(helmDyVal * 24));
    if (tyTextEl && tyS !== lastTyText) {
      lastTyText = tyS;
      tyTextEl.textContent = tyS;
    }
    const rzS = `${Math.round(wheelAngleVal)}°`;
    if (rzTextEl && rzS !== lastRzText) {
      lastRzText = rzS;
      rzTextEl.textContent = rzS;
    }
  }

  function stepPhysics(ts: number): void {
    const dt = lastTs === null ? 1 / 60 : Math.min(0.05, Math.max(0.001, (ts - lastTs) / 1000));
    lastTs = ts;
    const alpha = 1 - Math.exp(-18 * dt);

    needleVel += (targetAngle - needleAngleVal) * 180 * dt;
    needleVel *= Math.exp(-10 * dt);
    needleAngleVal += needleVel * dt;
    helmDxVal += (targetDx - helmDxVal) * alpha;
    helmDyVal += (targetDy - helmDyVal) * alpha;
    wheelAngleVal += (targetAngle - wheelAngleVal) * alpha;

    applyHelmDom();

    const settled =
      Math.abs(targetAngle - needleAngleVal) < 0.08 &&
      Math.abs(needleVel) < 0.05 &&
      Math.abs(targetDx - helmDxVal) < 0.05 &&
      Math.abs(targetDy - helmDyVal) < 0.05 &&
      Math.abs(targetAngle - wheelAngleVal) < 0.08;

    if (!settled) {
      rafId = requestAnimationFrame(stepPhysics);
    } else {
      rafId = null;
      lastTs = null;
    }
  }

  function kickPhysics(): void {
    if (rafId === null) {
      lastTs = null;
      rafId = requestAnimationFrame(stepPhysics);
    }
  }

  function updateDeckScale(w: number, h: number): void {
    if (w <= 0 || h <= 0) return;
    deckScale = Math.max(0.62, Math.min(1.48, Math.min((w - 12) / 680, (h - 16) / 668) * 0.94));
  }

  $effect(() => {
    if (store.guiActive) {
      kickPhysics();
    }
  });

  onMount(() => {
    unsubAxes = store.onAxes((a) => {
      if (!dragging) {
        targetDx = a[0] * 14;
        targetDy = a[1] * 14; // +Ty pulls back toward user (+Y in SVG)
        targetAngle = a[5] * 36;
        if (store.shouldAnimateAxes()) {
          kickPhysics();
        }
      }
    });
    if (stageEl) {
      updateDeckScale(stageEl.clientWidth, stageEl.clientHeight);
      stageObserver = new ResizeObserver((entries) => {
        const rect = entries[0]?.contentRect;
        if (rect) updateDeckScale(rect.width, rect.height);
      });
      stageObserver.observe(stageEl);
    }
    unsubButtons = store.onButtons((mask) => {
      if (stageEl && keyButtons.size === 0) {
        for (const el of stageEl.querySelectorAll<HTMLButtonElement>('button[data-key-id]')) {
          const kid = el.dataset.keyId;
          if (kid) keyButtons.set(kid, el);
        }
      }
      const catalog = store.buttons;
      for (let i = 0; i < catalog.length && i < 32; i++) {
        const btn = keyButtons.get(catalog[i].id);
        if (btn) {
          btn.classList.toggle('pressed', ((mask >>> i) & 1) !== 0);
        }
      }
    });
  });

  onDestroy(() => {
    unsubAxes?.();
    unsubButtons?.();
    keyButtons.clear();
    stageObserver?.disconnect();
    if (rafId !== null) cancelAnimationFrame(rafId);
  });

  function onWheelDown(e: PointerEvent): void {
    dragging = true;
    dragStartX = e.clientX;
    dragStartY = e.clientY;
    (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
  }

  function onWheelMove(e: PointerEvent): void {
    if (!dragging) return;
    const inv = 1 / Math.max(0.5, deckScale);
    const dx = (e.clientX - dragStartX) * inv;
    const dy = (e.clientY - dragStartY) * inv;
    targetDx = Math.max(-14, Math.min(14, dx * 0.18));
    targetDy = Math.max(-14, Math.min(14, dy * 0.18));
    targetAngle = Math.max(-65, Math.min(65, dx * 0.55));
    kickPhysics();
  }

  function onWheelUp(): void {
    if (!dragging) return;
    dragging = false;
    targetDx = 0;
    targetDy = 0;
    targetAngle = 0;
    kickPhysics();
  }

  function onWheelScroll(e: WheelEvent): void {
    e.preventDefault();
    targetAngle = Math.max(-75, Math.min(75, targetAngle + e.deltaY * 0.12));
    kickPhysics();
  }

  function keyLabelFor(idx: number): string {
    const raw = resolvedCells[idx]?.label?.trim();
    return raw && raw.length > 0 ? raw : String(idx + 1);
  }

  // 2-shape keycap rule (Admiralty v7): ≤4 chars render as raised cylinder, >4 chars or SPACE as compact rectangle
  function isShortKey(label: string, span2?: boolean): boolean {
    return !span2 && label.length <= 4;
  }

  function displayMetaLabel(id: string): string {
    if (id.startsWith('key')) {
      const idx = Number(id.slice(3)) - 1;
      return keyLabelFor(idx);
    }
    const found = [...LEFT_TOP, ...LEFT_SHIFT_ROW, ...LEFT_BOT, ...RIGHT_KEYS].find((k) => k.id === id);
    return found?.label ?? id.toUpperCase();
  }

  function formatActionSummary(action: Action | null | undefined): string {
    if (!action || action.type === 'none') return t('actionNone');
    switch (action.type) {
      case 'key':
        return action.key;
      case 'combo':
        return action.keys.join('+');
      case 'macro':
        return t('actionMacroSummary', { n: action.steps.length });
      case 'mouse_click':
        return t('actionMouseSummary', { btn: action.button });
      case 'next_layer':
        return t('actionNextLayer');
      case 'switch_layer':
        return t('actionSwitchLayerN', { n: action.index + 1 });
      case 'toggle_global_layer': {
        const gName =
          store.globalProfile?.layers[action.index]?.name ??
          t('actionSwitchLayerN', { n: action.index + 1 });
        return t('actionGlobalLayer', { name: gName });
      }
      case 'toggle_lock_rotation':
        return t('actionLockRot');
      case 'toggle_lock_translation':
        return t('actionLockTrans');
      case 'toggle_dominant_axis':
        return t('actionDomAxis');
      case 'toggle_led':
        return t('actionLed');
      case 'cycle_speed':
        return t('actionSpeed');
      case 'open_config':
        return t('actionOpenGui');
      case 'toggle_lcd_mode':
        return action.mode === 'media' ? t('actionLcdMedia') : t('actionLcdKeys');
      case 'cycle_lcd_mode':
        return t('actionCycleLcdMode');
    }
  }

  function detachFunctionCellIfInherited(idx: number): void {
    if (!layer || !layer.lcd_cells[idx] || !layer.lcd_cells[idx].inherit_global) return;
    const gCell = store.globalProfile?.layers[0]?.lcd_cells[idx];
    if (gCell) {
      layer.lcd_cells[idx] = {
        label: gCell.label,
        accent: gCell.accent,
        icon: gCell.icon ?? null,
        icon_bg: Boolean(gCell.icon_bg),
        inherit_global: false,
      };
    } else {
      layer.lcd_cells[idx].inherit_global = false;
    }
    const gBind = store.globalProfile?.layers[0]?.bindings[`key${idx + 1}`];
    if (gBind && !layer.bindings[`key${idx + 1}`]) {
      layer.bindings[`key${idx + 1}`] = structuredClone($state.snapshot(gBind));
    }
  }

  function toggleCellInheritGlobal(idx: number, next: boolean): void {
    if (!layer || !layer.lcd_cells[idx] || onGlobalL0) return;
    if (next) {
      delete layer.bindings[`key${idx + 1}`];
      layer.lcd_cells[idx].inherit_global = true;
    } else {
      detachFunctionCellIfInherited(idx);
    }
    store.schedulePreview(40);
  }

  function updateBinding(slot: 'short' | 'long', action: Action | null): void {
    if (!layer || !selectedMeta) return;
    const id = selectedMeta.id;
    const fIdx = selectedMeta.function_index;
    if (!onGlobalL0 && fIdx !== null && layer.lcd_cells[fIdx]?.inherit_global) {
      detachFunctionCellIfInherited(fIdx);
    }
    const base = store.resolveBinding(id) ?? { short: null, long: null };
    const next = {
      short: slot === 'short' ? action : base.short ?? null,
      long: slot === 'long' ? action : base.long ?? null,
    };
    const hasShort = store.isActionActive(next.short);
    const hasLong = store.isActionActive(next.long);
    if (!hasShort && !hasLong) {
      if (onGlobalL0 || fIdx !== null) {
        delete layer.bindings[id];
      } else {
        const hasParent =
          (store.layerIdx > 0 && Boolean(profile?.layers[0]?.bindings[id])) ||
          (!store.isGlobalProfile && Boolean(store.globalProfile?.layers[0]?.bindings[id]));
        if (hasParent) {
          layer.bindings[id] = { short: { type: 'none' }, long: null };
        } else {
          delete layer.bindings[id];
        }
      }
    } else {
      layer.bindings[id] = {
        short: hasShort ? next.short : null,
        long: hasLong ? next.long : null,
      };
    }
  }

  function updateCell(idx: number, patch: { label?: string; accent?: string; icon?: string | null; icon_bg?: boolean }): void {
    if (!layer || !layer.lcd_cells[idx]) return;
    if (!onGlobalL0 && layer.lcd_cells[idx].inherit_global) {
      detachFunctionCellIfInherited(idx);
    }
    if (patch.label !== undefined) layer.lcd_cells[idx].label = patch.label;
    if (patch.accent !== undefined) layer.lcd_cells[idx].accent = patch.accent;
    if (patch.icon !== undefined) layer.lcd_cells[idx].icon = patch.icon;
    if (patch.icon_bg !== undefined) layer.lcd_cells[idx].icon_bg = patch.icon_bg;
    store.schedulePreview();
  }

  async function chooseCellIcon(idx: number): Promise<void> {
    const picked = await pickCellIcon();
    if (picked) {
      updateCell(idx, { icon: picked });
    }
  }

  function iconFileName(path: string | null | undefined): string {
    if (!path) return '';
    return path.split(/[\\/]/).pop() || path;
  }
</script>

{#snippet keyButton(id: string, idx: string, label: string, sub?: string, cls?: string, accent?: string | null, span2?: boolean)}
  {@const short = isShortKey(label, span2)}
  {@const rectSingle = !span2 && !short}
  {@const selected = selectedMeta?.id === id}
  {@const origin = onGlobalL0 ? 'none' : store.getButtonOrigin(id)}
  <div class={['key-wrap', { 'is-short': short, 'is-rect-single': rectSingle, 'span-2': span2 }]}>
    <div class="key-socket">
      <button
        type="button"
        data-key-id={id}
        class={[
          'keycap',
          cls ?? '',
          {
            selected,
            'is-inherited': origin === 'global' || origin === 'layer0',
            'is-local-override': origin === 'local',
            'is-local-disabled': origin === 'disabled',
          },
        ]}
        aria-label={`Кнопка ${label}`}
        onclick={() => (store.selectedButtonId = id)}
      >
        <span class="key-dish">
          {#if accent}
            <span class="enamel-strip" style:background={accent}></span>
          {/if}
          <span class="key-idx mono">{idx}</span>
          {#if id === 'lock'}
            <span class={['led-slit', { active: lockLedOn }]} aria-hidden="true"></span>
          {/if}
          <span class="key-lbl">{label}</span>
          {#if sub}
            <span class="key-sub">{sub}</span>
          {/if}
          {#if id === 'fit'}
            <span class="homing-dot" aria-hidden="true"></span>
          {/if}
        </span>
      </button>
    </div>
  </div>
{/snippet}

<div class="grid grid-cols-1 lg:grid-cols-[minmax(0,1fr)_272px] gap-4 h-full min-h-0">
  <!-- Center deck: LCD + 31 tactile keys + 8-spoke helm over parchment compass -->
  <section class="panel p-4 flex flex-col gap-3 min-h-0 overflow-hidden">
    {#if cfg && layer && profile}
      <div bind:this={stageEl} class="deck-stage">
        <div class="deck-canvas" style:--ds={deckScale.toFixed(4)}>
          {#if cfg.lcd.theme === 'admiralty'}
            <LcdSeaPreview
              cells={resolvedCells}
              profileName={profile.name}
              layerName={layer.name}
              layerIndex={store.layerIdx}
              layerCount={profile.layers.length}
              waveFps={Math.min(5, cfg.lcd.wave_fps ?? 5)}
              cellNumPx={cfg.lcd.cell_num_px ?? 13}
              speedLabel={`${(effectiveAxis?.global_speed ?? profile.axis.global_speed).toFixed(1)}×`}
              selectedKeyId={selectedMeta?.id ?? null}
              paused={!store.guiActive}
              getSteerAngle={() => wheelAngleVal}
              onselect={(cellIdx) => (store.selectedButtonId = `key${cellIdx + 1}`)}
            />
          {:else}
            <div class="lcd-frame flex items-center justify-center">
              {#if store.lcdPreviewUrl}
                <img
                  src={store.lcdPreviewUrl}
                  alt="Превью встроенного экрана 640 на 150"
                  class="w-full rounded"
                  style="aspect-ratio: 640 / 150;"
                />
              {:else}
                <span class="mono text-[12px] text-[var(--text-muted)] py-8">LCD 640×150</span>
              {/if}
            </div>
          {/if}

          <!-- Function keys 1..6 and 7..12 -->
          <div class="lcd-keys-row">
            {#each resolvedCells.slice(0, 6) as cell, i}
              {@render keyButton(`key${i + 1}`, String(i + 1).padStart(2, '0'), keyLabelFor(i), undefined, '', cell.accent ?? '#ECCF68', false)}
            {/each}
          </div>
          <div class="lcd-keys-row">
            {#each resolvedCells.slice(6, 12) as cell, i}
              {@render keyButton(`key${i + 7}`, String(i + 7).padStart(2, '0'), keyLabelFor(i + 6), undefined, '', cell.accent ?? '#ECCF68', false)}
            {/each}
          </div>

          <!-- Lower deck: Left bank · 8-spoke helm & compass · Right bank -->
          <div class="deck-lower">
            <div class="bank-left">
              {#each LEFT_TOP as k}
                {@render keyButton(k.id, k.idx, k.label, k.sub, k.cls, null, false)}
              {/each}
              <div class="shift-row">
                {#each LEFT_SHIFT_ROW as k}
                  {@render keyButton(k.id, k.idx, k.label, k.sub, k.cls, null, false)}
                {/each}
              </div>
              {#each LEFT_BOT as k}
                {@render keyButton(k.id, k.idx, k.label, k.sub, k.cls, null, k.span2)}
              {/each}
            </div>

            <div class="flex flex-col items-center gap-1.5">
              <svg
                viewBox="0 0 240 240"
                class="wheel-svg"
                role="img"
                aria-label="8-спицевый штурвал поверх компаса"
                onpointerdown={onWheelDown}
                onpointermove={onWheelMove}
                onpointerup={onWheelUp}
                onpointercancel={onWheelUp}
                onwheel={onWheelScroll}
              >
                <defs>
                  <radialGradient id="compassDepth" cx="32%" cy="22%" r="74%">
                    <stop offset="0%" stop-color="rgba(255,248,228,0.22)" />
                    <stop offset="38%" stop-color="rgba(255,246,220,0.03)" />
                    <stop offset="72%" stop-color="rgba(24,13,6,0.16)" />
                    <stop offset="100%" stop-color="rgba(12,6,2,0.42)" />
                  </radialGradient>
                  <linearGradient id="compassBottomShade" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="45%" stop-color="rgba(0,0,0,0)" />
                    <stop offset="100%" stop-color="rgba(18,10,4,0.34)" />
                  </linearGradient>
                </defs>

                <circle cx="120" cy="120" r="108" fill="#efe0c2" stroke="#eccf68" stroke-width="2.6" />
                <circle cx="120" cy="120" r="100" fill="none" stroke="rgba(63,43,29,0.34)" stroke-width="1" />
                <g>
                  {#each COMPASS_TICKS as t}
                    <line
                      x1={t.x1}
                      y1={t.y1}
                      x2={t.x2}
                      y2={t.y2}
                      stroke={t.maj ? '#2b1b11' : 'rgba(63,43,29,0.45)'}
                      stroke-width={t.maj ? 1.3 : 0.7}
                    />
                  {/each}
                </g>
                <g class="serif" fill="#2b1b11" font-size="13" font-weight="bold" text-anchor="middle">
                  <text x="120" y="36">N</text>
                  <text x="206" y="124">E</text>
                  <text x="120" y="212">S</text>
                  <text x="34" y="124">W</text>
                </g>

                <g bind:this={needleGroupEl} transform="rotate(0 120 120)">
                  <polygon points="120,44 126,120 120,120" fill="#b83440" />
                  <polygon points="120,44 114,120 120,120" fill="#7c1d26" />
                  <polygon points="120,196 114,120 120,120" fill="#6b5039" />
                  <polygon points="120,196 126,120 120,120" fill="#3a281a" />
                  <polygon points="196,120 120,125 120,120" fill="#eccf68" />
                  <polygon points="196,120 120,115 120,120" fill="#9c7a2c" />
                  <polygon points="44,120 120,115 120,120" fill="#eccf68" />
                  <polygon points="44,120 120,125 120,120" fill="#9c7a2c" />
                </g>

                <circle cx="120" cy="120" r="106.5" fill="url(#compassDepth)" pointer-events="none" />
                <circle cx="120" cy="120" r="106.5" fill="url(#compassBottomShade)" pointer-events="none" />

                <g bind:this={wheelGroupEl} transform="translate(0 0) rotate(0 120 120)">
                  {#each SPOKES as deg}
                    <g transform={`rotate(${deg} 120 120)`}>
                      <rect x="116.8" y="28" width="6.4" height="76" rx="2" fill="#5d3a23" />
                      <rect x="115.6" y="48" width="8.8" height="4" rx="1" fill="#eccf68" />
                    </g>
                  {/each}
                  <circle cx="120" cy="120" r="62" fill="none" stroke="#2b1b11" stroke-width="12" />
                  <circle cx="120" cy="120" r="62" fill="none" stroke="#eccf68" stroke-width="2" stroke-dasharray="14 6" />
                  <circle cx="120" cy="24" r="4.5" fill="#932b35" stroke="#eccf68" stroke-width="1.4" />
                  <circle cx="120" cy="120" r="15" fill="#1e140e" stroke="#eccf68" stroke-width="1.8" />
                  <circle cx="120" cy="120" r="4.5" fill="#eccf68" />
                </g>
              </svg>

              <div class="mono text-[12px] text-[#eccf68] flex gap-4">
                <span>Tx <b bind:this={txTextEl}>0</b></span>
                <span>Ty <b bind:this={tyTextEl}>0</b></span>
                <span>Rz <b bind:this={rzTextEl}>0°</b></span>
              </div>
            </div>

            <div class="bank-right">
              {#each RIGHT_KEYS as k}
                {@render keyButton(k.id, k.idx, k.label, k.sub, k.cls, null, false)}
              {/each}
            </div>
          </div>
        </div>
      </div>

      <!-- Compact bottom status bar -->
      <div class="pt-2.5 border-t border-[rgba(130,88,62,0.3)] flex flex-wrap items-center justify-between gap-2 text-[11.5px] text-[var(--text-muted)]">
        <div class="flex flex-wrap items-center gap-2">
          <span class="mono text-[#ccb598]">{store.daemon?.active_process ?? t('waitingWindow')}</span>
          <span
            class={store.daemon?.lock_rotation ? 'badge badge-danger' : 'badge badge-muted'}
            title={t('rLockTitle')}
          >
            R-LOCK
          </span>
          <span
            class={store.daemon?.lock_translation ? 'badge badge-danger' : 'badge badge-muted'}
            title={t('tLockTitle')}
          >
            T-LOCK
          </span>
          <span
            class={store.daemon?.dominant_axis ? 'badge badge-accent' : 'badge badge-muted'}
            title={t('domTitle')}
          >
            DOM
          </span>
          <span
            class={store.daemon?.led_on ? 'badge badge-ok' : 'badge badge-muted'}
            title={t('ledTitle')}
          >
            {t('ledLabel')} {store.daemon?.led_on ? t('on') : t('off')}
          </span>
        </div>
        <div class="flex flex-wrap items-center gap-3">
          {#if !onGlobalL0}
            <span class="inline-flex items-center gap-2 text-[11px] text-[var(--text-muted)]">
              <span class="inline-flex items-center gap-1"><span class="w-1.5 h-1.5 rounded-full bg-[#4ea89b]"></span>{t('legendGlobal')}</span>
              <span class="inline-flex items-center gap-1"><span class="w-1.5 h-1.5 rounded-full bg-[#eccf68]"></span>{t('legendLocal')}</span>
              <span class="inline-flex items-center gap-1"><span class="w-1.5 h-1.5 rounded-full bg-[#932b35]"></span>{t('legendDisabled')}</span>
            </span>
          {/if}
          <span>{t('buttonsHint')}</span>
        </div>
      </div>
    {/if}
  </section>

  <!-- Right inspector -->
  <aside class="panel p-4 flex flex-col gap-3 overflow-y-auto min-h-0">
    <div class="section-head">{t('keyInspector')}</div>

    {#if selectedMeta && layer}
      {@const previewIsShort = isShortKey(displayMetaLabel(selectedMeta.id), selectedMeta.id === 'space')}
      <div class="flex justify-center py-1">
        <div
          class="key-socket"
          style="width: auto;"
          style:border-radius={previewIsShort ? '999px' : '8px'}
        >
          <div
            class="keycap kc-brass pointer-events-none min-w-[96px]"
            style:border-radius={previewIsShort ? '999px' : '5px'}
          >
            <span
              class="key-dish min-h-[52px] items-center justify-center"
              style:border-radius={previewIsShort ? '999px' : '4px'}
            >
              {#if activeCellIdx !== null}
                <span class="mono text-[10px] opacity-70">{t('buttonN', { n: activeCellIdx + 1 })}</span>
              {:else if selectedMeta.name.toUpperCase() !== displayMetaLabel(selectedMeta.id).toUpperCase()}
                <span class="mono text-[10px] opacity-70">{selectedMeta.name}</span>
              {/if}
              <span class="serif text-[17px] font-bold">{displayMetaLabel(selectedMeta.id)}</span>
            </span>
          </div>
        </div>
      </div>

      <div class="text-[12px] space-y-2">
        {#if !onGlobalL0 && profile}
          <div class="flex flex-wrap items-center justify-between gap-1.5">
            {#if selectedOrigin === 'global'}
              <span class="badge badge-ok">{t('originGlobal')}</span>
            {:else if selectedOrigin === 'layer0'}
              <span class="badge badge-ok">{t('originLayer0')}</span>
            {:else if selectedOrigin === 'local'}
              <span class="badge badge-accent">{t('originLocal', { name: profile.name })}</span>
            {:else if selectedOrigin === 'disabled'}
              <span class="badge badge-danger">{t('originDisabled', { name: profile.name })}</span>
            {:else}
              <span class="badge badge-muted">{t('actionNone')}</span>
            {/if}

            <div class="flex items-center gap-1.5">
              {#if activeCellIdx === null}
                {#if selectedOrigin === 'global' || selectedOrigin === 'layer0'}
                  <button
                    type="button"
                    class="btn-ghost py-0.5 px-2 text-[11px] text-[#ffb299]"
                    onclick={() => store.disableButtonLocally(selectedMeta.id)}
                  >
                    {t('disableLocally')}
                  </button>
                {:else if selectedOrigin === 'local'}
                  <button
                    type="button"
                    class="btn-secondary py-0.5 px-2 text-[11px]"
                    onclick={() => store.resetButtonToGlobal(selectedMeta.id)}
                  >
                    {t('resetToGlobal')}
                  </button>
                  <button
                    type="button"
                    class="btn-ghost py-0.5 px-2 text-[11px] text-[#9be4d9]"
                    onclick={() => store.promoteButtonToGlobal(selectedMeta.id)}
                  >
                    {t('applyToGlobal')}
                  </button>
                {:else if selectedOrigin === 'disabled'}
                  <button
                    type="button"
                    class="btn-secondary py-0.5 px-2 text-[11px]"
                    onclick={() => store.resetButtonToGlobal(selectedMeta.id)}
                  >
                    {t('resetToGlobal')}
                  </button>
                {/if}
              {:else if activeRawCell && !activeRawCell.inherit_global && selectedOrigin === 'local'}
                <button
                  type="button"
                  class="btn-ghost py-0.5 px-2 text-[11px] text-[#9be4d9]"
                  onclick={() => store.promoteButtonToGlobal(selectedMeta.id)}
                >
                  {t('applyToGlobal')}
                </button>
              {/if}
            </div>
          </div>
          {#if activeCellIdx !== null && activeRawCell}
            <label class="flex items-center gap-2 text-[11.5px] text-[var(--text-secondary)] cursor-pointer select-none">
              <input
                type="checkbox"
                checked={Boolean(activeRawCell.inherit_global)}
                onchange={(e) => toggleCellInheritGlobal(activeCellIdx, (e.currentTarget as HTMLInputElement).checked)}
              />
              <span>{t('inheritCellFromGlobal')}</span>
            </label>
          {/if}
        {/if}

        <div class="grid grid-cols-2 gap-2">
          <div>
            <div class="text-[rgba(254,188,144,0.8)] mb-0.5">{t('shortLabel')}</div>
            <div class="mono text-[11px] px-2 py-1 rounded bg-[#0c0704] border border-[rgba(130,88,62,0.45)] text-[#eccf68] truncate">
              {formatActionSummary(selectedBinding?.short)}
            </div>
          </div>
          <div>
            <div class="text-[rgba(254,188,144,0.8)] mb-0.5">{t('longLabel')}</div>
            <div class="mono text-[11px] px-2 py-1 rounded bg-[#0c0704] border border-[rgba(130,88,62,0.45)] text-[#ccb598] truncate">
              {formatActionSummary(selectedBinding?.long)}
            </div>
          </div>
        </div>
      </div>

      {#if activeCellIdx !== null && activeCell}
        <div class="panel-inset p-3 space-y-2.5">
          <div class="text-[12px] font-semibold text-[#febc90]">{t('lcdCaptionSection')}</div>
          <div>
            <label class="field-label" for="btn-lcd-label">{t('cellTextLabel', { n: activeCellIdx + 1 })}</label>
            <input
              id="btn-lcd-label"
              class="field"
              type="text"
              maxlength="16"
              value={activeCell.label}
              oninput={(e) => updateCell(activeCellIdx, { label: (e.currentTarget as HTMLInputElement).value })}
            />
          </div>
          <div class="flex flex-wrap items-center gap-1.5">
            {#each ACCENT_PRESETS as color}
              <button
                type="button"
                class="w-5 h-5 rounded-full border transition-transform hover:scale-110"
                style:background={color}
                style:border-color={activeCell.accent?.toUpperCase() === color ? '#fff3e8' : 'transparent'}
                aria-label={t('colorAria', { color })}
                onclick={() => updateCell(activeCellIdx, { accent: color })}
              ></button>
            {/each}
          </div>
          <div class="flex flex-wrap items-center gap-1.5 pt-1 border-t border-[rgba(130,88,62,0.28)]">
            <span class="field-label mb-0 mr-auto">{t('cellIconLabel')}</span>
            <button
              type="button"
              class="btn-secondary py-0.5 px-2 text-[11px]"
              onclick={() => chooseCellIcon(activeCellIdx)}
            >
              {t('chooseIcon')}
            </button>
            {#if activeCell.icon}
              <span class="mono text-[11px] text-[var(--text-secondary)] truncate max-w-[120px]">
                {iconFileName(activeCell.icon)}
              </span>
              <button
                type="button"
                class="btn-ghost py-0.5 px-1.5 text-[var(--text-muted)] hover:text-[#ffb299]"
                aria-label={t('clearIcon')}
                onclick={() => updateCell(activeCellIdx, { icon: null })}
              >
                ×
              </button>
              <button
                type="button"
                class={['seg-btn py-0.5 px-2 text-[11px] ml-auto', { active: Boolean(activeCell.icon_bg) }]}
                aria-pressed={Boolean(activeCell.icon_bg)}
                onclick={() => updateCell(activeCellIdx, { icon_bg: !activeCell.icon_bg })}
              >
                {t('cellIconBg')}
              </button>
            {/if}
          </div>
        </div>
      {/if}

      <ActionEditor
        label={t('shortPress')}
        action={selectedBinding?.short ?? null}
        layerCount={store.activeProfile?.layers.length ?? 1}
        globalLayers={store.globalProfile?.layers ?? []}
        onchange={(next) => updateBinding('short', next)}
      />

      <ActionEditor
        label={selectedMeta.long_press_label
          ? t('longPressWithLabel', { label: selectedMeta.long_press_label })
          : t('longPress')}
        action={selectedBinding?.long ?? null}
        layerCount={store.activeProfile?.layers.length ?? 1}
        globalLayers={store.globalProfile?.layers ?? []}
        onchange={(next) => updateBinding('long', next)}
      />
    {/if}
  </aside>
</div>
