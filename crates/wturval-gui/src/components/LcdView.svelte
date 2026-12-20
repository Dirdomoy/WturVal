<script lang="ts">
  import { pickScreensaverFiles, pickScreensaverFolder } from '../lib/api';
  import { store } from '../lib/store.svelte';
  import type { LcdStatusPosition } from '../lib/types';

  const ACCENTS = ['#3B82F6', '#06B6D4', '#10B981', '#F59E0B', '#F97316', '#EF4444', '#8B5CF6', '#EC4899', '#64748B'];

  let selectedCellIdx = $state(0);
  let newPathInput = $state('');

  const layer = $derived(store.activeLayer);
  const cfg = $derived(store.config);
  const selectedCell = $derived(layer?.lcd_cells[selectedCellIdx] ?? null);

  function setStatusPos(pos: LcdStatusPosition): void {
    if (!cfg) return;
    cfg.lcd.status_position = pos;
    store.schedulePreview(40);
  }

  function addUniquePaths(items: string[]): void {
    if (!cfg) return;
    for (const raw of items) {
      const clean = raw.trim();
      if (clean && !cfg.screensaver.paths.includes(clean)) {
        cfg.screensaver.paths.push(clean);
      }
    }
  }

  function addScreensaverPath(): void {
    const clean = newPathInput.trim();
    if (!clean) return;
    addUniquePaths([clean]);
    newPathInput = '';
  }

  async function browseFiles(): Promise<void> {
    const files = await pickScreensaverFiles();
    addUniquePaths(files);
  }

  async function browseFolder(): Promise<void> {
    const folder = await pickScreensaverFolder();
    if (folder) addUniquePaths([folder]);
  }

  function removeScreensaverPath(idx: number): void {
    if (!cfg) return;
    cfg.screensaver.paths.splice(idx, 1);
  }

  function applyLiveBrightness(): void {
    if (!cfg) return;
    void store.sendControl('set_soft_brightness', cfg.lcd.soft_brightness);
  }
</script>

