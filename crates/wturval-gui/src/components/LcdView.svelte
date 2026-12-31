<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import BrassToggle from './BrassToggle.svelte';
  import HelpTip from './HelpTip.svelte';
  import {
    checkFfmpegInstalled,
    daemonControl,
    installFfmpegWinget,
    pickCellIcon,
    pickScreensaverFiles,
    pickScreensaverFolder,
  } from '../lib/api';
  import { t } from '../lib/i18n.svelte';
  import { store } from '../lib/store.svelte';
  import type { LcdMode, LcdStatusPosition, LcdTheme } from '../lib/types';

  const ACCENTS = ['#ECCF68', '#FEBC90', '#4EA89B', '#932B35', '#9F7E32', '#82583E', '#F3E3CC'];

  let selectedCellIdx = $state(0);
  let newPathInput = $state('');

  const layer = $derived(store.activeLayer);
  const cfg = $derived(store.config);
  const onGlobalL0 = $derived(store.isGlobalProfile && store.layerIdx === 0);
  const resolvedCells = $derived(Array.from({ length: 12 }, (_, i) => store.resolveLcdCell(i)));
  const selectedRawCell = $derived(layer?.lcd_cells[selectedCellIdx] ?? null);
  const selectedCell = $derived(resolvedCells[selectedCellIdx]?.cell ?? null);
  const selectedInherited = $derived(!onGlobalL0 && Boolean(selectedRawCell?.inherit_global));
  const displayWaveFps = $derived(Math.max(0, Math.min(5, cfg?.lcd.wave_fps ?? 5)));
  const displayMediaFps = $derived(Math.max(1, Math.min(12, cfg?.lcd.media_fps ?? 10)));
  const activeLcdMode = $derived<LcdMode>(store.previewMode);

  let reducedMotion = $state(false);
  let animTimer: ReturnType<typeof setInterval> | null = null;
  let ffmpegInstalled = $state<boolean | null>(null);
  let ffmpegBusy = $state(false);

  async function refreshFfmpegStatus(): Promise<void> {
    ffmpegInstalled = await checkFfmpegInstalled().catch(() => false);
  }

  async function triggerFfmpegInstall(): Promise<void> {
    if (ffmpegBusy) return;
    ffmpegBusy = true;
    try {
      await installFfmpegWinget();
      store.notify('ok', t('ffmpegInstallStarted'));
    } catch (e) {
      store.notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      ffmpegBusy = false;
    }
  }

  function stopAnim(): void {
    if (animTimer !== null) {
      clearInterval(animTimer);
      animTimer = null;
    }
  }

  onMount(() => {
    reducedMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
    store.schedulePreview(0);
    void refreshFfmpegStatus();
  });

  $effect(() => {
    if (store.guiActive) {
      void refreshFfmpegStatus();
    }
  });

  onDestroy(() => {
    stopAnim();
  });

  $effect(() => {
    const mode = activeLcdMode;
    const theme = cfg?.lcd.theme ?? 'admiralty';
    const fps = mode === 'media' ? displayMediaFps : theme === 'admiralty' ? displayWaveFps : 0;
    const active = store.guiActive;
    stopAnim();
    if (!active || reducedMotion || fps <= 0) return;
    const interval = Math.max(80, Math.round(1000 / fps));
    animTimer = setInterval(() => {
      store.previewPhase = (store.previewPhase + 0.11 * (5 / fps)) % 628.3185;
      void store.refreshPreviewFrame();
    }, interval);
    return () => stopAnim();
  });

  async function switchLcdMode(mode: LcdMode): Promise<void> {
    store.previewMode = mode;
    store.schedulePreview(0);
    if (!store.daemon) return;
    const ok = await daemonControl('set_lcd_mode', undefined, mode);
    if (ok && store.daemon) {
      store.daemon.lcd_mode = mode;
    }
  }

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

  function detachCellIfInherited(): void {
    if (!layer || !selectedRawCell || !selectedRawCell.inherit_global) return;
    const gCell = store.globalProfile?.layers[0]?.lcd_cells[selectedCellIdx];
    if (gCell) {
      layer.lcd_cells[selectedCellIdx] = {
        label: gCell.label,
        accent: gCell.accent,
        icon: gCell.icon ?? null,
        icon_bg: Boolean(gCell.icon_bg),
        inherit_global: false,
      };
    } else {
      selectedRawCell.inherit_global = false;
    }
  }

  function toggleSelectedCellInherit(next: boolean): void {
    if (!layer || !selectedRawCell || onGlobalL0) return;
    if (next) {
      delete layer.bindings[`key${selectedCellIdx + 1}`];
      selectedRawCell.inherit_global = true;
    } else {
      detachCellIfInherited();
    }
    store.schedulePreview(40);
  }

  async function chooseCellIcon(): Promise<void> {
    if (!selectedRawCell) return;
    const picked = await pickCellIcon();
    if (picked) {
      detachCellIfInherited();
      selectedRawCell.icon = picked;
      store.schedulePreview(40);
    }
  }

  function iconFileName(path: string | null | undefined): string {
    if (!path) return '';
    return path.split(/[\\/]/).pop() || path;
  }

  function applyLiveBrightness(): void {
    if (!cfg) return;
    void store.sendControl('set_soft_brightness', cfg.lcd.soft_brightness);
  }
