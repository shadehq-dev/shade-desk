<script setup lang="ts">
import type { Plugins, Site } from '~/bindings'

// A site's plugins: its own (a workspace's plugins/, always loaded) and plugin folders of the developer's linked to
// it, to link and unlink; a running site starts again to load the change.
const props = defineProps<{ site: Site }>()
const plugins = ref<Plugins | null>(null)
const busy = ref(false)
const toast = useToast()

async function load(): Promise<void> {
  try {
    plugins.value = await desk.plugins(props.site.name)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.plugins.failed'), description: failure(error) })
  }
}
watch(() => props.site.name, load, { immediate: true })

async function change(folder: string, linked: boolean): Promise<void> {
  busy.value = true
  try {
    await desk.linkPlugin(props.site.name, folder, linked)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: linked ? t('pages.site.plugins.linked') : t('pages.site.plugins.unlinked') })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.plugins.failed'), description: failure(error) })
  } finally {
    busy.value = false
    await load()
  }
}

async function link(): Promise<void> {
  const folder = await pickFolder(t('pages.site.plugins.pick'))
  if (folder) await change(folder, true)
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4 p-4">
    <section class="grid grid-cols-1 gap-2" aria-labelledby="linked">
      <div class="flex flex-wrap items-center gap-2">
        <h2 id="linked" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.plugins.linkedTitle') }}
        </h2>
        <UButton class="ms-auto" icon="i-lucide-link" :label="t('pages.site.plugins.link')" :loading="busy" :disabled="busy" @click="link" />
      </div>
      <p class="text-ui text-muted">
        {{ t('pages.site.plugins.linkedHint') }}
      </p>
      <ul v-if="plugins?.linked.length" class="divide-y divide-default rounded-md border border-default">
        <li v-for="plugin in plugins.linked" :key="plugin.folder" class="flex flex-wrap items-center gap-x-4 gap-y-1 px-3 py-2">
          <div class="min-w-0 flex-1">
            <p class="text-ui text-highlighted">
              {{ plugin.name }}
            </p>
            <p class="truncate font-mono text-label text-muted" :title="plugin.folder">
              {{ plugin.folder }}
            </p>
          </div>
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-unlink"
            :label="t('pages.site.plugins.unlink')"
            :aria-label="t('pages.site.plugins.unlinkPlugin', { plugin: plugin.name })"
            :disabled="busy"
            @click="change(plugin.folder, false)"
          />
        </li>
      </ul>
      <p v-else class="text-ui text-muted">
        {{ t('pages.site.plugins.noneLinked') }}
      </p>
    </section>
    <section class="grid grid-cols-1 gap-2" aria-labelledby="own">
      <h2 id="own" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.plugins.ownTitle') }}
      </h2>
      <ul v-if="plugins?.own.length" class="divide-y divide-default rounded-md border border-default">
        <li v-for="plugin in plugins.own" :key="plugin.folder" class="px-3 py-2">
          <p class="text-ui text-highlighted">
            {{ plugin.name }}
          </p>
          <p class="truncate font-mono text-label text-muted" :title="plugin.folder">
            {{ plugin.folder }}
          </p>
        </li>
      </ul>
      <p v-else class="text-ui text-muted">
        {{ t('pages.site.plugins.noneOwn') }}
      </p>
    </section>
  </div>
</template>
