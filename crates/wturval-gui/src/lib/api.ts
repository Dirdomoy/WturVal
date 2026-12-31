import { invoke } from '@tauri-apps/api/core';
import type {
  AppConfig,
  ButtonMeta,
  ConfigPayload,
  DaemonStatus,
  IntegrationStatus,
  LcdMode,
  SaveResult,
} from './types';

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export const isTauri = (): boolean =>
  typeof window !== 'undefined' && Boolean(window.__TAURI_INTERNALS__);

const FALLBACK_BUTTONS: ButtonMeta[] = [
  ...Array.from({ length: 12 }, (_, i) => ({
    id: `key${i + 1}`,
    name: String(i + 1),
    long_press_label: null,
    function_index: i,
  })),
  { id: 'esc', name: 'ESC', long_press_label: null, function_index: null },
  { id: 'enter', name: 'ENTER', long_press_label: null, function_index: null },
  { id: 'tab', name: 'TAB', long_press_label: null, function_index: null },
  { id: 'shift', name: 'SHIFT', long_press_label: null, function_index: null },
  { id: 'ctrl', name: 'CTRL', long_press_label: null, function_index: null },
  { id: 'alt', name: 'ALT', long_press_label: null, function_index: null },
  { id: 'space', name: 'SPACE', long_press_label: null, function_index: null },
  { id: 'menu', name: 'MENU', long_press_label: null, function_index: null },
  { id: 'delete', name: 'DELETE', long_press_label: null, function_index: null },
  { id: 'v1', name: 'V1', long_press_label: null, function_index: null },
  { id: 'v2', name: 'V2', long_press_label: null, function_index: null },
  { id: 'v3', name: 'V3', long_press_label: null, function_index: null },
  { id: 'roll', name: 'Roll +90', long_press_label: 'Roll -90', function_index: null },
  { id: 'top', name: 'Top', long_press_label: 'Bottom', function_index: null },
  { id: 'lock', name: 'Lock', long_press_label: null, function_index: null },
  { id: 'front', name: 'Front', long_press_label: 'Back', function_index: null },
  { id: 'right', name: 'Right', long_press_label: 'Left', function_index: null },
  { id: 'iso1', name: 'ISO1', long_press_label: 'ISO2', function_index: null },
  { id: 'fit', name: 'Fit', long_press_label: null, function_index: null },
];

