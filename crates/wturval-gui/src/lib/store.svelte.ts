import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  daemonControl,
  getDaemonStatus,
  inspectIntegrations,
  listButtonCatalog,
  loadConfig,
  renderLcdPreview,
  saveConfig,
  startDaemon,
  stopDaemon,
} from './api';
import { i18n, t, type Lang } from './i18n.svelte';
import type {
  Action,
  AppConfig,
  AxisConfig,
  ButtonBinding,
  ButtonMeta,
  DaemonStatus,
  IntegrationStatus,
  LayerConfig,
  LcdCellConfig,
  LcdMode,
  NavTab,
  ProfileConfig,
} from './types';

function emptyCells(): LcdCellConfig[] {
  return Array.from({ length: 12 }, () => ({ label: '', accent: '#ECCF68' }));
}

function daemonMetaEqual(a: DaemonStatus | null, b: DaemonStatus | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  if (
    a.hid_connected !== b.hid_connected ||
    a.lcd_connected !== b.lcd_connected ||
    a.active_process !== b.active_process ||
    a.profile_name !== b.profile_name ||
    a.layer_name !== b.layer_name ||
    a.layer_index !== b.layer_index ||
    a.global_overlay_layer !== b.global_overlay_layer ||
    a.lcd_mode !== b.lcd_mode ||
    a.lock_rotation !== b.lock_rotation ||
    a.lock_translation !== b.lock_translation ||
    a.dominant_axis !== b.dominant_axis ||
    a.led_on !== b.led_on ||
    a.soft_brightness !== b.soft_brightness ||
    a.idle_phase !== b.idle_phase ||
    Math.round(a.hid_gap_avg_ms * 10) !== Math.round(b.hid_gap_avg_ms * 10) ||
    Math.round(a.hid_gap_max_ms * 10) !== Math.round(b.hid_gap_max_ms * 10) ||
    a.hid_burst_max !== b.hid_burst_max ||
    Math.round(a.lcd_send_ms * 10) !== Math.round(b.lcd_send_ms * 10) ||
    a.lcd_packet_bytes !== b.lcd_packet_bytes ||
    a.pressed_buttons.length !== b.pressed_buttons.length
  ) {
    return false;
  }
  for (let i = 0; i < a.pressed_buttons.length; i++) {
    if (a.pressed_buttons[i] !== b.pressed_buttons[i]) return false;
  }
  return true;
}

export function normalizeLayerCells(layer: LayerConfig): void {
  while (layer.lcd_cells.length < 12) {
    layer.lcd_cells.push({ label: '', accent: '#ECCF68' });
  }
  if (layer.lcd_cells.length > 12) {
    layer.lcd_cells.length = 12;
  }
}

const MIN_PRESS_FLASH_MS = 65;

export class AppStore {
  config = $state<AppConfig | null>(null);
  snapshot = $state<string>('');
  configPath = $state<string>('');
  buttons = $state<ButtonMeta[]>([]);
  integrations = $state<IntegrationStatus[]>([]);
  daemon = $state<DaemonStatus | null>(null);

  activeTab = $state<NavTab>('buttons');
  profileIdx = $state<number>(0);
  layerIdx = $state<number>(0);
  selectedButtonId = $state<string>('key1');

  lcdPreviewUrl = $state<string | null>(null);
  previewMode = $state<LcdMode>('keys');
  previewPhase = 0;
  private previewInFlight = false;
  loading = $state<boolean>(true);
  saving = $state<boolean>(false);
  daemonBusy = $state<boolean>(false);
  toast = $state<{ kind: 'ok' | 'warn' | 'error'; text: string } | null>(null);
  loadError = $state<string | null>(null);

  windowFocused = $state<boolean>(true);
  docHidden = $state<boolean>(false);
  guiActive = $derived(!this.docHidden && this.windowFocused);

  // Non-reactive high-frequency 6DoF telemetry channel (direct binary WebSocket)
  wsConnected = $state<boolean>(false);
  livePressedMask = $state<number>(0);
  liveAxes: [number, number, number, number, number, number] = [0, 0, 0, 0, 0, 0];
  private axesListeners = new Set<(axes: readonly number[]) => void>();
  private buttonListeners = new Set<(mask: number) => void>();
  private axesWs: WebSocket | null = null;
  private wsReconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private lastWsAxesMs = 0;
  private rawHeldMask = 0;
  private pressHoldUntil = new Float64Array(32);
  private pressExpiryTimer: ReturnType<typeof setTimeout> | null = null;
  private unlistenFocus: (() => void) | null = null;
  private onWinFocus = (): void => {
    this.windowFocused = true;
    this.syncGuiContextToDaemon();
  };
  private onWinBlur = (): void => {
    this.windowFocused = false;
  };
  private onVisChange = (): void => {
    this.docHidden = document.hidden;
  };

