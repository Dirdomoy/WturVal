<script lang="ts">
  import { t } from '../lib/i18n.svelte';

  interface Props {
    id?: string;
    mode: 'key' | 'combo';
    value: string;
    placeholder?: string;
    compact?: boolean;
    oncaptureKey?: (key: string) => void;
    oncaptureCombo?: (mods: string[], mainKey: string) => void;
  }

  let {
    id,
    mode,
    value,
    placeholder,
    compact = false,
    oncaptureKey,
    oncaptureCombo,
  }: Props = $props();

  const MODIFIER_ORDER = ['Ctrl', 'Shift', 'Alt', 'Win'] as const;
  const MODIFIER_KEYS = new Set<string>(MODIFIER_ORDER);

  const CODE_MAP: Record<string, string> = {
    Space: 'Space',
    Enter: 'Enter',
    NumpadEnter: 'Enter',
    Escape: 'Esc',
    Tab: 'Tab',
    Backspace: 'Backspace',
    Delete: 'Delete',
    Insert: 'Insert',
    Home: 'Home',
    End: 'End',
    PageUp: 'PageUp',
    PageDown: 'PageDown',
    ArrowLeft: 'Left',
    ArrowUp: 'Up',
    ArrowRight: 'Right',
    ArrowDown: 'Down',
    NumpadAdd: 'NumpadAdd',
    NumpadSubtract: 'NumpadSub',
    NumpadMultiply: 'NumpadMultiply',
    NumpadDivide: 'NumpadDivide',
    NumpadDecimal: 'NumpadDot',
    Minus: '-',
    Equal: '=',
    BracketLeft: '[',
    BracketRight: ']',
    Backslash: '\\',
    Semicolon: ';',
    Quote: "'",
    Backquote: '~',
    Comma: ',',
    Period: '.',
    Slash: '/',
    ControlLeft: 'Ctrl',
    ControlRight: 'Ctrl',
    ShiftLeft: 'Shift',
    ShiftRight: 'Shift',
    AltLeft: 'Alt',
    AltRight: 'Alt',
    MetaLeft: 'Win',
    MetaRight: 'Win',
    AudioVolumeMute: 'VolumeMute',
    VolumeMute: 'VolumeMute',
    AudioVolumeDown: 'VolumeDown',
    VolumeDown: 'VolumeDown',
    AudioVolumeUp: 'VolumeUp',
    VolumeUp: 'VolumeUp',
    MediaTrackNext: 'MediaNext',
    MediaTrackPrevious: 'MediaPrev',
    MediaPlayPause: 'MediaPlayPause',
  };

  const KEY_MEDIA_MAP: Record<string, string> = {
    AudioVolumeMute: 'VolumeMute',
    AudioVolumeDown: 'VolumeDown',
    AudioVolumeUp: 'VolumeUp',
    MediaTrackNext: 'MediaNext',
    MediaTrackPrevious: 'MediaPrev',
    MediaPlayPause: 'MediaPlayPause',
  };

  let capturing = $state(false);
  let pendingMods = $state<string[]>([]);
  let unsupported = $state(false);

  function mapKeyboardEventToName(e: KeyboardEvent): string | null {
    const code = e.code;
    if (code.startsWith('Key') && code.length === 4) {
      return code.slice(3);
    }
    if (code.startsWith('Digit') && code.length === 6) {
      return code.slice(5);
    }
    if (/^F(1[0-2]|[1-9])$/.test(code)) {
      return code;
    }
    if (/^Numpad[0-9]$/.test(code)) {
      return code;
    }
    if (CODE_MAP[code]) {
      return CODE_MAP[code];
    }
    if (KEY_MEDIA_MAP[e.key]) {
      return KEY_MEDIA_MAP[e.key];
    }
    return null;
  }

  function collectMods(e: KeyboardEvent): string[] {
    const mods: string[] = [];
    if (e.ctrlKey) mods.push('Ctrl');
    if (e.shiftKey) mods.push('Shift');
    if (e.altKey) mods.push('Alt');
    if (e.metaKey) mods.push('Win');
    return mods;
  }

  function resetCapture(): void {
    capturing = false;
    pendingMods = [];
    unsupported = false;
  }

  function handleClick(): void {
    if (capturing) {
      resetCapture();
      return;
    }
    capturing = true;
    pendingMods = [];
    unsupported = false;
  }

  function handleKeyDown(e: KeyboardEvent): void {
    if (!capturing) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.repeat) return;

    const name = mapKeyboardEventToName(e);
    if (mode === 'key') {
      if (name) {
        oncaptureKey?.(name);
        resetCapture();
      } else {
        unsupported = true;
      }
      return;
    }

    const mods = collectMods(e);
    if (name && MODIFIER_KEYS.has(name)) {
      pendingMods = mods.length > 0 ? mods : [name];
      unsupported = false;
      return;
    }

    if (name) {
      oncaptureCombo?.(mods, name);
      resetCapture();
    } else {
      pendingMods = mods;
      unsupported = true;
    }
  }

  function handleKeyUp(e: KeyboardEvent): void {
    if (!capturing || mode !== 'combo') return;
    e.preventDefault();
    e.stopPropagation();
    pendingMods = collectMods(e);
  }

  const displayText = $derived.by(() => {
    if (capturing) {
      if (unsupported) return t('keyCaptureUnsupported');
      if (mode === 'combo') {
        return pendingMods.length > 0 ? `${pendingMods.join(' + ')} + …` : t('keyCapturePromptCombo');
      }
      return t('keyCapturePromptKey');
    }
    return value.trim() || placeholder || t('keyCapturePlaceholder');
  });

  const isPlaceholder = $derived(!capturing && !value.trim());
</script>

<button
  {id}
  type="button"
  class={[
    'field key-capture',
    { 'is-capturing': capturing, 'is-compact': compact, 'is-placeholder': isPlaceholder },
  ]}
  aria-pressed={capturing}
  onclick={handleClick}
  onkeydown={handleKeyDown}
  onkeyup={handleKeyUp}
  onblur={resetCapture}
>
  <span class="key-capture-text">{displayText}</span>
  {#if capturing}
    <span class="key-capture-dot" aria-hidden="true"></span>
  {:else}
    <span class="key-capture-hint">{t('keyCaptureHint')}</span>
  {/if}
</button>