const FALLBACK_CONFIG: AppConfig = {
  lcd: {
    soft_brightness: 0.5,
    use_hw_pwm: false,
    hw_brightness: 100,
    idle_sleep_secs: 600,
    idle_turn_off_led: true,
    status_position: 'top',
    theme: 'admiralty',
    wave_fps: 5,
    media_fps: 10,
    cell_label_px: 18,
    cell_num_px: 13,
  },
  screensaver: {
    enabled: false,
    start_after_secs: 240,
    interval_secs: 15,
    max_fps: 12,
    paths: [],
  },
  language: 'en',
  long_press_ms: 450,
  udp_port: 38412,
  profiles: [
    {
      name: 'Global',
      process_names: [],
      output_mode: 'emulate2d',
      udp_port: null,
      inherit_curve: false,
      inherit_axes: false,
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
          name: '2D / System',
          lcd_cells: [
            { label: 'Copy', accent: '#932B35' },
            { label: 'Paste', accent: '#F3E3CC' },
            { label: 'Undo', accent: '#FEBC90' },
            { label: 'Redo', accent: '#FEBC90' },
            { label: 'Mute', accent: '#932B35' },
            { label: 'Play', accent: '#4EA89B' },
            { label: 'Back', accent: '#4EA89B' },
            { label: 'Fwd', accent: '#4EA89B' },
            { label: 'Tab -', accent: '#ECCF68' },
            { label: 'Tab +', accent: '#ECCF68' },
            { label: 'LED', accent: '#4EA89B' },
            { label: 'Layer', accent: '#ECCF68' },
          ],
          bindings: {
            key1: { short: { type: 'combo', keys: ['Ctrl', 'C'] }, long: null },
            key2: { short: { type: 'combo', keys: ['Ctrl', 'V'] }, long: null },
            key3: { short: { type: 'combo', keys: ['Ctrl', 'Z'] }, long: null },
            key4: { short: { type: 'combo', keys: ['Ctrl', 'Shift', 'Z'] }, long: null },
            key5: { short: { type: 'key', key: 'VolumeMute' }, long: null },
            key6: { short: { type: 'key', key: 'MediaPlayPause' }, long: null },
            key7: { short: { type: 'combo', keys: ['Alt', 'Left'] }, long: null },
            key8: { short: { type: 'combo', keys: ['Alt', 'Right'] }, long: null },
            key9: { short: { type: 'combo', keys: ['Ctrl', 'Shift', 'Tab'] }, long: null },
            key10: { short: { type: 'combo', keys: ['Ctrl', 'Tab'] }, long: null },
            key11: { short: { type: 'toggle_led' }, long: null },
            key12: { short: { type: 'next_layer' }, long: null },
            esc: { short: { type: 'key', key: 'Esc' }, long: null },
            tab: { short: { type: 'key', key: 'Tab' }, long: null },
            enter: { short: { type: 'key', key: 'Enter' }, long: null },
            delete: { short: { type: 'key', key: 'Delete' }, long: null },
            space: { short: { type: 'key', key: 'Space' }, long: null },
            lock: {
              short: { type: 'toggle_lock_rotation' },
              long: { type: 'toggle_dominant_axis' },
            },
            menu: { short: { type: 'next_layer' }, long: { type: 'open_config' } },
            v1: { short: { type: 'next_layer' }, long: null },
            v2: { short: { type: 'toggle_lcd_mode', mode: 'media' }, long: null },
          },
        },
        {
          name: 'Layer 2',
          lcd_cells: Array.from({ length: 12 }, () => ({ label: '', accent: '#ECCF68' })),
          bindings: {},
        },
      ],
    },
    {
      name: 'Plasticity',
      process_names: ['Plasticity.exe'],
      output_mode: 'native3d',
      udp_port: 38415,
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
          name: 'Modeling',
          lcd_cells: [
            { label: 'Extrude', accent: '#ECCF68' },
            { label: 'Fillet', accent: '#ECCF68' },
            { label: 'Boolean', accent: '#4EA89B' },
            { label: 'Offset', accent: '#4EA89B' },
            { label: 'Join', accent: '#4EA89B' },
            { label: 'Slice', accent: '#FEBC90' },
            { label: 'Hide', accent: '#FEBC90' },
            { label: 'Isolate', accent: '#FEBC90' },
            { label: 'Mirror', accent: '#ECCF68' },
            { label: 'Array', accent: '#ECCF68' },
            { label: 'X-Ray', accent: '#932B35' },
            { label: 'Speed', accent: '#ECCF68' },
          ],
          bindings: {},
        },
        {
          name: 'Views & Sys',
          lcd_cells: Array.from({ length: 12 }, () => ({ label: '', accent: '#ECCF68' })),
          bindings: {},
        },
      ],
    },
    {
      name: 'Nomad Sculpt',
      process_names: ['Nomad.exe'],
      output_mode: 'native3d',
      udp_port: 38416,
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
      layers: [{ name: 'Sculpt', lcd_cells: Array.from({ length: 12 }, () => ({ label: '', accent: '#ECCF68' })), bindings: {} }],
    },
    {
      name: 'Blender',
      process_names: ['blender.exe'],
      output_mode: 'native3d',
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
      layers: [{ name: 'Viewport', lcd_cells: Array.from({ length: 12 }, () => ({ label: '', accent: '#ECCF68' })), bindings: {} }],
    },
    {
      name: 'Godot',
      process_names: ['Godot'],
      output_mode: 'native3d',
      udp_port: 38414,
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
      layers: [{ name: '3D Editor', lcd_cells: Array.from({ length: 12 }, () => ({ label: '', accent: '#ECCF68' })), bindings: {} }],
    },
  ],
};