{#if cfg && layer}
  <div class="space-y-4 overflow-y-auto h-full pr-1">
    <!-- Live 640x150 LCD Preview -->
    <section class="panel p-4 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 class="text-[16px] font-semibold">Превью экрана LCD (640×150)</h2>
          <p class="text-[12px] text-[var(--text-secondary)]">
            Рендерится тем же Rust-движком (tiny-skia + ab_glyph), что и на устройстве
          </p>
        </div>
        <button type="button" class="btn-secondary" onclick={() => store.schedulePreview(0)}>
          Обновить превью
        </button>
      </div>

      <div class="panel-inset p-3 flex items-center justify-center bg-[#090b0f]">
        {#if store.lcdPreviewUrl}
          <img
            src={store.lcdPreviewUrl}
            alt="Превью встроенного экрана 640 на 150"
            class="w-full max-w-[760px] rounded border border-[var(--border-subtle)]"
            style="aspect-ratio: 640 / 150;"
          />
        {:else}
          <div
            class="w-full max-w-[760px] flex items-center justify-center rounded border border-dashed border-[var(--border-strong)] text-[var(--text-muted)] text-[12px]"
            style="aspect-ratio: 640 / 150;"
          >
            Превью доступно внутри десктопного окна Tauri
          </div>
        {/if}
      </div>

      <!-- Clickable 2x6 cell strip -->
      <div class="grid grid-cols-6 gap-2">
        {#each layer.lcd_cells as cell, idx}
          <button
            type="button"
            class="text-left p-2 rounded-[var(--radius-sm)] border transition-colors"
            style:background={selectedCellIdx === idx ? 'var(--bg-elevated)' : 'var(--bg-canvas)'}
            style:border-color={selectedCellIdx === idx ? 'var(--accent)' : 'var(--border-subtle)'}
            onclick={() => (selectedCellIdx = idx)}
          >
            <div class="h-1 rounded mb-1.5" style:background={cell.accent ?? '#3B82F6'}></div>
            <div class="text-[10.5px] text-[var(--text-muted)] tabular-nums">{idx + 1}</div>
            <div class="text-[12px] font-medium truncate">{cell.label || '—'}</div>
          </button>
        {/each}
      </div>

      {#if selectedCell}
        <div class="flex flex-wrap items-end gap-3 pt-2 border-t border-[var(--border-subtle)]">
          <div class="min-w-[200px] flex-1">
            <label class="field-label" for="lcd-cell-label">Подпись ячейки {selectedCellIdx + 1}</label>
            <input
              id="lcd-cell-label"
              class="field"
              type="text"
              maxlength="16"
              value={selectedCell.label}
              oninput={(e) => {
                selectedCell.label = (e.currentTarget as HTMLInputElement).value;
                store.schedulePreview(80);
              }}
            />
          </div>
          <div>
            <span class="field-label">Акцент</span>
            <div class="flex items-center gap-1.5 h-[32px]">
              {#each ACCENTS as hex}
                <button
                  type="button"
                  class="w-5 h-5 rounded-full border transition-transform hover:scale-110"
                  style:background={hex}
                  style:border-color={selectedCell.accent === hex ? '#fff' : 'transparent'}
                  aria-label={`Цвет ${hex}`}
                  onclick={() => {
                    selectedCell.accent = hex;
                    store.schedulePreview(40);
                  }}
                ></button>
              {/each}
            </div>
          </div>
          <button
            type="button"
            class="btn-ghost"
            onclick={() => {
              selectedCell.label = '';
              store.schedulePreview(40);
            }}
          >
            Очистить
          </button>
        </div>
      {/if}
    </section>

    <!-- Layout, Fonts & Silent PWM -->
    <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
      <section class="panel p-4 space-y-3.5">
        <h3 class="text-[14px] font-semibold">Компоновка и шрифты</h3>

        <div>
          <span class="field-label">Положение строки статуса (профиль / слой)</span>
          <div class="seg-group w-full">
            {#each [['bottom_left', 'Снизу слева'], ['bottom_center', 'Снизу по центру'], ['top', 'Сверху']] as [pos, title]}
              <button
                type="button"
                class="seg-btn flex-1"
                class:active={cfg.lcd.status_position === pos}
                onclick={() => setStatusPos(pos as LcdStatusPosition)}
              >
                {title}
              </button>
            {/each}
          </div>
        </div>

        <div>
          <div class="flex justify-between text-[12px] mb-1">
            <span class="text-[var(--text-secondary)]">Размер подписей ячеек</span>
            <span class="tabular-nums font-medium">{cfg.lcd.cell_label_px.toFixed(0)} px</span>
          </div>
          <input
            type="range"
            class="w-full"
            min="10"
            max="24"
            step="1"
            value={cfg.lcd.cell_label_px}
            oninput={(e) => {
              cfg.lcd.cell_label_px = Number((e.currentTarget as HTMLInputElement).value);
              store.schedulePreview(80);
            }}
          />
        </div>

        <div>
          <div class="flex justify-between text-[12px] mb-1">
            <span class="text-[var(--text-secondary)]">Размер цифр 1–12</span>
            <span class="tabular-nums font-medium">{cfg.lcd.cell_num_px.toFixed(0)} px</span>
          </div>
          <input
            type="range"
            class="w-full"
            min="9"
            max="18"
            step="1"
            value={cfg.lcd.cell_num_px}
            oninput={(e) => {
              cfg.lcd.cell_num_px = Number((e.currentTarget as HTMLInputElement).value);
              store.schedulePreview(80);
            }}
          />
        </div>
      </section>

      <section class="panel p-4 space-y-3.5">
        <div class="flex items-center justify-between">
          <h3 class="text-[14px] font-semibold">Silent PWM и сон</h3>
          <span class="badge badge-accent">Без писка</span>
        </div>

        <div>
          <div class="flex justify-between text-[12px] mb-1">
            <span class="text-[var(--text-secondary)]">Программная яркость (Silent PWM)</span>
            <span class="tabular-nums font-medium">{Math.round(cfg.lcd.soft_brightness * 100)}%</span>
          </div>
          <input
            type="range"
            class="w-full"
            min="0.05"
            max="1"
            step="0.05"
            value={cfg.lcd.soft_brightness}
            oninput={(e) => {
              cfg.lcd.soft_brightness = Number((e.currentTarget as HTMLInputElement).value);
              store.schedulePreview(60);
            }}
            onchange={applyLiveBrightness}
          />
          <p class="text-[11px] text-[var(--text-muted)] mt-1">
            Аппаратная подсветка держится на 100%, а яркость снижается через RGB-матрицу без ШИМ-шума.
          </p>
        </div>

        <div class="grid grid-cols-2 gap-3 pt-1">
          <div>
            <label class="field-label" for="idle-sleep">Сон LCD через (сек, 0 = выкл)</label>
            <input
              id="idle-sleep"
              class="field tabular-nums"
              type="number"
              min="0"
              step="30"
              bind:value={cfg.lcd.idle_sleep_secs}
            />
          </div>
          <label class="flex items-center gap-2 pt-5 cursor-pointer text-[12.5px]">
            <input type="checkbox" bind:checked={cfg.lcd.idle_turn_off_led} />
            <span>Гасить LED-кольцо</span>
          </label>
        </div>
      </section>
    </div>

    <!-- Screensaver / Slideshow -->
    <section class="panel p-4 space-y-3">
      <div class="flex items-center justify-between">
        <div>
          <h3 class="text-[14px] font-semibold">Скринсейвер, GIF и видео</h3>
          <p class="text-[12px] text-[var(--text-secondary)]">
            Поддерживаются JPG, PNG, GIF и видео (MP4, WebM, MKV, MOV, AVI) — кадры автоматически сжимаются под 640×150 для USB-шины
          </p>
        </div>
        <label class="flex items-center gap-2 cursor-pointer text-[12.5px]">
          <input type="checkbox" bind:checked={cfg.screensaver.enabled} />
          <span>Включить</span>
        </label>
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
        <div>
          <label class="field-label" for="ss-start">Запуск через (сек)</label>
          <input
            id="ss-start"
            class="field tabular-nums"
            type="number"
            min="10"
            step="10"
            bind:value={cfg.screensaver.start_after_secs}
          />
        </div>
        <div>
          <label class="field-label" for="ss-interval">Интервал смены (сек)</label>
          <input
            id="ss-interval"
            class="field tabular-nums"
            type="number"
            min="2"
            step="1"
            bind:value={cfg.screensaver.interval_secs}
          />
        </div>
        <div>
          <div class="flex justify-between text-[11px] font-semibold text-[var(--text-secondary)] mb-1.5">
            <span>Макс. FPS анимации</span>
            <span class="tabular-nums text-[var(--text-primary)]">{cfg.screensaver.max_fps ?? 12} FPS</span>
          </div>
          <input
            type="range"
            class="w-full mt-1"
            min="1"
            max="15"
            step="1"
            bind:value={cfg.screensaver.max_fps}
          />
        </div>
      </div>

      <div class="flex flex-wrap gap-2">
        <input
          class="field flex-1 min-w-[220px]"
          type="text"
          placeholder="Путь к JPG / PNG / GIF / MP4 или папке (например: D:\Wallpapers\LCD)"
          bind:value={newPathInput}
          onkeydown={(e) => {
            if (e.key === 'Enter') addScreensaverPath();
          }}
        />
        <button type="button" class="btn-secondary" onclick={browseFiles}>
          Файл...
        </button>
        <button type="button" class="btn-secondary" onclick={browseFolder}>
          Папка...
        </button>
        <button type="button" class="btn-primary" onclick={addScreensaverPath}>
          Добавить
        </button>
      </div>

      <p class="text-[11px] text-[var(--text-muted)]">
        Видеопоток читается на лету через ffmpeg (если установлен в PATH) без загрузки файла в память, при ≤15 FPS и ~600 КБ ОЗУ.
      </p>

      {#if cfg.screensaver.paths.length > 0}
        <ul class="space-y-1.5">
          {#each cfg.screensaver.paths as path, idx}
            <li class="panel-inset px-3 py-1.5 flex items-center justify-between gap-2 text-[12px]">
              <span class="truncate font-[var(--font-mono)] text-[var(--text-secondary)]">{path}</span>
              <button
                type="button"
                class="btn-ghost py-0.5 px-2 text-[var(--text-muted)] hover:text-[var(--danger)]"
                onclick={() => removeScreensaverPath(idx)}
              >
                Удалить
              </button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="text-[12px] text-[var(--text-muted)]">
          Список пуст — добавьте картинку, GIF, видео или папку.
        </p>
      {/if}
    </section>
  </div>
{/if}
