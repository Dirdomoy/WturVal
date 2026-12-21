<script lang="ts">
  import BrassToggle from './BrassToggle.svelte';
  import HelpTip from './HelpTip.svelte';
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
    <!-- Live 640x150 LCD Preview (rendered by Rust tiny-skia + ab_glyph, matching physical device) -->
    <section class="panel p-4 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="serif text-[18px] font-bold text-[#eccf68]">Предпросмотр экрана</h2>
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
            Предпросмотр недоступен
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
        <div class="section-head">Оформление экрана</div>

        <div>
          <span class="field-label">Стиль экрана</span>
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
              Классика (плитки)
            </button>
          </div>
        </div>

        <!-- Gerstner/Bayer waves capped at 5 FPS hardware MCU limit in daemon -->
        {#if (cfg.lcd.theme ?? 'admiralty') === 'admiralty'}
          <div class="space-y-2">
            <div class="flex items-center justify-between gap-2">
              <span class="inline-flex items-center gap-1.5 text-[12px] text-[var(--text-secondary)]">
                <span>Анимация волн</span>
                <HelpTip text="Плавность фоновых волн на экране мыши. Во время вращения шайбы анимация автоматически ставится на паузу, чтобы не было задержек." />
              </span>
              <div class="seg-group">
                {#each [[0, 'Выкл'], [3, '3 FPS'], [5, '5 FPS']] as [val, lbl]}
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
            <span class="text-[var(--text-secondary)]">Размер подписей</span>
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
            <span class="inline-flex items-center gap-1.5 text-[var(--text-secondary)]">
              <span>Размер номеров 1–12</span>
              <HelpTip text="Поставьте 0, чтобы скрыть кружки с номерами клавиш на экране." />
            </span>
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
          <h3 class="serif text-[16px] font-bold text-[#eccf68]">Яркость и сон</h3>
          {#if !cfg.lcd.use_hw_pwm}
            <span class="badge badge-ok">Без писка</span>
          {/if}
        </div>

        <div class="flex items-center gap-1.5">
          <BrassToggle
            checked={!cfg.lcd.use_hw_pwm}
            label="Тихая яркость (без писка)"
            ontoggle={(next) => (cfg.lcd.use_hw_pwm = !next)}
          />
          <HelpTip text="Убирает тихий высокочастотный писк экрана: аппаратная подсветка остаётся на 100%, а яркость снижается мягко через картинку." />
        </div>

        <div>
          <div class="flex justify-between text-[12px] mb-1">
            <span class="text-[var(--text-secondary)]">Яркость экрана</span>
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
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-1 items-end">
          <div>
            <div class="flex items-center gap-1.5 mb-1">
              <label class="field-label mb-0" for="idle-sleep">Сон экрана (сек)</label>
              <HelpTip text="Через сколько секунд бездействия экран погаснет. Поставьте 0, чтобы экран не выключался." />
            </div>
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
              label="Гасить подсветку во сне"
              ontoggle={(next) => (cfg.lcd.idle_turn_off_led = next)}
            />
          </div>
        </div>
      </section>
    </div>

    <!-- Screensaver / Slideshow (scaled to 640x150 for USB; video streamed via ffmpeg if in PATH) -->
    <section class="panel p-4 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 class="serif text-[16px] font-bold text-[#eccf68]">Заставка при простое</h3>
          <p class="text-[12px] text-[var(--text-secondary)]">
            Поддерживаются JPG, PNG, GIF и видео (MP4, WebM, MKV, MOV, AVI)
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
            <span class="inline-flex items-center gap-1.5">
              <span>Частота кадров</span>
              <HelpTip text="Ограничение плавности воспроизведения GIF и видео на экране мыши." />
            </span>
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
          placeholder="Выберите файл или папку кнопками справа..."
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