export async function loadConfig(): Promise<ConfigPayload> {
  if (!isTauri()) {
    return { path: 'browser-preview://config.toml', config: structuredClone(FALLBACK_CONFIG) };
  }
  return invoke<ConfigPayload>('load_config');
}

export async function saveConfig(config: AppConfig): Promise<SaveResult> {
  if (!isTauri()) {
    return { saved: true, daemon_reloaded: false };
  }
  return invoke<SaveResult>('save_config', { config });
}

export async function getDaemonStatus(): Promise<DaemonStatus | null> {
  if (!isTauri()) {
    return {
      hid_connected: true,
      lcd_connected: true,
      active_process: null,
      profile_name: 'Global',
      layer_name: '2D / System',
      layer_index: 0,
      global_overlay_layer: null,
      lcd_mode: 'keys',
      lock_rotation: false,
      lock_translation: false,
      dominant_axis: false,
      led_on: true,
      soft_brightness: 0.5,
      idle_phase: 'Active',
      last_axes: [0, 0, 0, 0, 0, 0],
      pressed_buttons: [],
      hid_gap_avg_ms: 4.0,
      hid_gap_max_ms: 8.0,
      hid_burst_max: 2,
      lcd_send_ms: 2.1,
      lcd_packet_bytes: 3420,
    };
  }
  try {
    return await invoke<DaemonStatus | null>('get_daemon_status');
  } catch {
    return null;
  }
}

export async function daemonControl(action: string, value?: number, mode?: string): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<boolean>('daemon_control', { action, value: value ?? null, mode: mode ?? null });
}

export async function startDaemon(): Promise<string> {
  if (!isTauri()) return 'Демо: запуск демона недоступен вне Tauri';
  return invoke<string>('start_daemon');
}

export async function stopDaemon(): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<boolean>('stop_daemon');
}

export async function pickScreensaverFiles(): Promise<string[]> {
  if (!isTauri()) return [];
  return invoke<string[]>('pick_screensaver_files');
}

export async function pickScreensaverFolder(): Promise<string | null> {
  if (!isTauri()) return null;
  return invoke<string | null>('pick_screensaver_folder');
}

export async function pickCellIcon(): Promise<string | null> {
  if (!isTauri()) return null;
  return invoke<string | null>('pick_cell_icon');
}

export async function readIconDataUrl(path: string): Promise<string | null> {
  if (!isTauri()) return null;
  return invoke<string | null>('read_icon_data_url', { path });
}

export async function renderLcdPreview(
  profileIdx: number,
  layerIdx: number,
  config: AppConfig,
  mode?: LcdMode,
  phase?: number,
): Promise<string | null> {
  if (!isTauri()) return null;
  return invoke<string>('render_lcd_preview', {
    profileIdx,
    layerIdx,
    config,
    mode: mode ?? null,
    phase: phase ?? null,
  });
}

export async function listButtonCatalog(): Promise<ButtonMeta[]> {
  if (!isTauri()) return FALLBACK_BUTTONS;
  return invoke<ButtonMeta[]>('list_button_catalog');
}

export async function inspectIntegrations(): Promise<IntegrationStatus[]> {
  if (!isTauri()) {
    return [
      {
        id: 'blender',
        name: 'Blender',
        detected: true,
        installed: true,
        target_path: 'C:\\Users\\Demo\\AppData\\Roaming\\Blender Foundation\\Blender\\5.3\\scripts\\addons',
        artifact_ready: true,
        details: 'Превью в браузере (данные демо)',
        projects: [],
      },
    ];
  }
  return invoke<IntegrationStatus[]>('inspect_integrations');
}

export async function installIntegration(
  target: string,
  targetPath?: string,
): Promise<string> {
  if (!isTauri()) {
    return `Демо: установка ${target} недоступна вне Tauri`;
  }
  return invoke<string>('install_integration', { target, targetPath: targetPath ?? null });
}

export async function checkFfmpegInstalled(): Promise<boolean> {
  if (!isTauri()) return true;
  return invoke<boolean>('check_ffmpeg_installed');
}

export async function installFfmpegWinget(): Promise<string> {
  if (!isTauri()) return 'demo';
  return invoke<string>('install_ffmpeg_winget');
}
