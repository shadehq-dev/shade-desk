<script setup lang="ts">
// The bar above every screen: the screen's title (its page's `title` meta, a text key, or the site's name on a site's
// screens).
const route = useRoute()
const title = computed(() => typeof route.meta.title === 'string' ? t(route.meta.title) : String(route.params.name ?? ''))
</script>

<template>
  <header class="flex h-12 shrink-0 items-center gap-3 border-b border-default px-4">
    <h1 class="truncate text-sm font-semibold text-highlighted">
      {{ title }}
    </h1>
  </header>
</template>
