<script setup lang="ts">
// The Sites screen: every site the daemon knows, each with its state, addresses and folder, to start and stop. While
// the daemon is not running there is nothing to show but that; with no sites, how to add one. A site is added from a
// folder.
definePageMeta({ title: 'pages.index.title' })
const { live, working, workingStep } = useLive()
const { add, create } = useSites()
const toast = useToast()

// Cancels a new site's clone: it stops at the next step and cleans its half-made folder up.
async function cancel(name: string): Promise<void> {
  try {
    await desk.cancelSite(name)
    toast.add({ color: 'neutral', icon: 'i-lucide-circle-stop', title: t('pages.index.cancelled', { site: name }) })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.index.cancelFailed', { site: name }), description: failure(error) })
  }
}
// A site being made is not in the list yet: shown with its step while the clone runs.
const beingMade = computed(() => Object.keys(working.value).filter(name => !live.value.sites.some(site => site.name === name)))
</script>

<template>
  <div class="h-full overflow-auto">
    <div class="grid grid-cols-1 gap-3 p-4">
    <UEmpty
      v-if="live.daemon.state === 'connecting'"
      icon="i-lucide-loader-circle"
      :title="t('pages.index.connecting')"
      :ui="{ avatar: 'animate-spin motion-reduce:animate-none' }"
    />
    <UEmpty
      v-else-if="live.daemon.state === 'stopped'"
      icon="i-lucide-power-off"
      :title="t('pages.index.stopped')"
      :description="live.daemon.problem ?? t('pages.index.stoppedHint')"
    />
    <UEmpty
      v-else-if="!live.sites.length && !beingMade.length"
      icon="i-lucide-server"
      :title="t('pages.index.empty')"
      :actions="[{ label: t('pages.index.add'), icon: 'i-lucide-folder-plus', onClick: add }, { label: t('pages.index.new'), icon: 'i-lucide-git-branch-plus', color: 'neutral', variant: 'outline', onClick: create }]"
    >
      <template #description>
        {{ t('pages.index.emptyHint') }}
        <code class="mt-2 block font-mono text-highlighted">shade-desk add ../shade-workspace --name workspace</code>
      </template>
    </UEmpty>
    <Teleport defer to="#toolbar-actions">
      <div v-if="live.daemon.state === 'running' && live.sites.length" class="ms-auto flex gap-2">
        <UButton size="sm" icon="i-lucide-git-branch-plus" :label="t('pages.index.new')" color="neutral" variant="outline" @click="create" />
        <UButton size="sm" icon="i-lucide-folder-plus" :label="t('pages.index.add')" color="neutral" variant="outline" @click="add" />
      </div>
    </Teleport>
    <ul v-if="live.daemon.state === 'running' && (live.sites.length || beingMade.length)" class="grid grid-cols-1 gap-3" :aria-label="t('pages.index.title')">
      <li v-for="site in live.sites" :key="site.name">
        <SiteCard :site="site" />
      </li>
      <li v-for="name in beingMade" :key="name">
        <UCard :ui="{ body: 'grid gap-2 sm:p-4' }">
          <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
            <h2 class="text-base font-semibold text-highlighted">
              {{ name }}
            </h2>
            <UBadge size="sm" color="primary" variant="subtle" :label="t('pages.index.making')" />
          </div>
          <p class="flex items-center gap-1.5 text-label text-muted" aria-live="polite">
            <UIcon name="i-lucide-loader-circle" class="size-3.5 animate-spin motion-reduce:animate-none" aria-hidden="true" />
            {{ workingStep(name) }}…
          </p>
          <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-circle-stop" :label="t('pages.index.cancel')" @click="cancel(name)" />
        </UCard>
      </li>
    </ul>
    </div>
  </div>
</template>