  shouldAnimateAxes(): boolean {
    if (this.docHidden) return false;
    if (
      !this.windowFocused &&
      this.daemon !== null &&
      this.daemon.profile_name !== 'Global' &&
      this.daemon.profile_name !== 'Desktop'
    ) {
      return false;
    }
    return true;
  }

  private syncDisplayedMask(now: number): void {
    let displayed = this.rawHeldMask >>> 0;
    let soonest = Infinity;
    for (let i = 0; i < 32; i++) {
      const until = this.pressHoldUntil[i];
      if (until > now) {
        displayed = (displayed | (1 << i)) >>> 0;
        if (until < soonest) soonest = until;
      } else if (until > 0) {
        this.pressHoldUntil[i] = 0;
      }
    }
    if (displayed !== this.livePressedMask) {
      this.livePressedMask = displayed;
      for (const cb of this.buttonListeners) {
        cb(displayed);
      }
    }
    if (this.pressExpiryTimer) {
      clearTimeout(this.pressExpiryTimer);
      this.pressExpiryTimer = null;
    }
    if (soonest < Infinity && !this.stopped) {
      const wait = Math.max(8, Math.ceil(soonest - now) + 2);
      this.pressExpiryTimer = setTimeout(() => {
        this.pressExpiryTimer = null;
        this.syncDisplayedMask(performance.now());
      }, wait);
    }
  }

  pressedButtonIds = $derived.by<string[]>(() => {
    if (this.wsConnected) {
      const mask = this.livePressedMask >>> 0;
      if (mask === 0) return [];
      const out: string[] = [];
      for (let i = 0; i < this.buttons.length && i < 32; i++) {
        if (((mask >>> i) & 1) !== 0) {
          out.push(this.buttons[i].id);
        }
      }
      return out;
    }
    return this.daemon?.pressed_buttons ?? [];
  });

  private pollTimer: ReturnType<typeof setTimeout> | null = null;
  private previewTimer: ReturnType<typeof setTimeout> | null = null;
  private toastTimer: ReturnType<typeof setTimeout> | null = null;
  private lastDaemonLayerSig: string | null = null;
  private stopped = false;

  onAxes(cb: (axes: readonly number[]) => void): () => void {
    this.axesListeners.add(cb);
    cb(this.liveAxes);
    return () => {
      this.axesListeners.delete(cb);
    };
  }

  onButtons(cb: (mask: number) => void): () => void {
    this.buttonListeners.add(cb);
    cb(this.livePressedMask >>> 0);
    return () => {
      this.buttonListeners.delete(cb);
    };
  }

  private pushAxes(axes: ArrayLike<number>): void {
    if (axes.length < 6) return;
    this.liveAxes[0] = axes[0];
    this.liveAxes[1] = axes[1];
    this.liveAxes[2] = axes[2];
    this.liveAxes[3] = axes[3];
    this.liveAxes[4] = axes[4];
    this.liveAxes[5] = axes[5];
    for (const cb of this.axesListeners) {
      cb(this.liveAxes);
    }
  }

  dirty = $derived.by(() => {
    if (!this.config) return false;
    return JSON.stringify(this.config) !== this.snapshot;
  });

  activeProfile = $derived.by<ProfileConfig | null>(() => {
    if (!this.config || this.config.profiles.length === 0) return null;
    const idx = Math.min(this.profileIdx, this.config.profiles.length - 1);
    return this.config.profiles[idx] ?? null;
  });

  activeLayer = $derived.by<LayerConfig | null>(() => {
    const p = this.activeProfile;
    if (!p || p.layers.length === 0) return null;
    const idx = Math.min(this.layerIdx, p.layers.length - 1);
    return p.layers[idx] ?? null;
  });

  selectedButton = $derived.by<ButtonMeta | null>(() => {
    return this.buttons.find((b) => b.id === this.selectedButtonId) ?? this.buttons[0] ?? null;
  });

