export type OutputMode = 'native3d' | 'emulate2d' | 'disabled';

export type LcdStatusPosition = 'bottom_left' | 'bottom_center' | 'top';

export type LcdTheme = 'admiralty' | 'classic';

export type LcdMode = 'keys' | 'media';

export type AppLanguage = 'ru' | 'en';

export type ResponseCurve =
  | { type: 'linear' }
  | { type: 'exponential'; power: number }
  | { type: 'custom'; points: [number, number][] };

export interface AxisConfig {
  deadzone: number;
  curve: ResponseCurve;
  sensitivity: [number, number, number, number, number, number];
  invert: [boolean, boolean, boolean, boolean, boolean, boolean];
  global_speed: number;
  dominant_axis: boolean;
  lock_rotation: boolean;
  lock_translation: boolean;
}

export interface LcdConfig {
  soft_brightness: number;
  use_hw_pwm: boolean;
  hw_brightness: number;
  idle_sleep_secs: number;
  idle_turn_off_led: boolean;
  status_position: LcdStatusPosition;
  theme: LcdTheme;
  wave_fps: number;
  media_fps?: number;
  cell_label_px: number;
  cell_num_px: number;
}

export interface ScreensaverConfig {
  enabled: boolean;
  start_after_secs: number;
  interval_secs: number;
  max_fps: number;
  paths: string[];
}

export type MacroStep =
  | { step: 'key'; key: string }
  | { step: 'combo'; keys: string[] }
  | { step: 'delay'; ms: number };

export type Action =
  | { type: 'none' }
  | { type: 'key'; key: string }
  | { type: 'combo'; keys: string[] }
  | { type: 'macro'; steps: MacroStep[] }
  | { type: 'mouse_click'; button: string }
  | { type: 'switch_layer'; index: number }
  | { type: 'toggle_global_layer'; index: number }
  | { type: 'next_layer' }
  | { type: 'toggle_lock_rotation' }
  | { type: 'toggle_lock_translation' }
  | { type: 'toggle_dominant_axis' }
  | { type: 'toggle_led' }
  | { type: 'cycle_speed' }
  | { type: 'open_config' }
  | { type: 'toggle_lcd_mode'; mode: LcdMode }
  | { type: 'cycle_lcd_mode' };

export interface ButtonBinding {
  short: Action | null;
  long: Action | null;
}

export interface LcdCellConfig {
  label: string;
  accent: string | null;
  icon?: string | null;
  icon_bg?: boolean;
  inherit_global?: boolean;
}

export interface LayerConfig {
  name: string;
  lcd_cells: LcdCellConfig[];
  bindings: Record<string, ButtonBinding>;
}

export interface ProfileConfig {
  name: string;
  process_names: string[];
  output_mode: OutputMode;
  udp_port: number | null;
  inherit_curve?: boolean;
  inherit_axes?: boolean;
  axis: AxisConfig;
  layers: LayerConfig[];
}

export interface AppConfig {
  language?: AppLanguage;
  lcd: LcdConfig;
  screensaver: ScreensaverConfig;
  long_press_ms: number;
  udp_port: number;
  profiles: ProfileConfig[];
}

export interface ConfigPayload {
  path: string;
  config: AppConfig;
}

export interface SaveResult {
  saved: boolean;
  daemon_reloaded: boolean;
}

export interface DaemonStatus {
  hid_connected: boolean;
  lcd_connected: boolean;
  active_process: string | null;
  profile_name: string;
  layer_name: string;
  layer_index: number;
  global_overlay_layer?: number | null;
  lcd_mode?: LcdMode;
  lock_rotation: boolean;
  lock_translation: boolean;
  dominant_axis: boolean;
  led_on: boolean;
  soft_brightness: number;
  idle_phase: string;
  last_axes: [number, number, number, number, number, number];
  pressed_buttons: string[];
  hid_gap_avg_ms: number;
  hid_gap_max_ms: number;
  hid_burst_max: number;
  lcd_send_ms: number;
  lcd_packet_bytes: number;
}

export interface ButtonMeta {
  id: string;
  name: string;
  long_press_label: string | null;
  function_index: number | null;
}

export interface IntegrationStatus {
  id: string;
  name: string;
  detected: boolean;
  installed: boolean;
  target_path: string | null;
  artifact_ready: boolean;
  details: string;
  projects: string[];
}

export type NavTab = 'buttons' | 'lcd' | 'axes' | 'integrations' | 'diagnostics';
