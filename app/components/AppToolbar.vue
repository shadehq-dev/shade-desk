<script setup lang="ts">
// The bar above every screen: the screen's title (its page's `title` meta, a text key, or the site's name on a site's
// screens), the operations going on anywhere (a site being made or taken apart), and the screen's own state and
// buttons, which each page puts in #toolbar-actions (a Teleport).
const route = useRoute()
const title = computed(() => typeof route.meta.title === 'string' ? t(route.meta.title) : String(route.params.name ?? ''))
const { working, workingStep } = useLive()
const going = computed(() => Object.keys(working.value))
const toast = useToast()

async function cancel(name: string): Promise<void> {
  try {
    await desk.cancelSite(name)
    toast.add({ color: 'neutral', icon: 'i-lucide-circle-stop', title: t('AppToolbar.cancelled', { site: name }) })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: failure(error) })
  }
}
</script>

<template>
  <header class="flex min-h-12 shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b border-default px-4 py-2">
    <h1 class="truncate text-sm font-semibold text-highlighted">
      {{ title }}
    </h1>
    <UPopover v-if="going.length">
      <UButton size="sm" color="neutral" variant="outline" :aria-label="t('AppToolbar.activity', { count: going.length })">
        <UIcon name="i-lucide-loader-circle" class="size-4 animate-spin motion-reduce:animate-none" aria-hidden="true" />
        {{ t('AppToolbar.activity', { count: going.length }) }}
      </UButton>
      <template #content>
        <ul class="grid gap-2 p-2" :aria-label="t('AppToolbar.activity', { count: going.length })">
          <li v-for="name in going" :key="name" class="flex items-center gap-2">
            <UIcon name="i-lucide-loader-circle" class="size-3.5 shrink-0 animate-spin motion-reduce:animate-none" aria-hidden="true" />
            <span class="min-w-0 flex-1 truncate text-ui">
              <span class="font-medium text-highlighted">{{ name }}</span>
              <span class="text-muted"> — {{ workingStep(name) }}…</span>
            </span>
            <UButton size="xs" color="neutral" variant="ghost" icon="i-lucide-circle-stop" :label="t('AppToolbar.cancel')" @click="cancel(name)" />
          </li>
        </ul>
      </template>
    </UPopover>
    <div id="toolbar-actions" class="flex min-w-0 flex-1 flex-wrap items-center gap-2" />
  </header>
</template>