  globalProfileIndex = $derived.by<number>(() => {
    if (!this.config || this.config.profiles.length === 0) return 0;
    const idx = this.config.profiles.findIndex((p) => p.process_names.length === 0);
    return idx >= 0 ? idx : 0;
  });

  globalProfile = $derived.by<ProfileConfig | null>(() => {
    if (!this.config || this.config.profiles.length === 0) return null;
    return this.config.profiles[this.globalProfileIndex] ?? null;
  });

  isGlobalProfile = $derived.by<boolean>(() => {
    return this.profileIdx === this.globalProfileIndex;
  });

  functionKeyIndex(id: string): number | null {
    if (!id.startsWith('key')) return null;
    const n = Number(id.slice(3));
    return Number.isInteger(n) && n >= 1 && n <= 12 ? n - 1 : null;
  }

  isActionActive(a: Action | null | undefined): boolean {
    return Boolean(a && a.type !== 'none');
  }

  isLayerSwitchAction(a: Action | null | undefined): boolean {
    return Boolean(
      a && (a.type === 'next_layer' || a.type === 'switch_layer' || a.type === 'toggle_global_layer'),
    );
  }

  bindingHasLayerSwitch(b: ButtonBinding | null | undefined): boolean {
    return this.isLayerSwitchAction(b?.short) || this.isLayerSwitchAction(b?.long);
  }

  getButtonOrigin(buttonId: string): 'global' | 'layer0' | 'local' | 'disabled' | 'none' {
    const p = this.activeProfile;
    const l = this.activeLayer;
    const gL0 = this.globalProfile?.layers[0] ?? null;
    if (!p || !l) return 'none';

    const fIdx = this.functionKeyIndex(buttonId);
    const onGlobalL0 = this.isGlobalProfile && this.layerIdx === 0;
    if (fIdx !== null) {
      if (!onGlobalL0 && l.lcd_cells[fIdx]?.inherit_global) {
        return 'global';
      }
      const own = l.bindings[buttonId];
      if (own) {
        if (!this.isActionActive(own.short) && !this.isActionActive(own.long)) {
          return 'disabled';
        }
        return 'local';
      }
      if (this.layerIdx > 0 && this.bindingHasLayerSwitch(p.layers[0]?.bindings[buttonId])) {
        return 'layer0';
      }
      return 'none';
    }

    const own = l.bindings[buttonId];
    if (own) {
      if (!this.isActionActive(own.short) && !this.isActionActive(own.long)) {
        return onGlobalL0 ? 'none' : 'disabled';
      }
      return 'local';
    }
    if (this.layerIdx > 0 && p.layers[0]?.bindings[buttonId]) {
      return 'layer0';
    }
    if (!this.isGlobalProfile && gL0?.bindings[buttonId]) {
      return 'global';
    }
    return 'none';
  }

  resolveBinding(buttonId: string): ButtonBinding | null {
    const p = this.activeProfile;
    const l = this.activeLayer;
    const gL0 = this.globalProfile?.layers[0] ?? null;
    if (!p || !l) return null;

    const fIdx = this.functionKeyIndex(buttonId);
    const onGlobalL0 = this.isGlobalProfile && this.layerIdx === 0;
    if (fIdx !== null) {
      if (!onGlobalL0 && l.lcd_cells[fIdx]?.inherit_global) {
        return gL0?.bindings[buttonId] ?? null;
      }
      if (l.bindings[buttonId]) return l.bindings[buttonId];
      if (this.layerIdx > 0 && this.bindingHasLayerSwitch(p.layers[0]?.bindings[buttonId])) {
        return p.layers[0]?.bindings[buttonId] ?? null;
      }
      return null;
    }

    if (l.bindings[buttonId]) return l.bindings[buttonId];
    if (this.layerIdx > 0 && p.layers[0]?.bindings[buttonId]) {
      return p.layers[0].bindings[buttonId];
    }
    if (!this.isGlobalProfile && gL0?.bindings[buttonId]) {
      return gL0.bindings[buttonId];
    }
    return null;
  }

