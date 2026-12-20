<script lang="ts">
  import ActionEditor from './ActionEditor.svelte';
  import { store } from '../lib/store.svelte';
  import type { Action } from '../lib/types';

  interface KeyRect {
    id: string;
    label: string;
    x: number;
    y: number;
    w: number;
    h: number;
    sub?: string;
  }

  // Exact top-down geometric schematic of all 31 SpaceMouse Enterprise keys
  const KEYS: KeyRect[] = [
    // Function row 1..6 (above puck)
    { id: 'key1', label: '1', x: 76, y: 122, w: 48, h: 30 },
    { id: 'key2', label: '2', x: 130, y: 122, w: 48, h: 30 },
    { id: 'key3', label: '3', x: 184, y: 122, w: 48, h: 30 },
    { id: 'key4', label: '4', x: 268, y: 122, w: 48, h: 30 },
    { id: 'key5', label: '5', x: 322, y: 122, w: 48, h: 30 },
    { id: 'key6', label: '6', x: 376, y: 122, w: 48, h: 30 },
    // Function row 7..12
    { id: 'key7', label: '7', x: 76, y: 158, w: 48, h: 30 },
    { id: 'key8', label: '8', x: 130, y: 158, w: 48, h: 30 },
    { id: 'key9', label: '9', x: 184, y: 158, w: 48, h: 30 },
    { id: 'key10', label: '10', x: 268, y: 158, w: 48, h: 30 },
    { id: 'key11', label: '11', x: 322, y: 158, w: 48, h: 30 },
    { id: 'key12', label: '12', x: 376, y: 158, w: 48, h: 30 },

    // Left modifier cluster (9 keys)
    { id: 'menu', label: 'MENU', x: 36, y: 204, w: 46, h: 30 },
    { id: 'esc', label: 'ESC', x: 88, y: 204, w: 46, h: 30 },
    { id: 'alt', label: 'ALT', x: 36, y: 242, w: 46, h: 34 },
    { id: 'delete', label: 'DEL', x: 88, y: 242, w: 46, h: 34 },
    { id: 'shift', label: 'SHIFT', x: 36, y: 284, w: 46, h: 34 },
    { id: 'tab', label: 'TAB', x: 88, y: 284, w: 46, h: 34 },
    { id: 'ctrl', label: 'CTRL', x: 36, y: 326, w: 46, h: 34 },
    { id: 'enter', label: 'ENT', x: 88, y: 326, w: 46, h: 34 },
    { id: 'space', label: 'SPACE', x: 36, y: 368, w: 98, h: 30 },

    // Right view cluster (10 keys)
    { id: 'fit', label: 'FIT', x: 366, y: 204, w: 46, h: 30 },
    { id: 'lock', label: 'LOCK', x: 418, y: 204, w: 46, h: 30 },
    { id: 'v1', label: 'V1', x: 366, y: 242, w: 46, h: 30 },
    { id: 'top', label: 'TOP', sub: 'BOT', x: 418, y: 242, w: 46, h: 30 },
    { id: 'v2', label: 'V2', x: 366, y: 279, w: 46, h: 30 },
    { id: 'front', label: 'FRT', sub: 'BCK', x: 418, y: 279, w: 46, h: 30 },
    { id: 'v3', label: 'V3', x: 366, y: 316, w: 46, h: 30 },
    { id: 'right', label: 'RGT', sub: 'LFT', x: 418, y: 316, w: 46, h: 30 },
    { id: 'roll', label: 'R+90', sub: 'R-90', x: 366, y: 353, w: 46, h: 34 },
    { id: 'iso1', label: 'ISO1', sub: 'ISO2', x: 418, y: 353, w: 46, h: 34 },
  ];

  const ACCENT_PRESETS = ['#3B82F6', '#06B6D4', '#10B981', '#F59E0B', '#F97316', '#EF4444', '#8B5CF6', '#EC4899', '#64748B'];

  const layer = $derived(store.activeLayer);
  const selectedMeta = $derived(store.selectedButton);
  const pressedSet = $derived(new Set(store.daemon?.pressed_buttons ?? []));
  const puckTransform = $derived.by(() => {
    const a = store.daemon?.last_axes;
    const tx = (a?.[0] ?? 0) * 14;
    const ty = (a?.[1] ?? 0) * 14;
    const tz = a?.[2] ?? 0;
    const rz = a?.[5] ?? 0;
    const scale = 1 - tz * 0.07;
    const rot = rz * 24;
    return `translate(${250 + tx} ${296 + ty}) rotate(${rot}) scale(${scale})`;
  });

  function isBound(btnId: string): boolean {
    const b = layer?.bindings[btnId];
    return Boolean((b?.short && b.short.type !== 'none') || (b?.long && b.long.type !== 'none'));
  }

  function updateBinding(slot: 'short' | 'long', action: Action | null): void {
    if (!layer || !selectedMeta) return;
    const prev = layer.bindings[selectedMeta.id] ?? { short: null, long: null };
    const next = { ...prev, [slot]: action };
    if (!next.short && !next.long) {
      delete layer.bindings[selectedMeta.id];
    } else {
      layer.bindings[selectedMeta.id] = next;
    }
  }

  function updateCell(idx: number, patch: { label?: string; accent?: string }): void {
    if (!layer || !layer.lcd_cells[idx]) return;
    if (patch.label !== undefined) layer.lcd_cells[idx].label = patch.label;
    if (patch.accent !== undefined) layer.lcd_cells[idx].accent = patch.accent;
    store.schedulePreview();
  }
