<script lang="ts">
  // Explanation on hover instead of a footnote line.
  let { text }: { text: string } = $props();
</script>

<span class="info" title={text} aria-label={text} role="note">ⓘ</span>

<style>
  .info {
    display: block;
    text-align: right;
    color: var(--muted);
    font-size: var(--fs-xs);
    cursor: help;
    margin-top: var(--s2);
  }
</style>
