<script lang="ts">
  let { name }: { name: string } = $props();
</script>

<svg
  viewBox="0 0 24 24"
  width="17"
  height="17"
  fill="none"
  stroke="currentColor"
  stroke-width="1.65"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {#if name === 'projects'}
    <rect x="3.5" y="4" width="17" height="16" rx="2" />
    <path d="M9 4v16m5-11h3m-3 4h3" />
  {:else if name === 'items'}
    <path d="m4 7 1.5 1.5L8 6m3 1.5h9M4 13l1.5 1.5L8 12m3 1.5h9M4 19h4m3 0h9" />
  {:else if name === 'installation'}
    <path d="m3 10 9-6 9 6M5 9v10h14V9m-9 10v-5h4v5" />
  {:else if name === 'invites'}
    <rect x="3.5" y="5.5" width="17" height="13" rx="2" />
    <path d="m4 7 8 6 8-6" />
  {:else if name === 'administration'}
    <path d="M5 6h14M5 12h14M5 18h14M9 4v4m6 2v4m-5 2v4" />
  {:else if name === 'inbox'}
    <path d="M4 13.5 6.5 5h11l2.5 8.5V19H4zM4 13.5h4.5l1.5 2.5h4l1.5-2.5H20" />
  {:else if name === 'sessions'}
    <rect x="3.5" y="4.5" width="17" height="12" rx="2" />
    <path d="M8 20h8m-4-3.5V20" />
  {/if}
</svg>
