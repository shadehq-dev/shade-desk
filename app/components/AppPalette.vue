<script setup lang="ts">
/*
 * The command palette (Ctrl+K, ⌘K on macOS), as in Haunt: one search over Desk's screens, the sites to go to, and
 * what can be done to each (start, stop, restart, open its frontend or admin, open its folder in the editor).
 */
// Open from Ctrl+K or the toolbar's search button (AppToolbar).
const open = useState('palette', () => false)
const term = ref('')
const router = useRouter()
const { live } = useLive()
const { run: act, open: openSite } = useSiteActions()
const { editor, name: editorName } = useEditor()
const { add, create, remove } = useSites()
const { link } = useSiteTabs()
const route = useRoute()
// The site whose screen is open, if any: its screens go into the palette too.
const here = computed(() => {
  const match = /^\/sites\/([^/]+)/.exec(route.path)
  return match ? live.value.sites.find(site => site.name === match[1]) : undefined
})

defineShortcuts({ meta_k: () => { open.value = !open.value } })
watch(open, (now) => { if (!now) term.value = '' })

function run(action: () => unknown): void {
  open.value = false
  void action()
}

const groups = computed(() => [
  {
    id: 'screens',
    label: t('AppPalette.screens'),
    items: [
      { label: t('AppPalette.sites'), icon: 'i-lucide-server', onSelect: () => run(() => router.push('/')) },
      { label: t('AppPalette.settings'), icon: 'i-lucide-settings', onSelect: () => run(() => router.push('/settings')) },
      { label: t('AppPalette.add'), icon: 'i-lucide-folder-plus', onSelect: () => run(add) },
      { label: t('AppPalette.new'), icon: 'i-lucide-git-branch-plus', onSelect: () => run(create) }
    ]
  },
  {
    id: 'sites',
    label: t('AppPalette.goTo'),
    items: live.value.sites.map(site => ({ label: site.name, suffix: t(`SiteStateBadge.${site.state}`), icon: 'i-lucide-globe', onSelect: () => run(() => router.push(link(site.name, site.mode))) }))
  },
  ...here.value
    ? [{
        id: 'screens-here',
        label: t('AppPalette.hereScreens', { site: here.value.name }),
        items: siteScreens(here.value.name, here.value.services, here.value.mode).map(tab => ({ label: tab.label as string, icon: tab.icon, onSelect: () => run(() => router.push(String(tab.to))) }))
      }]
    : [],
  {
    id: 'actions',
    label: t('AppPalette.actions'),
    items: live.value.sites.flatMap((site) => {
      const up = site.state === 'running' || site.state === 'starting' || site.state === 'restarting'
      return [
        ...up
          ? [
              { label: t('AppPalette.stop', { site: site.name }), icon: 'i-lucide-square', onSelect: () => run(() => act(site.name, 'down')) },
              { label: t('AppPalette.restart', { site: site.name }), icon: 'i-lucide-rotate-cw', onSelect: () => run(() => act(site.name, 'restart')) }
            ]
          : [{ label: t('AppPalette.start', { site: site.name }), icon: 'i-lucide-play', onSelect: () => run(() => act(site.name, 'up')) }],
        ...site.frontendUrl ? [{ label: t('AppPalette.frontend', { site: site.name }), icon: 'i-lucide-external-link', onSelect: () => run(() => openSite(site.name, false)) }] : [],
        { label: t('AppPalette.admin', { site: site.name }), icon: 'i-lucide-external-link', onSelect: () => run(() => openSite(site.name, true)) },
        ...editor.value ? [{ label: t('AppPalette.editor', { site: site.name, editor: editorName(editor.value) }), icon: 'i-lucide-code', onSelect: () => run(() => desk.openInEditor(site.name, editor.value!)) }] : [],
        ...site.state === 'stopped' || site.state === 'failed' ? [{ label: t('AppPalette.remove', { site: site.name }), icon: 'i-lucide-trash', onSelect: () => run(() => remove(site.name)) }] : []
      ]
    })
  }
].filter(group => group.items.length))
</script>

<template>
  <UModal v-model:open="open" :ui="{ content: 'max-w-2xl' }" :title="t('AppPalette.title')" :description="t('AppPalette.description')">
    <template #content>
      <UCommandPalette
        v-model:search-term="term"
        :groups="groups"
        :placeholder="t('AppPalette.placeholder')"
        close
        class="h-[28rem]"
        @update:open="(value: boolean) => { open = value }"
      />
    </template>
  </UModal>
</template>
