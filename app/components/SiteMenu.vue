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
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title, description: failure(error) })
  }
}
function openIn(which: string): Promise<void> {
  chosen.value = which
  return run(() => desk.openInEditor(props.site.name, which), t('SiteMenu.editorFailed'))
}
async function removeSite(): Promise<void> {
  if (await remove(props.site.name)) await navigateTo('/')
}

// Starts the site again from an empty database with a new admin, after a snapshot of what was there; the site's
// name typed first, as for an agent.
async function resetSite(): Promise<void> {
  const site = props.site.name
  const answer = await useDialog().prompt({
    title: t('SiteMenu.resetTitle', { site }),
    description: t('SiteMenu.resetDescription', { site }),
    input: { label: t('SiteMenu.typeName', { site }), value: '', placeholder: site, match: site },
    confirm: t('SiteMenu.resetConfirm')
  })
  if (!answer) return
  await run(async () => {
    await desk.resetSite(site)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('SiteMenu.reseted', { site }) })
  }, t('SiteMenu.resetFailed', { site }))
}

// How the site runs: from its checkout (dev: the watcher restarts the API on a change, dev modules load), or from the
// SHADE image built from it (one container serving the built admin, dev-only variables refused as in production);
// a running site starts again in the other mode.
async function toggleMode(): Promise<void> {
  const site = props.site.name
  const mode = props.site.mode === 'image' ? 'dev' : 'image'
  await run(async () => {
    await desk.setMode(site, mode)
    toast.add({
      color: 'success',
      icon: 'i-lucide-circle-check',
      title: mode === 'image' ? t('SiteMenu.imageOn', { site }) : t('SiteMenu.imageOff', { site })
    })
  }, t('SiteMenu.modeFailed', { site }))
}

// Rebuilds the site's image from its checkout (after a git pull, say); an image-mode site only. A running site
// starts again with the new image.
async function rebuildImage(): Promise<void> {
  const site = props.site.name
  await run(async () => {
    await desk.rebuildSite(site)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('SiteMenu.rebuilt', { site }) })
  }, t('SiteMenu.rebuildFailed', { site }))
}

// Release mode: the site's API then refuses the development-only variables (SHADE_DEV_MODULES, SHADE_TEST_ENTITIES),
// as a SHADE image does, and its admin starts without Nuxt DevTools; a running site starts again with the change.
async function toggleRelease(): Promise<void> {
  const site = props.site.name
  const on = !props.site.release
  await run(async () => {
    await desk.setRelease(site, on)
    toast.add({
      color: 'success',
      icon: 'i-lucide-circle-check',
      title: on ? t('SiteMenu.releaseOn', { site }) : t('SiteMenu.releaseOff', { site })
    })
  }, t('SiteMenu.releaseFailed', { site }))
}

// A content export of the site (never people or secrets) written into Desk's data folder; the toast offers to show
// the file in the file manager.
async function exportContent(): Promise<void> {
  await run(async () => {
    const file = await desk.exportContent(props.site.name)
    toast.add({
      color: 'success',
      icon: 'i-lucide-circle-check',
      title: t('SiteMenu.exported', { site: props.site.name }),
      description: file,
      actions: [{ label: t('SiteMenu.reveal'), icon: 'i-lucide-folder-open', onClick: () => desk.revealAny(file) }]
    })
  }, t('SiteMenu.exportFailed'))
}

// A SHADE content export (.tar) loaded into the site: a snapshot is taken first, the site set up from empty, the
// export loaded; a refused import puts the snapshot back. The daemon reports each step on the site's card.
async function importContent(): Promise<void> {
  const file = await pickFile(t('SiteMenu.importPick'), ['tar'])
  if (!file) return
  const yes = await useDialog().confirm({
    title: t('SiteMenu.importTitle', { site: props.site.name }),
    description: t('SiteMenu.importDescription', { site: props.site.name, file }),
    confirm: t('SiteMenu.importConfirm')
  })
  if (!yes) return
  await run(async () => {
    const imported = await desk.importContent(props.site.name, file)
    toast.add({
      color: 'success',
      icon: 'i-lucide-circle-check',
      title: t('SiteMenu.imported', { site: props.site.name }),
      description: [imported.switchedOn.length ? t('SiteMenu.importedOn', { modules: imported.switchedOn.join(', ') }) : null, ...imported.notes].filter(Boolean).join('\n') || undefined
    })
  }, t('SiteMenu.importFailed'))
}

const items = computed<DropdownMenuItem[][]>(() => [
  (found.value ?? []).map(which => ({ label: t('SiteMenu.openIn', { editor: name(which) }), icon: 'i-lucide-code', onSelect: () => openIn(which) })),
  [{ label: t('SiteMenu.reveal'), icon: 'i-lucide-folder-open', onSelect: () => run(() => desk.revealSite(props.site.name), t('SiteMenu.revealFailed')) }],
  [{ label: props.site.release ? t('SiteMenu.releaseTurnOff') : t('SiteMenu.releaseTurnOn'), icon: 'i-lucide-shield-check', onSelect: toggleRelease }],
  [{ label: props.site.mode === 'image' ? t('SiteMenu.runFromCheckout') : t('SiteMenu.runFromImage'), icon: 'i-lucide-box', onSelect: toggleMode }],
  ...props.site.mode === 'image' ? [[{ label: t('SiteMenu.rebuild'), icon: 'i-lucide-hammer', onSelect: rebuildImage }]] : [],
  [{ label: t('SiteMenu.import'), icon: 'i-lucide-file-input', onSelect: importContent }],
  [{ label: t('SiteMenu.export'), icon: 'i-lucide-file-output', disabled: props.site.state !== 'running', onSelect: exportContent }],
  [{ label: t('SiteMenu.reset'), icon: 'i-lucide-rotate-ccw', color: 'error' as const, disabled: props.site.state === 'running' || props.site.state === 'starting' || props.site.state === 'restarting', onSelect: resetSite }],
  props.site.state === 'running' || props.site.state === 'starting' || props.site.state === 'restarting'
    ? [{ label: t('SiteMenu.removeRunning'), icon: 'i-lucide-trash', disabled: true }]
    : [{ label: t('SiteMenu.remove'), icon: 'i-lucide-trash', color: 'error' as const, onSelect: removeSite }]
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
