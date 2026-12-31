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
  long_press_ms: 450,
  udp_port: 38412,
  profiles: [
    {
      name: 'Plasticity',
      process_names: ['Plasticity.exe'],
      output_mode: 'native3d',
      udp_port: 38415,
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
            { label: 'Extrude', accent: '#3B82F6' },
            { label: 'Fillet', accent: '#3B82F6' },
            { label: 'Boolean', accent: '#06B6D4' },
            { label: 'Offset', accent: '#10B981' },
            { label: 'Join', accent: '#10B981' },
            { label: 'Slice', accent: '#F59E0B' },
            { label: 'Hide', accent: '#64748B' },
            { label: 'Isolate', accent: '#64748B' },
            { label: 'Mirror', accent: '#8B5CF6' },
            { label: 'Array', accent: '#8B5CF6' },
            { label: 'X-Ray', accent: '#EC4899' },
            { label: 'Speed', accent: '#EAB308' },
          ],
          bindings: {
            lock: {
              short: { type: 'toggle_lock_rotation' },
              long: { type: 'toggle_dominant_axis' },
            },
            menu: { short: { type: 'open_config' }, long: null },
            key12: { short: { type: 'cycle_speed' }, long: null },
          },
        },
      ],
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
  if (!isTauri()) return null;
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
