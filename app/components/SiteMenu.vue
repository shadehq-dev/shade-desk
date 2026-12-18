<script setup lang="ts">
import type { DropdownMenuItem } from '@nuxt/ui'
import type { Site } from '~/bindings'

// A site's folder in the editor (the chosen one, or another found), in the file manager, and removing the site (once
// it is stopped).
const props = defineProps<{ site: Site }>()
const { found, chosen, editor, name } = useEditor()
const { remove } = useSites()
const toast = useToast()

// True while one of the menu's actions (a mode switch, a rebuild, …) is on its way: a running site starts again
// with it, which can take minutes, so the other switch items wait.
const acting = ref(false)

async function run(work: () => Promise<unknown>, title: string): Promise<void> {
  acting.value = true
  try {
    await work()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title, description: failure(error) })
  } finally {
    acting.value = false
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

// How the site runs: production (the default: the SHADE image built from the checkout, one container serving the
// built admin, release mode on) or dev (its checkout, the watcher restarting the API, dev modules load); a running
// site starts again in the other mode. A site still in the old image-only mode (no longer offered) can switch to
// either.
async function setMode(mode: 'production' | 'dev'): Promise<void> {
  const site = props.site.name
  await run(async () => {
    await desk.setMode(site, mode)
    toast.add({
      color: 'success',
      icon: 'i-lucide-circle-check',
      title: mode === 'production' ? t('SiteMenu.productionOn', { site }) : t('SiteMenu.devOn', { site })
    })
  }, t('SiteMenu.modeFailed', { site }))
}

// Rebuilds the site's image from its checkout (after a git pull, say); an image-run site only (production or
// image mode). A running site starts again with the new image.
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

// A switch of mode, release or a rebuild starts the site again when it runs, so while it is starting or restarting
// (or a switch is already on its way) these wait: the daemon would queue them behind the start anyway.
const switching = computed(() => acting.value || props.site.state === 'starting' || props.site.state === 'restarting')

const items = computed<DropdownMenuItem[][]>(() => [
  (found.value ?? []).map(which => ({ label: t('SiteMenu.openIn', { editor: name(which) }), icon: 'i-lucide-code', onSelect: () => openIn(which) })),
  [{ label: t('SiteMenu.reveal'), icon: 'i-lucide-folder-open', onSelect: () => run(() => desk.revealSite(props.site.name), t('SiteMenu.revealFailed')) }],
  // Release mode is part of the production profile, so there is nothing to switch there.
  ...props.site.mode === 'production' ? [] : [[{ label: props.site.release ? t('SiteMenu.releaseTurnOff') : t('SiteMenu.releaseTurnOn'), icon: 'i-lucide-shield-check', disabled: switching.value, onSelect: toggleRelease }]],
  ...props.site.mode === 'dev'
    ? [[{ label: t('SiteMenu.runProduction'), icon: 'i-lucide-globe', disabled: switching.value, onSelect: () => setMode('production') }]]
    : [
        [{ label: t('SiteMenu.runFromCheckout'), icon: 'i-lucide-code', disabled: switching.value, onSelect: () => setMode('dev') }],
        // A site still in the image-only mode also gets the production profile offered.
        ...props.site.mode === 'image' ? [[{ label: t('SiteMenu.runProduction'), icon: 'i-lucide-globe', disabled: switching.value, onSelect: () => setMode('production') }]] : []
      ],
  ...(props.site.mode === 'image' || props.site.mode === 'production') ? [[{ label: t('SiteMenu.rebuild'), icon: 'i-lucide-hammer', disabled: switching.value, onSelect: rebuildImage }]] : [],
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
