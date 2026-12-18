<script setup lang="ts">
import type { NavigationMenuItem } from '@nuxt/ui'

// A site's own screen: its state and buttons above its screens (overview, logs, .env, database, snapshots, services, console, queue, and mail and bucket when those are on — a
// site in the production profile also has no files, modules or tests screen), or that no site has that name.
const route = useRoute()
const name = computed(() => String(route.params.name))
const { live, site } = useLive()
const current = computed(() => site(name.value))
const { remember } = useSiteTabs()
// The checkout's screens (files, modules, tests) do not exist for a site in the production profile: they redirect
// to its overview. The .env stays: a production instance needs its environment.
const DEV_ONLY_SCREENS = ['files', 'modules', 'tests']
watch(() => route.path, () => {
  if (!name.value) return
  const tab = route.path.split('/')[3] ?? null
  if (current.value?.mode === 'production' && tab && DEV_ONLY_SCREENS.includes(tab)) {
    navigateTo(`/sites/${name.value}`)
    return
  }
  remember(name.value, tab)
}, { immediate: true })
const tabs = computed<NavigationMenuItem[]>(() => siteScreens(name.value, current.value?.services ?? [], current.value?.mode ?? 'dev'))
</script>

<template>
  <div v-if="current" class="flex h-full flex-col">
    <Teleport defer to="#toolbar-actions">
      <SiteStateBadge :state="current.state" />
      <div class="ms-auto flex flex-wrap gap-2">
        <SiteMenu :site="current" />
        <SiteButtons :site="current" />
      </div>
    </Teleport>
    <!-- Whole labels, wrapping to another row in the smallest window: every screen stays visible and in reach. -->
    <nav class="flex flex-wrap gap-1 border-b border-default px-2 py-1" :aria-label="t('pages.site.tabs')">
      <ULink
        v-for="tab in tabs"
        :key="String(tab.to)"
        :to="tab.to"
        :aria-current="route.path === tab.to || (tab.exact !== true && route.path.startsWith(tab.to + '/')) ? 'page' : undefined"
        class="flex items-center gap-1.5 rounded-md px-2 py-1 text-ui text-muted hover:bg-elevated hover:text-highlighted"
        :class="{ 'bg-elevated text-highlighted font-medium': route.path === tab.to || (tab.exact !== true && route.path.startsWith(tab.to + '/')) }"
      >
        <UIcon :name="tab.icon ?? 'i-lucide-circle'" class="size-4" aria-hidden="true" />
        {{ tab.label }}
      </ULink>
    </nav>
    <div class="min-h-0 flex-1 overflow-auto">
      <NuxtPage :site="current" />
    </div>
  </div>
  <UEmpty
    v-else-if="live.daemon.state !== 'running'"
    class="m-4"
    icon="i-lucide-power-off"
    :title="live.daemon.state === 'connecting' ? t('pages.index.connecting') : t('pages.index.stopped')"
  />
  <UEmpty
    v-else
    class="m-4"
    icon="i-lucide-search-x"
    :title="t('pages.site.missing', { name })"
    :description="t('pages.site.missingHint')"
    :actions="[{ label: t('pages.site.back'), icon: 'i-lucide-arrow-left', to: '/', color: 'neutral', variant: 'outline' }]"
  />
</template>
