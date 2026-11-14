<script setup lang="ts">
// The bar above every screen: the screen's title (its page's `title` meta, a text key, or the site's name on a
// site's screens) and whether the daemon runs,
// with a button to start it when it does not.
const route = useRoute()
const { live } = useLive()
const starting = ref(false)
const toast = useToast()
const palette = useState('palette', () => false)
const { mac } = useDesktop()
const title = computed(() => typeof route.meta.title === 'string' ? t(route.meta.title) : String(route.params.name ?? ''))

async function startDaemon(): Promise<void> {
  starting.value = true
  try {
    await desk.startDaemon()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('AppToolbar.startFailed'), description: failure(error) })
  } finally {
    starting.value = false
  }
}
</script>

<template>
  <header class="flex h-12 shrink-0 items-center gap-3 border-b border-default px-4">
    <h1 class="truncate text-sm font-semibold text-highlighted">
      {{ title }}
    </h1>
    <UButton class="ms-auto" size="sm" color="neutral" variant="ghost" icon="i-lucide-search" :aria-label="t('AppToolbar.search')" @click="palette = true">
      <span class="sr-only sm:not-sr-only">{{ t('AppToolbar.search') }}</span>
      <UKbd :value="mac ? 'meta' : 'ctrl'" /><UKbd value="K" />
    </UButton>
    <div class="flex items-center gap-2" role="status">
      <UBadge v-if="live.daemon.state === 'running'" color="success" variant="subtle" icon="i-lucide-activity" :label="t('AppToolbar.running')" />
      <UBadge v-else-if="live.daemon.state === 'connecting'" color="neutral" variant="subtle" icon="i-lucide-loader-circle" :label="t('AppToolbar.connecting')" :ui="{ leadingIcon: 'animate-spin motion-reduce:animate-none' }" />
      <template v-else>
        <UBadge color="warning" variant="subtle" icon="i-lucide-power-off" :label="t('AppToolbar.stopped')" />
        <UButton size="sm" icon="i-lucide-power" :label="t('AppToolbar.start')" :loading="starting" @click="startDaemon" />
      </template>
    </div>
  </header>
</template>