  resolveLcdCell(cellIdx: number): { cell: LcdCellConfig; inherited: boolean } {
    const p = this.activeProfile;
    const l = this.activeLayer;
    const gCell = this.globalProfile?.layers[0]?.lcd_cells[cellIdx];
    const localCell = l?.lcd_cells[cellIdx] ?? { label: '', accent: '#ECCF68' };
    const onGlobalL0 = this.isGlobalProfile && this.layerIdx === 0;
    if (!onGlobalL0 && localCell.inherit_global) {
      return {
        cell: gCell ?? { label: '', accent: '#ECCF68' },
        inherited: true,
      };
    }
    const keyId = `key${cellIdx + 1}`;
    if (
      this.layerIdx > 0 &&
      !localCell.label &&
      !localCell.icon &&
      !l?.bindings[keyId] &&
      this.bindingHasLayerSwitch(p?.layers[0]?.bindings[keyId])
    ) {
      return {
        cell: p?.layers[0]?.lcd_cells[cellIdx] ?? { label: '', accent: '#ECCF68' },
        inherited: true,
      };
    }
    return { cell: localCell, inherited: false };
  }

  resolveAxisConfig(profile: ProfileConfig): AxisConfig {
    const g = this.globalProfile;
    if (!g || profile === g) return profile.axis;
    return {
      deadzone: profile.inherit_curve ? g.axis.deadzone : profile.axis.deadzone,
      curve: profile.inherit_curve ? g.axis.curve : profile.axis.curve,
      sensitivity: profile.inherit_axes ? g.axis.sensitivity : profile.axis.sensitivity,
      invert: profile.inherit_axes ? g.axis.invert : profile.axis.invert,
      global_speed: profile.inherit_axes ? g.axis.global_speed : profile.axis.global_speed,
      dominant_axis: profile.inherit_axes ? g.axis.dominant_axis : profile.axis.dominant_axis,
      lock_rotation: profile.inherit_axes ? g.axis.lock_rotation : profile.axis.lock_rotation,
      lock_translation: profile.inherit_axes ? g.axis.lock_translation : profile.axis.lock_translation,
    };
  }

  resetButtonToGlobal(buttonId: string): void {
    const l = this.activeLayer;
    if (!l || (this.isGlobalProfile && this.layerIdx === 0)) return;
    delete l.bindings[buttonId];
    const fIdx = this.functionKeyIndex(buttonId);
    if (fIdx !== null && l.lcd_cells[fIdx]) {
      l.lcd_cells[fIdx].inherit_global = true;
    }
    this.schedulePreview(40);
  }

  disableButtonLocally(buttonId: string): void {
    const l = this.activeLayer;
    if (!l || (this.isGlobalProfile && this.layerIdx === 0)) return;
    const fIdx = this.functionKeyIndex(buttonId);
    if (fIdx !== null && l.lcd_cells[fIdx]) {
      l.lcd_cells[fIdx].inherit_global = false;
    }
    l.bindings[buttonId] = { short: { type: 'none' }, long: null };
    this.schedulePreview(40);
  }

  promoteButtonToGlobal(buttonId: string): void {
    const gL0 = this.globalProfile?.layers[0];
    const l = this.activeLayer;
    if (!gL0 || !l || (this.isGlobalProfile && this.layerIdx === 0)) return;
    const resolved = this.resolveBinding(buttonId);
    if (resolved) {
      gL0.bindings[buttonId] = structuredClone($state.snapshot(resolved) as ButtonBinding);
    } else {
      delete gL0.bindings[buttonId];
    }
    const fIdx = this.functionKeyIndex(buttonId);
    if (fIdx !== null && l.lcd_cells[fIdx]) {
      const cell = this.resolveLcdCell(fIdx).cell;
      gL0.lcd_cells[fIdx] = {
        ...structuredClone($state.snapshot(cell) as LcdCellConfig),
        inherit_global: false,
      };
    }
    this.schedulePreview(40);
    this.notify('ok', t('toastPromotedToGlobal'));
  }

  async init(): Promise<void> {
    this.loading = true;
    this.loadError = null;
    try {
      const [payload, catalog, ints] = await Promise.all([
        loadConfig(),
        listButtonCatalog(),
        inspectIntegrations(),
      ]);
      for (const p of payload.config.profiles) {
        for (const l of p.layers) {
          normalizeLayerCells(l);
        }
      }
      this.config = payload.config;
      this.configPath = payload.path;
      const cfgLang: Lang = payload.config.language === 'en' ? 'en' : 'ru';
      this.config.language = cfgLang;
      i18n.setLang(cfgLang);
      this.snapshot = JSON.stringify(this.config);
      this.buttons = catalog;
      this.integrations = ints;
      if (catalog.length > 0 && !catalog.some((b) => b.id === this.selectedButtonId)) {
        this.selectedButtonId = catalog[0].id;
      }
      this.schedulePreview(0);
      this.attachWindowListeners();
      this.syncGuiContextToDaemon();
      this.connectAxesWs();
      this.startPolling();
    } catch (e) {
      this.loadError = e instanceof Error ? e.message : String(e);
    } finally {
      this.loading = false;
    }
  }

