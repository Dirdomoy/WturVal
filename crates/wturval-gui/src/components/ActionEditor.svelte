<script lang="ts">
  import HelpTip from './HelpTip.svelte';
  import type { Action, MacroStep } from '../lib/types';

  interface Props {
    label: string;
    action: Action | null;
    layerCount: number;
    onchange: (next: Action | null) => void;
  }

  let { label, action, layerCount, onchange }: Props = $props();

  const ACTION_TYPES: { value: Action['type']; label: string }[] = [
    { value: 'none', label: 'Не назначено' },
    { value: 'key', label: 'Клавиша' },
    { value: 'combo', label: 'Сочетание клавиш' },
    { value: 'macro', label: 'Макрос' },
    { value: 'mouse_click', label: 'Клик мыши' },
    { value: 'next_layer', label: 'Следующий слой' },
    { value: 'switch_layer', label: 'Переключить на слой' },
    { value: 'toggle_lock_rotation', label: 'Блокировка вращения' },
    { value: 'toggle_lock_translation', label: 'Блокировка перемещения' },
    { value: 'toggle_dominant_axis', label: 'Только 1 ось (Доминантная)' },
    { value: 'toggle_led', label: 'Подсветка мыши' },
    { value: 'cycle_speed', label: 'Переключить скорость' },
    { value: 'open_config', label: 'Открыть окно WturVal' },
  ];

  const MODIFIERS = ['Ctrl', 'Shift', 'Alt', 'Win'];
  const currentType = $derived<Action['type']>(action?.type ?? 'none');

  function makeDefaultAction(type: Action['type']): Action | null {
    switch (type) {
      case 'none':
        return null;
      case 'key':
        return { type: 'key', key: 'Space' };
      case 'combo':
        return { type: 'combo', keys: ['Ctrl', 'Z'] };
      case 'macro':
        return { type: 'macro', steps: [{ step: 'key', key: 'G' }, { step: 'delay', ms: 60 }] };
      case 'mouse_click':
        return { type: 'mouse_click', button: 'left' };
      case 'switch_layer':
        return { type: 'switch_layer', index: 0 };
      case 'next_layer':
        return { type: 'next_layer' };
      case 'toggle_lock_rotation':
        return { type: 'toggle_lock_rotation' };
      case 'toggle_lock_translation':
        return { type: 'toggle_lock_translation' };
      case 'toggle_dominant_axis':
        return { type: 'toggle_dominant_axis' };
      case 'toggle_led':
        return { type: 'toggle_led' };
      case 'cycle_speed':
        return { type: 'cycle_speed' };
      case 'open_config':
        return { type: 'open_config' };
    }
  }

  function handleTypeChange(e: Event): void {
    const val = (e.currentTarget as HTMLSelectElement).value as Action['type'];
    onchange(makeDefaultAction(val));
  }

  function toggleModifier(mod: string): void {
    if (action?.type !== 'combo') return;
    const has = action.keys.some((k) => k.toLowerCase() === mod.toLowerCase());
    const nextKeys = has
      ? action.keys.filter((k) => k.toLowerCase() !== mod.toLowerCase())
      : [mod, ...action.keys];
    onchange({ type: 'combo', keys: nextKeys });
  }

  function setComboMainKey(raw: string): void {
    if (action?.type !== 'combo') return;
    const mods = action.keys.filter((k) => MODIFIERS.some((m) => m.toLowerCase() === k.toLowerCase()));
    const clean = raw.trim();
    onchange({ type: 'combo', keys: clean ? [...mods, clean] : mods });
  }

  function comboMainKey(keys: string[]): string {
    return keys.find((k) => !MODIFIERS.some((m) => m.toLowerCase() === k.toLowerCase())) ?? '';
  }

  function updateStep(idx: number, next: MacroStep): void {
    if (action?.type !== 'macro') return;
    const steps = action.steps.map((s, i) => (i === idx ? next : s));
    onchange({ type: 'macro', steps });
  }

  function addStep(kind: MacroStep['step']): void {
    if (action?.type !== 'macro') return;
    const step: MacroStep =
      kind === 'delay'
        ? { step: 'delay', ms: 50 }
        : kind === 'combo'
          ? { step: 'combo', keys: ['Ctrl', 'C'] }
          : { step: 'key', key: 'Enter' };
    onchange({ type: 'macro', steps: [...action.steps, step] });
  }

  function removeStep(idx: number): void {
    if (action?.type !== 'macro') return;
    onchange({ type: 'macro', steps: action.steps.filter((_, i) => i !== idx) });
  }
</script>

