<script lang="ts">
  interface Props {
    text: string;
    ariaLabel?: string;
  }

  let { text, ariaLabel = 'Подсказка' }: Props = $props();

  let open = $state(false);
  let btnEl = $state<HTMLButtonElement | null>(null);
  let popLeft = $state(0);
  let popTop = $state(0);
  let placeBelow = $state(false);

  function show(): void {
    if (btnEl && typeof window !== 'undefined') {
      const rect = btnEl.getBoundingClientRect();
      const half = 142;
      popLeft = Math.max(half, Math.min(window.innerWidth - half, rect.left + rect.width / 2));
      placeBelow = rect.top < 120;
      popTop = placeBelow ? rect.bottom + 8 : rect.top - 8;
    }
    open = true;
  }

  function hide(): void {
    open = false;
  }

  function onKeyDown(e: KeyboardEvent): void {
    if (e.key === 'Escape') {
      open = false;
    }
  }
</script>

<button
  bind:this={btnEl}
  type="button"
  class="help-tip-btn"
  aria-label={ariaLabel}
  onmouseenter={show}
  onmouseleave={hide}
  onfocus={show}
  onblur={hide}
  onkeydown={onKeyDown}
>
  ?
</button>

{#if open}
  <div
    role="tooltip"
    class="help-tip-pop"
    style:left={`${popLeft}px`}
    style:top={`${popTop}px`}
    style:transform={placeBelow ? 'translate(-50%, 0)' : 'translate(-50%, -100%)'}
  >
    {text}
  </div>
{/if}