  private attachWindowListeners(): void {
    if (typeof window === 'undefined') return;
    this.docHidden = document.hidden;
    this.windowFocused = document.hasFocus();
    window.addEventListener('focus', this.onWinFocus);
    window.addEventListener('blur', this.onWinBlur);
    document.addEventListener('visibilitychange', this.onVisChange);
    if ('__TAURI_INTERNALS__' in window) {
      void getCurrentWindow()
        .onFocusChanged(({ payload }) => {
          this.windowFocused = payload;
          if (payload) this.syncGuiContextToDaemon();
        })
        .then((unlisten) => {
          if (this.stopped) {
            unlisten();
          } else {
            this.unlistenFocus = unlisten;
          }
        })
        .catch(() => {});
    }
  }

  private connectAxesWs(): void {
    if (this.stopped) return;
    if (this.wsReconnectTimer) {
      clearTimeout(this.wsReconnectTimer);
      this.wsReconnectTimer = null;
    }
    try {
      const ws = new WebSocket('ws://127.0.0.1:38413/ws/axes');
      ws.binaryType = 'arraybuffer';
      ws.onopen = () => {
        this.wsConnected = true;
      };
      ws.onmessage = (ev) => {
        if (ev.data instanceof ArrayBuffer && ev.data.byteLength >= 24) {
          const now = performance.now();
          this.lastWsAxesMs = now;
          this.pushAxes(new Float32Array(ev.data, 0, 6));
          if (ev.data.byteLength >= 28) {
            const view = new DataView(ev.data);
            const currentMask = view.getUint32(24, true) >>> 0;
            const latchedMask =
              ev.data.byteLength >= 32 ? view.getUint32(28, true) >>> 0 : currentMask;
            const anyMask = (latchedMask | currentMask) >>> 0;
            const pulseMask = (latchedMask & ~currentMask) >>> 0;
            for (let i = 0; i < 32; i++) {
              const bit = 1 << i;
              const isNew = (anyMask & bit) !== 0 && ((this.rawHeldMask & bit) === 0 || (pulseMask & bit) !== 0);
              if (isNew) {
                const target = now + MIN_PRESS_FLASH_MS;
                if (target > this.pressHoldUntil[i]) {
                  this.pressHoldUntil[i] = target;
                }
              }
            }
            this.rawHeldMask = currentMask;
            this.syncDisplayedMask(now);
          }
        }
      };
      ws.onerror = () => {
        ws.close();
      };
      ws.onclose = () => {
        if (this.axesWs === ws) this.axesWs = null;
        this.wsConnected = false;
        this.rawHeldMask = 0;
        this.pressHoldUntil.fill(0);
        if (this.pressExpiryTimer) {
          clearTimeout(this.pressExpiryTimer);
          this.pressExpiryTimer = null;
        }
        this.livePressedMask = 0;
        for (const cb of this.buttonListeners) {
          cb(0);
        }
        if (!this.stopped) {
          this.wsReconnectTimer = setTimeout(() => this.connectAxesWs(), 1000);
        }
      };
      this.axesWs = ws;
    } catch {
      if (!this.stopped) {
        this.wsReconnectTimer = setTimeout(() => this.connectAxesWs(), 1000);
      }
    }
  }

  destroy(): void {
    this.stopped = true;
    if (typeof window !== 'undefined') {
      window.removeEventListener('focus', this.onWinFocus);
      window.removeEventListener('blur', this.onWinBlur);
      document.removeEventListener('visibilitychange', this.onVisChange);
    }
    this.unlistenFocus?.();
    this.unlistenFocus = null;
    if (this.pressExpiryTimer) {
      clearTimeout(this.pressExpiryTimer);
      this.pressExpiryTimer = null;
    }
    if (this.wsReconnectTimer) {
      clearTimeout(this.wsReconnectTimer);
      this.wsReconnectTimer = null;
    }
    if (this.axesWs) {
      this.axesWs.close();
      this.axesWs = null;
    }
    this.axesListeners.clear();
    this.buttonListeners.clear();
    if (this.pollTimer) clearTimeout(this.pollTimer);
    if (this.previewTimer) clearTimeout(this.previewTimer);
    if (this.toastTimer) clearTimeout(this.toastTimer);
  }

