<script lang="ts">
  interface Props {
    checked: boolean;
    label: string;
    disabled?: boolean;
    ontoggle: (next: boolean) => void;
  }

  let { checked, label, disabled = false, ontoggle }: Props = $props();
</script>

<button
  type="button"
  class="brass-sw"
  data-on={checked ? 'true' : 'false'}
  aria-pressed={checked}
  {disabled}
  onclick={() => ontoggle(!checked)}
>
  <span class="brass-sw-plate" aria-hidden="true">
    <span class="brass-sw-slot">
      <span class="brass-sw-lever"></span>
    </span>
  </span>
  <span>{label}</span>
  <span class="sw-led" aria-hidden="true"></span>
</button>
