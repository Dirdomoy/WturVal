<script lang="ts">
  import HelpTip from './HelpTip.svelte';
  import KeyCapture from './KeyCapture.svelte';
  import { t, type MessageKey } from '../lib/i18n.svelte';
  import type { Action, MacroStep } from '../lib/types';

  interface Props {
    label: string;
    action: Action | null;
    layerCount: number;
    globalLayers?: { name: string }[];
    onchange: (next: Action | null) => void;
  }

  let { label, action, layerCount, globalLayers = [], onchange }: Props = $props();

  const ACTION_TYPES: { value: Action['type']; key: MessageKey }[] = [
    { value: 'none', key: 'actTypeNone' },
    { value: 'key', key: 'actTypeKey' },
    { value: 'combo', key: 'actTypeCombo' },
    { value: 'macro', key: 'actTypeMacro' },
    { value: 'mouse_click', key: 'actTypeMouseClick' },
    { value: 'next_layer', key: 'actTypeNextLayer' },
    { value: 'switch_layer', key: 'actTypeSwitchLayer' },
    { value: 'toggle_global_layer', key: 'actTypeToggleGlobalLayer' },
    { value: 'toggle_lock_rotation', key: 'actTypeLockRot' },
    { value: 'toggle_lock_translation', key: 'actTypeLockTrans' },
    { value: 'toggle_dominant_axis', key: 'actTypeDomAxis' },
    { value: 'toggle_led', key: 'actTypeToggleLed' },
    { value: 'cycle_speed', key: 'actTypeCycleSpeed' },
    { value: 'open_config', key: 'actTypeOpenConfig' },
    { value: 'toggle_lcd_mode', key: 'actTypeToggleLcdMode' },
    { value: 'cycle_lcd_mode', key: 'actTypeCycleLcdMode' },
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
      case 'toggle_global_layer':
        return { type: 'toggle_global_layer', index: globalLayers.length > 1 ? 1 : 0 };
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
      case 'toggle_lcd_mode':
        return { type: 'toggle_lcd_mode', mode: 'media' };
      case 'cycle_lcd_mode':
        return { type: 'cycle_lcd_mode' };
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
        {t('clear')}
      </button>
    {/if}
  </div>

  <select class="field" value={currentType} onchange={handleTypeChange}>
    {#each ACTION_TYPES as item}
      <option value={item.value}>{t(item.key)}</option>
    {/each}
  </select>

  {#if action?.type === 'key'}
    <div>
      <div class="flex items-center gap-1.5 mb-1">
        <label class="field-label mb-0" for={`key-${label}`}>{t('keyLabel')}</label>
        <HelpTip text={t('keyHelp')} />
      </div>
      <KeyCapture
        id={`key-${label}`}
        mode="key"
        value={action.key}
        oncaptureKey={(key) => onchange({ type: 'key', key })}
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
        <div class="flex items-center gap-1.5 mb-1">
          <label class="field-label mb-0" for={`combo-${label}`}>{t('mainKeyLabel')}</label>
          <HelpTip text={t('mainKeyHelp')} />
        </div>
        <KeyCapture
          id={`combo-${label}`}
          mode="combo"
          value={comboMainKey(action.keys)}
          oncaptureCombo={(mods, mainKey) => {
            if (mods.length > 0) {
              onchange({ type: 'combo', keys: [...mods, mainKey] });
            } else {
              setComboMainKey(mainKey);
            }
          }}
        />
      </div>
    </div>
  {:else if action?.type === 'mouse_click'}
    <div class="seg-group">
      {#each [['left', t('mouseLmb')], ['middle', t('mouseMmb')], ['right', t('mouseRmb')]] as [btn, title]}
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
      <label class="field-label" for={`layer-${label}`}>{t('layer')}</label>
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
          <option value={idx}>{t('actionSwitchLayerN', { n: idx + 1 })}</option>
        {/each}
      </select>
    </div>
  {:else if action?.type === 'toggle_global_layer'}
    <div class="space-y-1.5">
      <label class="field-label" for={`glayer-${label}`}>{t('globalLayerSelectLabel')}</label>
      <select
        id={`glayer-${label}`}
        class="field"
        value={action.index}
        onchange={(e) =>
          onchange({
            type: 'toggle_global_layer',
            index: Number((e.currentTarget as HTMLSelectElement).value),
          })}
      >
        {#each (globalLayers.length > 0 ? globalLayers : [{ name: 'Layer 1' }]) as gl, idx}
          <option value={idx}>{idx + 1} · {gl.name}</option>
        {/each}
      </select>
      {#if globalLayers.length <= 1}
        <p class="text-[11px] text-[var(--text-muted)]">{t('globalLayerOnlyOneHint')}</p>
      {/if}
    </div>
  {:else if action?.type === 'toggle_lcd_mode'}
    <div>
      <label class="field-label" for={`lcd-mode-${label}`}>{t('lcdModeLabel')}</label>
      <select
        id={`lcd-mode-${label}`}
        class="field"
        value={action.mode}
        onchange={(e) =>
          onchange({
            type: 'toggle_lcd_mode',
            mode: (e.currentTarget as HTMLSelectElement).value === 'keys' ? 'keys' : 'media',
          })}
      >
        <option value="media">{t('lcdModeMedia')}</option>
        <option value="keys">{t('lcdModeKeys')}</option>
      </select>
    </div>
  {:else if action?.type === 'macro'}
    <div class="space-y-1.5">
      {#each action.steps as step, idx}
        <div class="flex items-center gap-1.5">
          {#if step.step === 'key'}
            <span class="badge badge-muted w-14 justify-center">{t('macroBadgeKey')}</span>
            <KeyCapture
              compact
              mode="key"
              value={step.key}
              oncaptureKey={(key) => updateStep(idx, { step: 'key', key })}
            />
          {:else if step.step === 'combo'}
            <span class="badge badge-accent w-14 justify-center">{t('macroBadgeCombo')}</span>
            <KeyCapture
              compact
              mode="combo"
              value={step.keys.join('+')}
              oncaptureCombo={(mods, mainKey) =>
                updateStep(idx, { step: 'combo', keys: [...mods, mainKey] })}
            />
          {:else}
            <span class="badge badge-warn w-14 justify-center">{t('macroBadgeDelay')}</span>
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
            <span class="text-[11px] text-[var(--text-muted)]">{t('macroMs')}</span>
          {/if}
          <button
            type="button"
            class="btn-ghost px-2 py-1 text-[var(--text-muted)] hover:text-[var(--danger)]"
            aria-label={t('macroDeleteStepAria')}
            onclick={() => removeStep(idx)}
          >
            ×
          </button>
        </div>
      {/each}
      <div class="flex flex-wrap gap-1.5 pt-1">
        <button type="button" class="btn-secondary text-[11.5px] py-1 px-2" onclick={() => addStep('key')}>
          {t('macroAddKey')}
        </button>
        <button type="button" class="btn-secondary text-[11.5px] py-1 px-2" onclick={() => addStep('combo')}>
          {t('macroAddCombo')}
        </button>
        <button type="button" class="btn-secondary text-[11.5px] py-1 px-2" onclick={() => addStep('delay')}>
          {t('macroAddDelay')}
        </button>
      </div>
    </div>
  {/if}
</div>