  notify(kind: 'ok' | 'warn' | 'error', text: string): void {
    this.toast = { kind, text };
    if (this.toastTimer) clearTimeout(this.toastTimer);
    this.toastTimer = setTimeout(() => {
      this.toast = null;
    }, 3600);
  }

  private startPolling(): void {
    const tick = async () => {
      if (this.stopped) return;
      const next = await getDaemonStatus();
      if (next?.lcd_mode && next.lcd_mode !== this.daemon?.lcd_mode) {
        this.previewMode = next.lcd_mode;
        this.schedulePreview(0);
      }
      if (!daemonMetaEqual(this.daemon, next)) {
        this.daemon = next;
      }
      const sig = next
        ? `${next.profile_name}:${next.layer_index}:${next.global_overlay_layer ?? ''}`
        : null;
      if (
        sig !== null &&
        this.lastDaemonLayerSig !== null &&
        sig !== this.lastDaemonLayerSig &&
        next &&
        next.global_overlay_layer == null &&
        this.activeProfile?.name === next.profile_name
      ) {
        const clamped = Math.min(next.layer_index, Math.max(0, this.activeProfile.layers.length - 1));
        if (this.layerIdx !== clamped) {
          this.layerIdx = clamped;
          this.schedulePreview(0);
        }
      }
      this.lastDaemonLayerSig = sig;
      if (next?.last_axes && performance.now() - this.lastWsAxesMs > 600) {
        this.pushAxes(next.last_axes);
      } else if (!next && performance.now() - this.lastWsAxesMs > 600) {
        this.pushAxes([0, 0, 0, 0, 0, 0]);
      }
      const delay = next === null
        ? 1500
        : this.docHidden
          ? 2500
          : !this.windowFocused
            ? 1200
            : 400;
      this.pollTimer = setTimeout(tick, delay);
    };
    void tick();
  }

  async refreshPreviewFrame(): Promise<void> {
    if (!this.config || this.previewInFlight) return;
    this.previewInFlight = true;
    try {
      const plain = $state.snapshot(this.config) as AppConfig;
      const url = await renderLcdPreview(
        this.profileIdx,
        this.layerIdx,
        plain,
        this.previewMode,
        this.previewPhase,
      );
      if (url) this.lcdPreviewUrl = url;
    } catch {
      // Keep last valid preview if transient error occurs
    } finally {
      this.previewInFlight = false;
    }
  }

  schedulePreview(delayMs = 120): void {
    if (this.previewTimer) clearTimeout(this.previewTimer);
    this.previewTimer = setTimeout(() => {
      void this.refreshPreviewFrame();
    }, delayMs);
  }

  async save(): Promise<void> {
    if (!this.config || this.saving) return;
    this.saving = true;
    try {
      const plain = $state.snapshot(this.config) as AppConfig;
      const res = await saveConfig(plain);
      this.snapshot = JSON.stringify(plain);
      if (res.daemon_reloaded) {
        this.notify('ok', t('toastSavedApplied'));
      } else {
        this.notify('warn', t('toastSavedNoDaemon'));
      }
    } catch (e) {
      this.notify('error', t('toastSaveError', { error: e instanceof Error ? e.message : String(e) }));
    } finally {
      this.saving = false;
    }
  }

  async setLanguage(next: Lang): Promise<void> {
    i18n.setLang(next);
    if (!this.config) return;
    const wasDirty = this.dirty;
    this.config.language = next;
    if (!wasDirty) {
      try {
        const plain = $state.snapshot(this.config) as AppConfig;
        await saveConfig(plain);
        this.snapshot = JSON.stringify(plain);
      } catch {
        // localStorage already updated; user can save manually later
      }
    }
  }

  revert(): void {
    if (!this.snapshot) return;
    this.config = JSON.parse(this.snapshot) as AppConfig;
    this.profileIdx = Math.min(this.profileIdx, Math.max(0, this.config.profiles.length - 1));
    this.layerIdx = 0;
    this.schedulePreview(0);
    this.notify('warn', t('toastReverted'));
  }

  async refreshIntegrations(): Promise<void> {
    this.integrations = await inspectIntegrations();
  }

