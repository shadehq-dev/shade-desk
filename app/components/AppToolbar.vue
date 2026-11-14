<script setup lang="ts">
// The bar above every screen: the screen's title (its page's `title` meta, a text key, or the site's name on a site's
// screens), and the screen's own state and buttons, which each page puts in #toolbar-actions (a Teleport).
const route = useRoute()
const title = computed(() => typeof route.meta.title === 'string' ? t(route.meta.title) : String(route.params.name ?? ''))
</script>

<template>
  <header class="flex min-h-12 shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b border-default px-4 py-2">
    <h1 class="truncate text-sm font-semibold text-highlighted">
      {{ title }}
    </h1>
    <div id="toolbar-actions" class="flex min-w-0 flex-1 flex-wrap items-center gap-2" />
  </header>
</template>
