<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import type { Site } from '~/bindings'

// A site's folder in the editor (the chosen one, or another found), in the file manager, and removing the site (once
// it is stopped).
const props = defineProps<{ site: Site }>()
const { found, chosen, editor, name } = useEditor()
const { remove } = useSites()
const toast = useToast()

async function run(work: () => Promise<unknown>, title: string): Promise<void> {
  try {
    await work()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title, description: failure(error) })
  }
}
function openIn(which: string): Promise<void> {
  chosen.value = which
  return run(() => desk.openInEditor(props.site.name, which), t('SiteMenu.editorFailed'))
}
async function removeSite(): Promise<void> {
  if (await remove(props.site.name)) await navigateTo('/')
}

const items = computed<DropdownMenuItem[][]>(() => [
  (found.value ?? []).map(which => ({ label: t('SiteMenu.openIn', { editor: name(which) }), icon: 'i-lucide-code', onSelect: () => openIn(which) })),
  [{ label: t('SiteMenu.reveal'), icon: 'i-lucide-folder-open', onSelect: () => run(() => desk.revealSite(props.site.name), t('SiteMenu.revealFailed')) }],
  props.site.state === 'running' || props.site.state === 'starting'
    ? [{ label: t('SiteMenu.removeRunning'), icon: 'i-lucide-trash-2', disabled: true }]
    : [{ label: t('SiteMenu.remove'), icon: 'i-lucide-trash-2', color: 'error' as const, onSelect: removeSite }]
])
</script>

<template>
  <UFieldGroup>
    <UButton
      v-if="editor"
      color="neutral"
      variant="outline"
      icon="i-lucide-code"
      :label="t('SiteMenu.openIn', { editor: name(editor) })"
      @click="openIn(editor)"
    />
    <UDropdownMenu :items="items">
      <UButton color="neutral" variant="outline" icon="i-lucide-ellipsis" :aria-label="t('SiteMenu.more', { site: site.name })" />
    </UDropdownMenu>
  </UFieldGroup>
</template>