<div class="panel-inset p-3 space-y-2.5">
  <div class="flex items-center justify-between gap-2">
    <span class="text-[12px] font-semibold text-[var(--text-primary)]">{label}</span>
    {#if action}
      <button
        type="button"
        class="text-[11px] text-[var(--text-muted)] hover:text-[var(--danger)] transition-colors"
        onclick={() => onchange(null)}
      >
        Очистить
      </button>
    {/if}
  </div>

  <select class="field" value={currentType} onchange={handleTypeChange}>
    {#each ACTION_TYPES as item}
      <option value={item.value}>{item.label}</option>
    {/each}
  </select>

  {#if action?.type === 'key'}
    <div>
      <div class="flex items-center gap-1.5 mb-1">
        <label class="field-label mb-0" for={`key-${label}`}>Клавиша</label>
        <HelpTip text="Буква, цифра или имя спецклавиши: Space, Enter, Esc, Tab, F1–F12, VolumeUp, VolumeDown, MediaPlayPause." />
      </div>
      <input
        id={`key-${label}`}
        class="field"
        type="text"
        placeholder="A, F5, Space, Enter..."
        value={action.key}
        oninput={(e) => onchange({ type: 'key', key: (e.currentTarget as HTMLInputElement).value })}
      />
    </div>
  {:else if action?.type === 'combo'}
    <div class="space-y-2">
      <div class="flex flex-wrap gap-1.5">
        {#each MODIFIERS as mod}
          {@const active = action.keys.some((k) => k.toLowerCase() === mod.toLowerCase())}
          <button
            type="button"
            class="px-2.5 py-1 rounded text-[11.5px] font-medium border transition-colors"
            style:background={active ? 'var(--accent-soft)' : 'var(--bg-surface)'}
            style:border-color={active ? 'var(--accent)' : 'var(--border-subtle)'}
            style:color={active ? 'var(--accent)' : 'var(--text-secondary)'}
            onclick={() => toggleModifier(mod)}
          >
            {mod}
          </button>
        {/each}
      </div>
      <div>
        <label class="field-label" for={`combo-${label}`}>Основная клавиша</label>
        <input
          id={`combo-${label}`}
          class="field"
          type="text"
          placeholder="Z, C, V, F1..."
          value={comboMainKey(action.keys)}
          oninput={(e) => setComboMainKey((e.currentTarget as HTMLInputElement).value)}
        />
      </div>
    </div>
  {:else if action?.type === 'mouse_click'}
    <div class="seg-group">
      {#each [['left', 'ЛКМ'], ['middle', 'СКМ'], ['right', 'ПКМ']] as [btn, title]}
          <button
            type="button"
            class={['seg-btn', { active: action.button === btn }]}
            onclick={() => onchange({ type: 'mouse_click', button: btn })}
          >
            {title}
          </button>
      {/each}
    </div>
  {:else if action?.type === 'switch_layer'}
    <div>
      <label class="field-label" for={`layer-${label}`}>Слой</label>
      <select
        id={`layer-${label}`}
        class="field"
        value={action.index}
        onchange={(e) =>
          onchange({
            type: 'switch_layer',
            index: Number((e.currentTarget as HTMLSelectElement).value),
          })}
      >
        {#each Array.from({ length: Math.max(1, layerCount) }, (_, i) => i) as idx}
          <option value={idx}>Слой {idx + 1}</option>
        {/each}
      </select>
    </div>
  {:else if action?.type === 'macro'}
    <div class="space-y-1.5">
      {#each action.steps as step, idx}
        <div class="flex items-center gap-1.5">
          {#if step.step === 'key'}
            <span class="badge badge-muted w-14 justify-center">Клавиша</span>
            <input
              class="field flex-1"
              type="text"
              value={step.key}
              oninput={(e) =>
                updateStep(idx, { step: 'key', key: (e.currentTarget as HTMLInputElement).value })}
            />
          {:else if step.step === 'combo'}
            <span class="badge badge-accent w-14 justify-center">Комбо</span>
            <input
              class="field flex-1"
              type="text"
              placeholder="Ctrl+Shift+S"
              value={step.keys.join('+')}
              oninput={(e) =>
                updateStep(idx, {
                  step: 'combo',
                  keys: (e.currentTarget as HTMLInputElement).value
                    .split('+')
                    .map((s) => s.trim())
                    .filter(Boolean),
                })}
            />
          {:else}
            <span class="badge badge-warn w-14 justify-center">Пауза</span>
            <input
              class="field flex-1 tabular-nums"
              type="number"
              min="0"
              max="5000"
              step="10"
              value={step.ms}
              oninput={(e) =>
                updateStep(idx, {
                  step: 'delay',
                  ms: Math.max(0, Number((e.currentTarget as HTMLInputElement).value) || 0),
                })}
            />
            <span class="text-[11px] text-[var(--text-muted)]">мс</span>
          {/if}
          <button
            type="button"
            class="btn-ghost px-2 py-1 text-[var(--text-muted)] hover:text-[var(--danger)]"
            aria-label="Удалить шаг"
            onclick={() => removeStep(idx)}
          >
            ×
          </button>
        </div>
      {/each}
      <div class="flex flex-wrap gap-1.5 pt-1">
        <button type="button" class="btn-secondary text-[11.5px] py-1 px-2" onclick={() => addStep('key')}>
          + Клавиша
        </button>
        <button type="button" class="btn-secondary text-[11.5px] py-1 px-2" onclick={() => addStep('combo')}>
          + Комбо
        </button>
        <button type="button" class="btn-secondary text-[11.5px] py-1 px-2" onclick={() => addStep('delay')}>
          + Пауза
        </button>
      </div>
    </div>
  {/if}
</div>