</script>

{#if cfg && layer}
  <div class="space-y-4 overflow-y-auto h-full pr-1">
    <!-- Live LCD Display Mode Switcher -->
    <section class="panel p-3.5 flex flex-wrap items-center justify-between gap-3">
      <div class="flex items-center gap-2">
        <span class="serif text-[15px] font-bold text-[#eccf68]">{t('lcdDisplayModeTitle')}</span>
        {#if !store.daemon}
          <span class="text-[11.5px] text-[var(--text-muted)]">· {t('lcdModeOfflineHint')}</span>
        {/if}
      </div>
      <div class="seg-group">
        <button
          type="button"
          class={['seg-btn py-1 px-3 text-[12px]', { active: activeLcdMode === 'keys' }]}
          onclick={() => switchLcdMode('keys')}
        >
          {t('lcdModeKeys')}
        </button>
        <button
          type="button"
          class={['seg-btn py-1 px-3 text-[12px]', { active: activeLcdMode === 'media' }]}
          onclick={() => switchLcdMode('media')}
        >
          {t('lcdModeMedia')}
        </button>
      </div>
    </section>

    <!-- Live 640x150 LCD Preview (rendered by Rust tiny-skia + ab_glyph, matching physical device) -->
    <section class="panel p-4 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="serif text-[18px] font-bold text-[#eccf68]">{t('lcdPreviewTitle')}</h2>
        <button type="button" class="btn-secondary" onclick={() => store.schedulePreview(0)}>
          {t('refreshPreview')}
        </button>
      </div>

      <div class="lcd-frame flex items-center justify-center">
        {#if store.lcdPreviewUrl}
          <img
            src={store.lcdPreviewUrl}
            alt={t('lcdPreviewAlt')}
            class="w-full max-w-[760px] rounded"
            style="aspect-ratio: 640 / 150;"
          />
        {:else}
          <div
            class="w-full max-w-[760px] flex items-center justify-center rounded border border-dashed border-[var(--border-strong)] text-[var(--text-muted)] text-[12px]"
            style="aspect-ratio: 640 / 150;"
          >
            {t('lcdPreviewUnavailable')}
          </div>
        {/if}
      </div>

      <!-- Clickable 2x6 cell strip -->
      <div class="grid grid-cols-6 gap-2">
        {#each resolvedCells as item, idx}
          <button
            type="button"
            class="text-left p-2 rounded-[var(--radius-sm)] border transition-colors"
            style:background={selectedCellIdx === idx ? 'rgba(63, 43, 29, 0.72)' : 'rgba(12, 7, 4, 0.65)'}
            style:border-color={selectedCellIdx === idx ? '#eccf68' : 'rgba(130, 88, 62, 0.35)'}
            onclick={() => (selectedCellIdx = idx)}
          >
            <div class="h-1 rounded mb-1.5" style:background={item.cell.accent ?? '#ECCF68'}></div>
            <div class="flex items-center justify-between">
              <span class="mono text-[10.5px] text-[var(--text-muted)]">{idx + 1}</span>
              {#if item.inherited}
                <span class="mono text-[9.5px] px-1 rounded bg-[rgba(78,168,155,0.2)] text-[#9be4d9]">G</span>
              {/if}
            </div>
            <div class="text-[12px] font-semibold truncate">{item.cell.label || '—'}</div>
          </button>
        {/each}
      </div>

      {#if selectedCell && selectedRawCell}
        <div class="flex flex-wrap items-end gap-3 pt-2 border-t border-[rgba(130,88,62,0.35)]">
          {#if !onGlobalL0}
            <div class="w-full flex items-center justify-between gap-2 pb-1">
              <label class="flex items-center gap-2 text-[12px] text-[var(--text-secondary)] cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={selectedInherited}
                  onchange={(e) => toggleSelectedCellInherit((e.currentTarget as HTMLInputElement).checked)}
                />
                <span>{t('inheritCellFromGlobal')}</span>
              </label>
              {#if selectedInherited}
                <span class="badge badge-ok">{t('originGlobal')}</span>
              {/if}
            </div>
          {/if}
          <div class="min-w-[200px] flex-1">
            <label class="field-label" for="lcd-cell-label">{t('cellTextLabel', { n: selectedCellIdx + 1 })}</label>
            <input
              id="lcd-cell-label"
              class="field"
              type="text"
              maxlength="16"
              value={selectedCell.label}
              oninput={(e) => {
                detachCellIfInherited();
                selectedRawCell.label = (e.currentTarget as HTMLInputElement).value;
                store.schedulePreview(80);
              }}
            />
          </div>
          <div>
            <span class="field-label">{t('buoyColor')}</span>
            <div class="flex items-center gap-1.5 h-[32px]">
              {#each ACCENTS as hex}
                <button
                  type="button"
                  class="w-5 h-5 rounded-full border transition-transform hover:scale-110"
                  style:background={hex}
                  style:border-color={selectedCell.accent?.toUpperCase() === hex ? '#fff3e8' : 'transparent'}
                  aria-label={t('colorAria', { color: hex })}
                  onclick={() => {
                    detachCellIfInherited();
                    selectedRawCell.accent = hex;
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
              detachCellIfInherited();
              selectedRawCell.label = '';
              store.schedulePreview(40);
            }}
          >
            {t('clear')}
          </button>
          <div class="w-full flex flex-wrap items-center gap-2 pt-1">
            <span class="field-label mb-0">{t('cellIconLabel')}:</span>
            <button type="button" class="btn-secondary py-1 px-2.5 text-[11.5px]" onclick={chooseCellIcon}>
              {t('chooseIcon')}
            </button>
            {#if selectedCell.icon}
              <span class="mono text-[11.5px] text-[var(--text-secondary)] truncate max-w-[220px]">
                {iconFileName(selectedCell.icon)}
              </span>
              <button
                type="button"
                class="btn-ghost py-0.5 px-1.5 text-[var(--text-muted)] hover:text-[#ffb299]"
                aria-label={t('clearIcon')}
                onclick={() => {
                  detachCellIfInherited();
                  selectedRawCell.icon = null;
                  store.schedulePreview(40);
                }}
              >
                ×
              </button>
              <button
                type="button"
                class={['seg-btn py-0.5 px-2.5 text-[11.5px]', { active: Boolean(selectedCell.icon_bg) }]}
                aria-pressed={Boolean(selectedCell.icon_bg)}
                onclick={() => {
                  detachCellIfInherited();
                  selectedRawCell.icon_bg = !selectedRawCell.icon_bg;
                  store.schedulePreview(40);
                }}
              >
                {t('cellIconBg')}
              </button>
            {:else}
              <span class="text-[11.5px] text-[var(--text-muted)]">{t('noIconSelected')}</span>
            {/if}
          </div>
        </div>
      {/if}
    </section>

    <!-- Theme, Waves, Fonts & Silent PWM -->
    <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
      <section class="panel p-4 space-y-3.5">
        <div class="section-head">{t('lcdStyleSection')}</div>

        <div>
          <span class="field-label">{t('lcdThemeLabel')}</span>
          <div class="seg-group w-full">
            <button
              type="button"
              class={['seg-btn flex-1', { active: (cfg.lcd.theme ?? 'admiralty') === 'admiralty' }]}
              onclick={() => setTheme('admiralty')}
            >
              {t('lcdThemeAdmiralty')}
            </button>
            <button
              type="button"
              class={['seg-btn flex-1', { active: cfg.lcd.theme === 'classic' }]}
              onclick={() => setTheme('classic')}
            >
              {t('lcdThemeClassic')}
            </button>
          </div>
        </div>

        <!-- Gerstner/Bayer waves capped at 5 FPS hardware MCU limit in daemon -->
        {#if (cfg.lcd.theme ?? 'admiralty') === 'admiralty'}
          <div class="space-y-2">
            <div class="flex items-center justify-between gap-2">
              <span class="inline-flex items-center gap-1.5 text-[12px] text-[var(--text-secondary)]">
                <span>{t('waveAnimation')}</span>
                <HelpTip text={t('waveAnimationHelp')} />
              </span>
              <div class="seg-group">
                {#each [[0, t('modeOff')], [3, '3 FPS'], [5, '5 FPS']] as [val, lbl]}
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
          <div class="flex justify-between text-[12px] mb-1">
            <span class="inline-flex items-center gap-1.5 text-[var(--text-secondary)]">
              <span>{t('mediaFpsLabel')}</span>
              <HelpTip text={t('mediaFpsHelp')} />
            </span>
            <span class="mono">{displayMediaFps} FPS</span>
          </div>
          <input
            type="range"
            class="w-full"
            min="1"
            max="12"
            step="1"
            value={displayMediaFps}
            oninput={(e) => {
              cfg.lcd.media_fps = Number((e.currentTarget as HTMLInputElement).value);
            }}
          />
        </div>

        <div>
          <span class="field-label">{t('statusPosLabel')}</span>
          <div class="seg-group w-full">
            {#each [['top', t('statusPosTopLeft')], ['top_center', t('statusPosTopCenter')]] as [pos, title]}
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
            <span class="text-[var(--text-secondary)]">{t('labelSize')}</span>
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
              <span>{t('numSize')}</span>
              <HelpTip text={t('numSizeHelp')} />
            </span>
            <span class="mono">{cfg.lcd.cell_num_px < 1 ? t('hidden') : `${cfg.lcd.cell_num_px.toFixed(0)} px`}</span>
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
          <h3 class="serif text-[16px] font-bold text-[#eccf68]">{t('brightnessAndSleep')}</h3>
          <div class="flex items-center gap-1.5">
            <span class="badge badge-ok">{t('noWhineBadge')}</span>
            <HelpTip text={t('quietBrightnessHelp')} />
          </div>
        </div>

        <div class="flex items-center justify-between gap-2">
          <BrassToggle
            checked={store.daemon?.led_on ?? false}
            label={t('puckLedLabel')}
            disabled={!store.daemon}
            ontoggle={() => store.sendControl('toggle_led')}
          />
          {#if !store.daemon}
            <span class="text-[11px] text-[var(--text-muted)]">{t('puckLedOfflineHint')}</span>
          {/if}
        </div>

        <div>
          <div class="flex justify-between text-[12px] mb-1">
            <span class="text-[var(--text-secondary)]">{t('screenBrightness')}</span>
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
              <label class="field-label mb-0" for="idle-sleep">{t('idleSleepLabel')}</label>
              <HelpTip text={t('idleSleepHelp')} />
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
              label={t('sleepLedOff')}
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
          <h3 class="serif text-[16px] font-bold text-[#eccf68]">{t('screensaverTitle')}</h3>
          <p class="text-[12px] text-[var(--text-secondary)]">
            {t('screensaverSubtitle')}
          </p>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          {#if ffmpegInstalled === true}
            <span class="badge badge-ok" title={t('ffmpegReadyTip')}>{t('ffmpegReady')}</span>
          {:else if ffmpegInstalled === false}
            <button
              type="button"
              class="btn-secondary py-1 px-2.5 text-[11.5px]"
              title={t('ffmpegInstallTip')}
              disabled={ffmpegBusy}
              onclick={triggerFfmpegInstall}
            >
              {t('ffmpegInstallBtn')}
            </button>
            <button
              type="button"
              class="btn-ghost py-1 px-2 text-[11px]"
              onclick={refreshFfmpegStatus}
            >
              {t('ffmpegRecheck')}
            </button>
          {/if}
          <BrassToggle
            checked={cfg.screensaver.enabled}
            label={t('enable')}
            ontoggle={(next) => (cfg.screensaver.enabled = next)}
          />
        </div>
      </div>

      <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
        <div>
          <label class="field-label" for="ss-start">{t('ssStartAfter')}</label>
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
          <label class="field-label" for="ss-interval">{t('ssInterval')}</label>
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
              <span>{t('ssFps')}</span>
              <HelpTip text={t('ssFpsHelp')} />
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
          placeholder={t('ssPlaceholder')}
          bind:value={newPathInput}
          onkeydown={(e) => {
            if (e.key === 'Enter') addScreensaverPath();
          }}
        />
        <button type="button" class="btn-secondary" onclick={browseFiles}>
          {t('ssBrowseFile')}
        </button>
        <button type="button" class="btn-secondary" onclick={browseFolder}>
          {t('ssBrowseFolder')}
        </button>
        <button type="button" class="btn-primary" onclick={addScreensaverPath}>
          {t('add')}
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
                {t('remove')}
              </button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="text-[12px] text-[var(--text-muted)]">
          {t('ssEmptyList')}
        </p>
      {/if}
    </section>
  </div>
{/if}
