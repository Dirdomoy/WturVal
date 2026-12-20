<script lang="ts">
  import BrassToggle from './BrassToggle.svelte';
  import { pickScreensaverFiles, pickScreensaverFolder } from '../lib/api';
  import { store } from '../lib/store.svelte';
  import type { LcdStatusPosition, LcdTheme } from '../lib/types';

  const ACCENTS = ['#ECCF68', '#FEBC90', '#4EA89B', '#932B35', '#9F7E32', '#82583E', '#F3E3CC'];

  let selectedCellIdx = $state(0);
  let newPathInput = $state('');

  const layer = $derived(store.activeLayer);
  const cfg = $derived(store.config);
  const selectedCell = $derived(layer?.lcd_cells[selectedCellIdx] ?? null);
  const displayWaveFps = $derived(Math.max(0, Math.min(5, cfg?.lcd.wave_fps ?? 5)));

  function setStatusPos(pos: LcdStatusPosition): void {
    if (!cfg) return;
    cfg.lcd.status_position = pos;
    store.schedulePreview(40);
  }

  function setTheme(theme: LcdTheme): void {
    if (!cfg) return;
    cfg.lcd.theme = theme;
    store.schedulePreview(40);
  }

  function setWaveFps(fps: number): void {
    if (!cfg) return;
    cfg.lcd.wave_fps = Math.max(0, Math.min(5, Math.round(fps)));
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
          <h2 class="serif text-[18px] font-bold text-[#eccf68]">Превью экрана LCD (640×150)</h2>
          <p class="text-[12px] text-[var(--text-secondary)]">
            Рендерится тем же Rust-движком (tiny-skia + ab_glyph), что и на устройстве
          </p>
        </div>
        <button type="button" class="btn-secondary" onclick={() => store.schedulePreview(0)}>
          Обновить превью
        </button>
      </div>

      <div class="lcd-frame flex items-center justify-center">
        {#if store.lcdPreviewUrl}
          <img
            src={store.lcdPreviewUrl}
            alt="Превью встроенного экрана 640 на 150"
            class="w-full max-w-[760px] rounded"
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
            style:background={selectedCellIdx === idx ? 'rgba(63, 43, 29, 0.72)' : 'rgba(12, 7, 4, 0.65)'}
            style:border-color={selectedCellIdx === idx ? '#eccf68' : 'rgba(130, 88, 62, 0.35)'}
            onclick={() => (selectedCellIdx = idx)}
          >
            <div class="h-1 rounded mb-1.5" style:background={cell.accent ?? '#ECCF68'}></div>
            <div class="mono text-[10.5px] text-[var(--text-muted)]">{idx + 1}</div>
            <div class="text-[12px] font-semibold truncate">{cell.label || '—'}</div>
          </button>
        {/each}
      </div>

      {#if selectedCell}
        <div class="flex flex-wrap items-end gap-3 pt-2 border-t border-[rgba(130,88,62,0.35)]">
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
            <span class="field-label">Цвет буйка</span>
            <div class="flex items-center gap-1.5 h-[32px]">
              {#each ACCENTS as hex}
                <button
                  type="button"
                  class="w-5 h-5 rounded-full border transition-transform hover:scale-110"
                  style:background={hex}
                  style:border-color={selectedCell.accent?.toUpperCase() === hex ? '#fff3e8' : 'transparent'}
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

    <!-- Theme, Waves, Fonts & Silent PWM -->
    <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
      <section class="panel p-4 space-y-3.5">
        <div class="section-head">Тема, волны и шрифты</div>

        <div>
          <span class="field-label">Тема физического LCD</span>
          <div class="seg-group w-full">
            <button
              type="button"
              class={['seg-btn flex-1', { active: (cfg.lcd.theme ?? 'admiralty') === 'admiralty' }]}
              onclick={() => setTheme('admiralty')}
            >
              Адмиралтейство (волны)
            </button>
            <button
              type="button"
              class={['seg-btn flex-1', { active: cfg.lcd.theme === 'classic' }]}
              onclick={() => setTheme('classic')}
            >
              Классика (карточки)
            </button>
          </div>
        </div>

        {#if (cfg.lcd.theme ?? 'admiralty') === 'admiralty'}
          <div class="space-y-2">
            <div class="flex items-center justify-between gap-2">
              <span class="text-[12px] text-[var(--text-secondary)]">Частота волн Gerstner/Bayer</span>
              <div class="seg-group">
                {#each [[0, '0 (Статика)'], [3, '3 FPS'], [5, '5 FPS']] as [val, lbl]}
                  <button
                    type="button"
                    class={['seg-btn py-0.5 px-2 text-[11px]', { active: displayWaveFps === val }]}
                    onclick={() => setWaveFps(val as number)}
                  >
                    {lbl}
                  </button>
                {/each}
              </div>
            </div>
            <input
              type="range"
              class="w-full"
              min="0"
              max="5"
              step="1"
              value={displayWaveFps}
              oninput={(e) => setWaveFps(Number((e.currentTarget as HTMLInputElement).value))}
            />
            <p class="text-[11px] text-[var(--text-muted)]">
              Текущее значение: <span class="mono text-[#9be4d9]">{displayWaveFps === 0 ? 'Статика' : `${displayWaveFps} FPS`}</span>. Лимит контроллера SpaceMouse — до 5 FPS (при более высокой частоте USB-декомпрессор блокирует сенсор 6DoF); при активности шайбы волны ставятся на паузу.
            </p>
          </div>
        {/if}

        <div>
          <span class="field-label">Положение строки статуса</span>
          <div class="seg-group w-full">
            {#each [['bottom_left', 'Снизу слева'], ['bottom_center', 'Снизу по центру'], ['top', 'Сверху']] as [pos, title]}
              <button
                type="button"
                class={['seg-btn flex-1', { active: cfg.lcd.status_position === pos }]}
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
            <span class="mono">{cfg.lcd.cell_label_px.toFixed(0)} px</span>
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
            <span class="text-[var(--text-secondary)]">Размер цифр / буйков 1–12 (0 = скрыть)</span>
            <span class="mono">{cfg.lcd.cell_num_px < 1 ? 'Скрыт' : `${cfg.lcd.cell_num_px.toFixed(0)} px`}</span>
          </div>
          <input
            type="range"
            class="w-full"
            min="0"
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

      <section class="panel p-4 space-y-4">
        <div class="flex items-center justify-between border-b border-[rgba(130,88,62,0.35)] pb-2">
          <h3 class="serif text-[16px] font-bold text-[#eccf68]">Silent PWM и сон</h3>
          <span class="badge badge-ok">Без писка</span>
        </div>

        <BrassToggle
          checked={!cfg.lcd.use_hw_pwm}
          label="Silent PWM (без ШИМ-шума)"
          ontoggle={(next) => (cfg.lcd.use_hw_pwm = !next)}
        />

        <div>
          <div class="flex justify-between text-[12px] mb-1">
            <span class="text-[var(--text-secondary)]">Программная яркость (Silent PWM)</span>
            <span class="mono">{Math.round(cfg.lcd.soft_brightness * 100)}%</span>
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
            Аппаратная подсветка держится на 100%, а яркость снижается через RGB-матрицу.
          </p>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-1 items-end">
          <div>
            <label class="field-label" for="idle-sleep">Сон LCD через (сек, 0 = выкл)</label>
            <input
              id="idle-sleep"
              class="field mono"
              type="number"
              min="0"
              step="30"
              bind:value={cfg.lcd.idle_sleep_secs}
            />
          </div>
          <div class="pb-1">
            <BrassToggle
              checked={cfg.lcd.idle_turn_off_led}
              label="Гасить LED-кольцо"
              ontoggle={(next) => (cfg.lcd.idle_turn_off_led = next)}
            />
          </div>
        </div>
      </section>
    </div>

    <!-- Screensaver / Slideshow -->
    <section class="panel p-4 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="serif text-[16px] font-bold text-[#eccf68]">Скринсейвер, GIF и видео</h3>
          <p class="text-[12px] text-[var(--text-secondary)]">
            Поддерживаются JPG, PNG, GIF и видео (MP4, WebM, MKV, MOV, AVI) — кадры сжимаются под 640×150 для USB-шины
          </p>
        </div>
        <BrassToggle
          checked={cfg.screensaver.enabled}
          label="Включить"
          ontoggle={(next) => (cfg.screensaver.enabled = next)}
        />
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
        <div>
          <label class="field-label" for="ss-start">Запуск через (сек)</label>
          <input
            id="ss-start"
            class="field mono"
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
            class="field mono"
            type="number"
            min="2"
            step="1"
            bind:value={cfg.screensaver.interval_secs}
          />
        </div>
        <div>
          <div class="flex justify-between text-[11px] font-semibold text-[rgba(254,188,144,0.85)] mb-1.5">
            <span>Макс. FPS анимации</span>
            <span class="mono text-[#f3e3cc]">{cfg.screensaver.max_fps ?? 12} FPS</span>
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
              <span class="truncate mono text-[var(--text-secondary)]">{path}</span>
              <button
                type="button"
                class="btn-ghost py-0.5 px-2 text-[var(--text-muted)] hover:text-[#ffb299]"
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
