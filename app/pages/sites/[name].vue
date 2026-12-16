<script setup lang="ts">
import type { NavigationMenuItem } from '@nuxt/ui'

// A site's own screen: its state and buttons above its screens (overview, logs, files, .env, database, snapshots, modules, services, console, tests, queue, and mail and bucket when those are on), or that no
// site has that name.
const route = useRoute()
const name = computed(() => String(route.params.name))
const { live, site } = useLive()
const current = computed(() => site(name.value))
const { remember } = useSiteTabs()
watch(() => route.path, () => {
  if (name.value) remember(name.value, route.path.split('/')[3] ?? null)
}, { immediate: true })
const tabs = computed<NavigationMenuItem[]>(() => [
  { label: t('pages.site.overviewTab'), icon: 'i-lucide-gauge', to: `/sites/${name.value}`, exact: true },
  { label: t('pages.site.logsTab'), icon: 'i-lucide-scroll-text', to: `/sites/${name.value}/logs` },
  { label: t('pages.site.filesTab'), icon: 'i-lucide-folder-tree', to: `/sites/${name.value}/files` },
  { label: t('pages.site.envTab'), icon: 'i-lucide-file-key', to: `/sites/${name.value}/env` },
  { label: t('pages.site.databaseTab'), icon: 'i-lucide-database', to: `/sites/${name.value}/database` },
  { label: t('pages.site.snapshotsTab'), icon: 'i-lucide-history', to: `/sites/${name.value}/snapshots` },
  { label: t('pages.site.modulesTab'), icon: 'i-lucide-puzzle', to: `/sites/${name.value}/modules` },
  { label: t('pages.site.servicesTab'), icon: 'i-lucide-container', to: `/sites/${name.value}/services` },
  { label: t('pages.site.consoleTab'), icon: 'i-lucide-terminal', to: `/sites/${name.value}/console` },
  { label: t('pages.site.testsTab'), icon: 'i-lucide-flask-conical', to: `/sites/${name.value}/tests` },
  { label: t('pages.site.queueTab'), icon: 'i-lucide-list-ordered', to: `/sites/${name.value}/queue` },
  ...(current.value?.services.includes('mail') ? [{ label: t('pages.site.mailTab'), icon: 'i-lucide-mail', to: `/sites/${name.value}/mail` }] : []),
  ...(current.value?.services.includes('files') ? [{ label: t('pages.site.bucketTab'), icon: 'i-lucide-hard-drive', to: `/sites/${name.value}/bucket` }] : [])
])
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