  async sendControl(action: string, value?: number): Promise<void> {
    const ok = await daemonControl(action, value);
    if (!ok) {
      this.notify('warn', t('toastDaemonOffline'));
    }
  }

  async launchDaemon(): Promise<void> {
    if (this.daemonBusy) return;
    this.daemonBusy = true;
    try {
      const raw = await startDaemon();
      const msg = raw === 'Демон запущен'
        ? t('daemonStarted')
        : raw === 'Демон уже запущен'
          ? t('daemonAlreadyRunning')
          : raw.startsWith('Команда запуска отправлена')
            ? t('daemonStartSent')
            : raw;
      this.daemon = await getDaemonStatus();
      if (this.daemon && !this.wsConnected && !this.axesWs) {
        this.connectAxesWs();
      }
      this.notify(this.daemon ? 'ok' : 'warn', msg);
    } catch (e) {
      this.notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      this.daemonBusy = false;
    }
  }

  async haltDaemon(): Promise<void> {
    if (this.daemonBusy) return;
    this.daemonBusy = true;
    try {
      await stopDaemon();
      if (this.axesWs) {
        this.axesWs.close();
        this.axesWs = null;
      }
      this.daemon = null;
      this.pushAxes([0, 0, 0, 0, 0, 0]);
      this.notify('warn', t('toastDaemonStopped'));
    } catch (e) {
      this.notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      this.daemonBusy = false;
    }
  }

  syncGuiContextToDaemon(): void {
    if (!this.windowFocused || this.docHidden || !this.config) return;
    void daemonControl('set_gui_context', undefined, `${this.profileIdx}:${this.layerIdx}`);
  }

  selectProfile(idx: number): void {
    this.profileIdx = idx;
    this.layerIdx = 0;
    this.schedulePreview(0);
    this.syncGuiContextToDaemon();
  }

  selectLayer(idx: number): void {
    this.layerIdx = idx;
    this.schedulePreview(0);
    this.syncGuiContextToDaemon();
  }

  addProfile(name: string): void {
    if (!this.config) return;
    const clean = name.trim();
    if (!clean) return;
    const newProfile: ProfileConfig = {
      name: clean,
      process_names: [],
      output_mode: 'emulate2d',
      udp_port: null,
      inherit_curve: true,
      inherit_axes: true,
      axis: {
        deadzone: 0.04,
        curve: { type: 'exponential', power: 1.5 },
        sensitivity: [1, 1, 1, 1, 1, 1],
        invert: [false, false, false, false, false, false],
        global_speed: 1.0,
        dominant_axis: false,
        lock_rotation: false,
        lock_translation: false,
      },
      layers: [
        {
          name: t('defaultLayerMain'),
          lcd_cells: emptyCells(),
          bindings: {},
        },
      ],
    };
    this.config.profiles.push(newProfile);
    this.profileIdx = this.config.profiles.length - 1;
    this.layerIdx = 0;
    this.schedulePreview(0);
  }

  deleteActiveProfile(): void {
    if (!this.config || this.config.profiles.length <= 1 || this.isGlobalProfile) return;
    this.config.profiles.splice(this.profileIdx, 1);
    this.profileIdx = Math.max(0, this.profileIdx - 1);
    this.layerIdx = 0;
    this.schedulePreview(0);
  }

  renameActiveProfile(name: string): void {
    if (!this.activeProfile || this.isGlobalProfile) return;
    const clean = name.trim();
    if (!clean) return;
    this.activeProfile.name = clean;
    this.schedulePreview(0);
  }

  addLayer(name?: string): void {
    const p = this.activeProfile;
    if (!p) return;
    p.layers.push({
      name: name?.trim() || t('defaultLayerN', { n: p.layers.length + 1 }),
      lcd_cells: emptyCells(),
      bindings: {},
    });
    this.layerIdx = p.layers.length - 1;
    this.schedulePreview(0);
  }

  renameActiveLayer(name: string): void {
    if (!this.activeLayer) return;
    const clean = name.trim();
    if (!clean) return;
    this.activeLayer.name = clean;
    this.schedulePreview(0);
  }

  deleteActiveLayer(): void {
    const p = this.activeProfile;
    if (!p || p.layers.length <= 1) return;
    p.layers.splice(this.layerIdx, 1);
    this.layerIdx = Math.max(0, this.layerIdx - 1);
    this.schedulePreview(0);
  }
}

export const store = new AppStore();