</script>

<div class="grid grid-cols-[minmax(380px,1.15fr)_minmax(320px,0.85fr)] gap-4 h-full min-h-0">
  <!-- Device SVG schematic -->
  <section class="panel p-4 flex flex-col min-h-0">
    <div class="flex items-center justify-between mb-3">
      <div>
        <h2 class="text-[16px] font-semibold">Схема кнопок</h2>
        <p class="text-[12px] text-[var(--text-secondary)]">
          Нажмите на любую из 31 кнопок для настройки Short / Long Press
        </p>
      </div>
      {#if pressedSet.size > 0}
        <span class="badge badge-accent tabular-nums">Нажато: {pressedSet.size}</span>
      {/if}
    </div>

    <div class="flex-1 flex items-center justify-center min-h-0 overflow-hidden">
      <svg
        viewBox="0 0 500 448"
        class="w-full h-full max-h-[540px] select-none"
        role="img"
        aria-label="Схема кнопок 3Dconnexion SpaceMouse Enterprise"
      >
        <!-- Device chassis silhouette -->
        <path
          d="M 68 24 C 68 12, 82 6, 98 6 L 402 6 C 418 6, 432 12, 432 24 L 478 214 C 486 248, 488 332, 476 388 C 468 422, 444 438, 412 440 L 88 440 C 56 438, 32 422, 24 388 C 12 332, 14 248, 22 214 Z"
          fill="#14171d"
          stroke="#2d3442"
          stroke-width="1.5"
        />

        <!-- LCD viewport cutout -->
        <rect x="76" y="28" width="348" height="82" rx="6" fill="#090b0f" stroke="#2c3342" stroke-width="1" />
        {#if store.lcdPreviewUrl}
          <image
            href={store.lcdPreviewUrl}
            x="78"
            y="30"
            width="344"
            height="78"
            preserveAspectRatio="xMidYMid meet"
          />
        {:else}
          <text x="250" y="73" text-anchor="middle" fill="#64748b" font-size="11">
            LCD 640×150
          </text>
        {/if}

        <!-- Center 6DoF puck well -->
        <circle cx="250" cy="296" r="88" fill="#0f1218" stroke="#2a3140" stroke-width="1.5" />
        <!-- LED ring -->
        <circle
          cx="250"
          cy="296"
          r="66"
          fill="none"
          stroke={store.daemon?.led_on === false ? '#283040' : '#38bdf8'}
          stroke-width="4"
          opacity={store.daemon?.led_on === false ? 0.5 : 0.85}
        />
        <!-- Movable puck cap -->
        <g transform={puckTransform}>
          <circle cx="0" cy="0" r="56" fill="#1e2430" stroke="#3b4457" stroke-width="1.5" />
          <circle cx="0" cy="0" r="46" fill="#171c25" stroke="#2a3140" stroke-width="1" />
          <line x1="0" y1="-44" x2="0" y2="-35" stroke="#38bdf8" stroke-width="2" stroke-linecap="round" opacity="0.85" />
          <text x="0" y="4" text-anchor="middle" fill="#7c8aa0" font-size="10.5" font-weight="600">
            6DoF
          </text>
        </g>

        <!-- All 31 interactive keys -->
        {#each KEYS as key}
          {@const selected = selectedMeta?.id === key.id}
          {@const pressed = pressedSet.has(key.id)}
          {@const bound = isBound(key.id)}
          {@const accentDot = layer && key.id.startsWith('key') ? layer.lcd_cells[Number(key.id.slice(3)) - 1]?.accent : null}
          <g
            role="button"
            tabindex="0"
            aria-label={`Кнопка ${key.label}`}
            class="cursor-pointer outline-none"
            onclick={() => (store.selectedButtonId = key.id)}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                store.selectedButtonId = key.id;
              }
            }}
          >
            <rect
              x={key.x}
              y={key.y}
              width={key.w}
              height={key.h}
              rx="5"
              fill={pressed ? '#0ea5e9' : selected ? '#233246' : '#1b2029'}
              stroke={pressed ? '#7dd3fc' : selected ? '#38bdf8' : bound ? '#4b5c78' : '#2c3444'}
              stroke-width={selected || pressed ? 1.8 : 1}
            />
            {#if accentDot}
              <rect
                x={key.x + 6}
                y={key.y + 3}
                width={key.w - 12}
                height="2.5"
                rx="1"
                fill={accentDot}
              />
            {/if}
            <text
              x={key.x + key.w / 2}
              y={key.sub ? key.y + key.h / 2 - 1 : key.y + key.h / 2 + 4}
              text-anchor="middle"
              fill={pressed ? '#08121a' : selected ? '#eef2f7' : '#cbd5e1'}
              font-size={key.label.length >= 5 ? 9.5 : 10.5}
              font-weight="600"
            >
              {key.label}
            </text>
            {#if key.sub}
              <text
                x={key.x + key.w / 2}
                y={key.y + key.h / 2 + 9.5}
                text-anchor="middle"
                fill={pressed ? '#082f49' : '#727f92'}
                font-size="8"
                font-weight="500"
              >
                {key.sub}
              </text>
            {/if}
            {#if bound && !key.id.startsWith('key')}
              <circle cx={key.x + key.w - 6} cy={key.y + 6} r="2.2" fill="#38bdf8" />
            {/if}
          </g>
        {/each}
      </svg>
    </div>
  </section>

  <!-- Right inspector -->
  <section class="panel p-4 flex flex-col gap-3 overflow-y-auto min-h-0">
    {#if selectedMeta && layer}
      <div class="flex items-start justify-between gap-2 pb-2 border-b border-[var(--border-subtle)]">
        <div>
          <h3 class="text-[16px] font-semibold">
            {selectedMeta.function_index !== null ? `Клавиша ${selectedMeta.name}` : selectedMeta.name}
          </h3>
          <p class="text-[11.5px] text-[var(--text-secondary)]">
            ID: <code class="font-[var(--font-mono)] text-[var(--text-primary)]">{selectedMeta.id}</code>
            {#if selectedMeta.long_press_label}
              · Аппаратное удержание: {selectedMeta.long_press_label}
            {/if}
          </p>
        </div>
        {#if pressedSet.has(selectedMeta.id)}
          <span class="badge badge-ok">Нажата</span>
        {/if}
      </div>

      {#if selectedMeta.function_index !== null}
        {@const cellIdx = selectedMeta.function_index}
        {@const cell = layer.lcd_cells[cellIdx]}
        <div class="panel-inset p-3 space-y-2.5">
          <div class="text-[12px] font-semibold">Подпись на экране LCD</div>
          <div>
            <label class="field-label" for="btn-lcd-label">Текст ячейки {cellIdx + 1}</label>
            <input
              id="btn-lcd-label"
              class="field"
              type="text"
              maxlength="16"
              value={cell?.label ?? ''}
              oninput={(e) => updateCell(cellIdx, { label: (e.currentTarget as HTMLInputElement).value })}
            />
          </div>
          <div class="flex flex-wrap items-center gap-1.5">
            {#each ACCENT_PRESETS as color}
              <button
                type="button"
                class="w-5 h-5 rounded-full border transition-transform hover:scale-110"
                style:background={color}
                style:border-color={cell?.accent === color ? '#ffffff' : 'transparent'}
                aria-label={`Цвет ${color}`}
                onclick={() => updateCell(cellIdx, { accent: color })}
              ></button>
            {/each}
          </div>
        </div>
      {/if}

      <ActionEditor
        label="Короткое нажатие (Short Press)"
        action={layer.bindings[selectedMeta.id]?.short ?? null}
        layerCount={store.activeProfile?.layers.length ?? 1}
        onchange={(next) => updateBinding('short', next)}
      />

      <ActionEditor
        label={selectedMeta.long_press_label
          ? `Долгое нажатие (0x1D: ${selectedMeta.long_press_label})`
          : 'Долгое нажатие (Long Press)'}
        action={layer.bindings[selectedMeta.id]?.long ?? null}
        layerCount={store.activeProfile?.layers.length ?? 1}
        onchange={(next) => updateBinding('long', next)}
      />
    {/if}
  </section>
</div>
