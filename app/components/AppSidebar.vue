<script setup lang="ts">
import type { NavigationMenuItem } from '@nuxt/ui'

// The sidebar: Desk's name, and its screens: the Sites screen, then each site's own, with its state when it is not
// stopped.
const { live } = useLive()
const colors = { running: 'success', starting: 'warning', failed: 'error', stopped: 'neutral' } as const
const items = computed<NavigationMenuItem[][]>(() => [
  [{ label: t('AppSidebar.sites'), icon: 'i-lucide-server', to: '/', exact: true }],
  live.value.sites.map(site => ({
    label: site.name,
    icon: 'i-lucide-globe',
    to: `/sites/${site.name}`,
    badge: site.state === 'stopped' ? undefined : { label: t(`SiteStateBadge.${site.state}`), color: colors[site.state], variant: 'subtle' as const }
  }))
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
