<script setup lang="ts">
import type { NavigationMenuItem } from '@nuxt/ui'

// The sidebar: Desk's screens: the Sites screen, then each site's own, with its state when it is not
// stopped; Settings at the bottom.
const { live } = useLive()
const route = useRoute()
const { link } = useSiteTabs()
const colors = { running: 'success', starting: 'warning', restarting: 'warning', failed: 'error', stopped: 'neutral' } as const
const items = computed<NavigationMenuItem[][]>(() => [
  [{ label: t('AppSidebar.sites'), icon: 'i-lucide-server', to: '/', exact: true }],
  live.value.sites.map(site => ({
    label: site.name,
    icon: 'i-lucide-globe',
    to: link(site.name),
    active: route.path === `/sites/${site.name}` || route.path.startsWith(`/sites/${site.name}/`),
    badge: site.state === 'stopped' ? undefined : { label: t(`SiteStateBadge.${site.state}`), color: colors[site.state], variant: 'subtle' as const }
  }))
])
</script>

<template>
  <nav class="flex min-h-0 w-56 shrink-0 flex-col gap-2 overflow-y-auto border-r border-default bg-elevated/40 p-2" :aria-label="t('AppSidebar.label')">
    <UNavigationMenu :items="items" orientation="vertical" />
    <UNavigationMenu :items="[{ label: t('AppSidebar.settings'), icon: 'i-lucide-settings', to: '/settings', active: route.path === '/settings' }]" orientation="vertical" class="mt-auto" />
  </nav>
</template>
