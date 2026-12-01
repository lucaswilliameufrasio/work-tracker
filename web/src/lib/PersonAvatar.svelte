<script lang="ts">
  let { userId, name }: { userId: string; name: string } = $props();

  const palette = ['#254f77', '#4c416b', '#365c48', '#704330', '#61435e'];
  function background(id: string) {
    let hash = 0;
    for (const character of id) {
      hash = (Math.imul(hash, 31) + character.charCodeAt(0)) >>> 0;
    }
    return palette[hash % palette.length];
  }

  function initials(name: string) {
    const words = name.normalize('NFC').trim().split(/\s+/u);
    const parts =
      words.length > 1 ? [words[0], words[words.length - 1]] : words;
    return (
      parts.map((word) => Array.from(word)[0]?.toUpperCase() ?? '').join('') ||
      '·'
    );
  }
</script>

<span
  class="avatar"
  aria-hidden="true"
  style:background-color={background(userId)}>{initials(name)}</span
>

<style>
  .avatar {
    display: inline-grid;
    place-items: center;
    vertical-align: middle;
    inline-size: 2rem;
    block-size: 2rem;
    margin-inline-end: 0.4rem;
    border-radius: 50%;
    color: white;
    font-size: 0.8rem;
    font-weight: 600;
  }
</style>
