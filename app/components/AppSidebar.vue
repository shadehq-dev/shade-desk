<script setup lang="ts">
import type { NavigationMenuItem } from '@nuxt/ui'

// The sidebar: Desk's name, and its screens.
const items = computed<NavigationMenuItem[]>(() => [
  { label: t('AppSidebar.sites'), icon: 'i-lucide-server', to: '/' }
])
</script>

<template>
  <nav class="flex w-56 shrink-0 flex-col gap-2 border-r border-default bg-elevated/40 p-2" :aria-label="t('AppSidebar.label')">
    <div class="flex items-center gap-2 px-2 py-1.5">
      <img src="/favicon.svg" alt="" class="size-5 dark:invert">
      <span class="text-sm font-semibold text-highlighted">Shade Desk</span>
    </div>
    <UNavigationMenu :items="items" orientation="vertical" />
  </nav>
</template>
