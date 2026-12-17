<script setup lang="ts">
import type { TreeItem } from '@nuxt/ui'
import type { Entry, Shortcut, Site } from '~/bindings'

// A site's checkout as a tree, each folder read when it is opened; what git ignores, `.git` and `node_modules` shown
// only when asked. The shortcuts go straight to the places a developer goes to most. The chosen file or folder opens
// in the editor, the file manager or (a folder) the system's terminal, or has its path copied.
const props = defineProps<{ site: Site }>()
const toast = useToast()
const { editor, name: editorName } = useEditor()

const all = ref(false)
// Each folder read so far, by its path ('' is the root).
const folders = ref<Record<string, Entry[]>>({})
const cut = ref<Record<string, boolean>>({})
const shortcuts = ref<Shortcut[]>([])
const expanded = ref<string[]>([])
const chosen = ref<string | null>(null)
const problem = ref<string | null>(null)

async function read(path: string): Promise<void> {
  try {
    const listing = await desk.files(props.site.name, path, all.value)
    folders.value = { ...folders.value, [path]: listing.entries }
    cut.value = { ...cut.value, [path]: listing.cut }
    shortcuts.value = listing.shortcuts
    problem.value = null
  } catch (error) {
    if (path === '') problem.value = failure(error)
    else toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.files.readFailed'), description: failure(error) })
  }
}

// Again from the root for another site, or with ignored entries shown or not; the folders open stay open.
async function reload(): Promise<void> {
  const open = ['', ...expanded.value]
  folders.value = {}
  await Promise.all(open.map(read))
}
watch(() => props.site.name, () => {
  expanded.value = []
  chosen.value = null
  void reload()
}, { immediate: true })
watch(all, reload)

// A folder opened for the first time is read then.
watch(expanded, (now) => {
  for (const path of now) if (!(path in folders.value)) void read(path)
})

interface Node extends TreeItem {
  path: string
  folder: boolean
  ignored: boolean
}

function nodes(path: string): Node[] {
  const entries = folders.value[path]
  if (!entries) return [{ label: t('pages.site.files.reading'), path: `${path}/\u0000`, folder: false, ignored: false, disabled: true }]
  const listed: Node[] = entries.map(entry => ({
    label: entry.name,
    path: entry.path,
    folder: entry.folder,
    ignored: entry.ignored,
    icon: entry.folder ? undefined : 'i-lucide-file',
    class: entry.ignored ? 'opacity-60' : undefined,
    children: entry.folder ? nodes(entry.path) : undefined
  }))
  if (cut.value[path]) listed.push({ label: t('pages.site.files.cut'), path: `${path}/\u0001`, folder: false, ignored: false, disabled: true })
  if (!listed.length) listed.push({ label: t('pages.site.files.empty'), path: `${path}/\u0002`, folder: false, ignored: false, disabled: true })
  return listed
}
const items = computed(() => folders.value[''] ? nodes('') : [])

function find(list: Node[], path: string): Node | undefined {
  for (const node of list) {
    if (node.path === path) return node
    const found = node.children && find(node.children as Node[], path)
    if (found) return found
  }
  return undefined
}
const selected = computed<Node | undefined>({
  get: () => (chosen.value === null ? undefined : find(items.value, chosen.value)),
  set: (node) => { chosen.value = node?.path ?? null }
})

// A chosen file's text, previewed in the side panel (folders and files over the limit are not previewed).
const preview = ref<string | null>(null)
const previewProblem = ref<string | null>(null)
watch(selected, async (node) => {
  preview.value = null
  previewProblem.value = null
  if (!node || node.folder) return
  try {
    preview.value = await desk.fileContent(props.site.name, node.path)
  } catch (error) {
    previewProblem.value = failure(error)
  }
})

/** Opens the folders on the way to `path` (and `path` itself when it is a folder), then chooses it. */
async function go(shortcut: Shortcut): Promise<void> {
  const parts = shortcut.path.split('/')
  const ancestors = parts.slice(0, shortcut.folder ? parts.length : parts.length - 1).map((_, index) => parts.slice(0, index + 1).join('/'))
  await Promise.all(ancestors.filter(path => !(path in folders.value)).map(read))
  expanded.value = [...new Set([...expanded.value, ...ancestors])]
  chosen.value = shortcut.path
  // The tree's own keys go on from there.
  await nextTick()
  const item = tree.value?.querySelector<HTMLElement>('[role=treeitem][aria-selected=true]')
  item?.scrollIntoView({ block: 'center' })
  item?.focus()
}
const tree = useTemplateRef<HTMLDivElement>('tree')

/** The chosen entry's full path on this machine, written with the site folder's own separator. */
const fullPath = computed(() => {
  if (selected.value === undefined) return ''
  const separator = props.site.folder.includes('\\') ? '\\' : '/'
  return [props.site.folder.replace(/[\\/]+$/, ''), ...selected.value.path.split('/')].join(separator)
})

async function act(work: () => Promise<unknown>, title: string): Promise<void> {
  try {
    await work()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title, description: failure(error) })
  }
}
function openInEditor(): Promise<void> {
  const path = selected.value?.path
  const which = editor.value
  if (path === undefined || !which) return Promise.resolve()
  return act(() => desk.openFile(props.site.name, path, which, null), t('pages.site.files.editorFailed'))
}
function reveal(): Promise<void> {
  const path = selected.value?.path
  return path === undefined ? Promise.resolve() : act(() => desk.revealPath(props.site.name, path), t('pages.site.files.revealFailed'))
}
function terminal(): Promise<void> {
  const path = selected.value?.path
  return path === undefined ? Promise.resolve() : act(() => desk.openTerminal(props.site.name, path), t('pages.site.files.terminalFailed'))
}
async function copy(): Promise<void> {
  try {
    await navigator.clipboard.writeText(fullPath.value)
    toast.add({ color: 'success', icon: 'i-lucide-clipboard-check', title: t('pages.site.files.copied') })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.files.copyFailed'), description: failure(error) })
  }
}

const SHORTCUT_ICONS: Record<string, string> = {
  modules: 'i-lucide-puzzle',
  frontend: 'i-lucide-layout-template',
  migrations: 'i-lucide-database',
  env: 'i-lucide-key-round',
  claude: 'i-lucide-bot'
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4 p-4">
    <UAlert v-if="problem" color="error" variant="subtle" icon="i-lucide-circle-exclamation-point" :title="t('pages.site.files.readFailed')" :description="problem" />
    <div class="flex flex-wrap items-center gap-2">
      <nav v-if="shortcuts.length" class="flex flex-wrap gap-2" :aria-label="t('pages.site.files.shortcuts')">
        <UButton
          v-for="shortcut in shortcuts"
          :key="shortcut.name"
          size="sm"
          color="neutral"
          variant="outline"
          :icon="SHORTCUT_ICONS[shortcut.name] ?? 'i-lucide-file'"
          :label="t(`pages.site.files.shortcut.${shortcut.name}`)"
          :title="shortcut.path"
          @click="go(shortcut)"
        />
      </nav>
      <div class="ms-auto flex items-center gap-3">
        <USwitch v-model="all" :label="t('pages.site.files.showIgnored')" />
        <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-refresh-cw" :label="t('pages.site.files.refresh')" @click="reload" />
      </div>
    </div>
    <div class="grid grid-cols-1 gap-4 md:grid-cols-[minmax(0,1fr)_15rem]">
      <div ref="tree" class="min-h-48 overflow-auto rounded-md border border-default p-1">
        <UTree
          v-if="items.length"
          v-model="selected"
          v-model:expanded="expanded"
          :items="items"
          :get-key="(item: TreeItem) => String(item.path)"
          :aria-label="t('pages.site.files.tree', { site: site.name })"
          size="sm"
        />
      </div>
      <section class="grid content-start gap-2 self-start rounded-md border border-default p-3 md:sticky md:top-4" aria-labelledby="chosen" aria-live="polite">
        <h2 id="chosen" class="text-sm font-semibold text-highlighted">
          {{ selected ? selected.label : t('pages.site.files.noneChosen') }}
        </h2>
        <template v-if="selected">
          <p class="break-all font-mono text-label text-muted">
            {{ selected.path }}
          </p>
          <UButton
            color="neutral"
            variant="outline"
            icon="i-lucide-code"
            :label="editor ? t('pages.site.files.openIn', { editor: editorName(editor) }) : t('pages.site.files.noEditor')"
            :disabled="!editor"
            @click="openInEditor"
          />
          <UButton color="neutral" variant="outline" icon="i-lucide-folder-open" :label="t('pages.site.files.reveal')" @click="reveal" />
          <UButton v-if="selected.folder" color="neutral" variant="outline" icon="i-lucide-square-terminal" :label="t('pages.site.files.terminal')" @click="terminal" />
          <UButton color="neutral" variant="outline" icon="i-lucide-clipboard" :label="t('pages.site.files.copy')" @click="copy" />
          <pre v-if="preview !== null" class="max-h-64 overflow-auto rounded-sm border border-default bg-muted p-2 font-mono text-label whitespace-pre-wrap break-all">{{ preview }}</pre>
          <p v-else-if="previewProblem" class="text-label text-muted">
            {{ t('pages.site.files.noPreview') }}
          </p>
        </template>
        <p v-else class="text-ui text-muted">
          {{ t('pages.site.files.chooseHint') }}
        </p>
      </section>
    </div>
  </div>
</template>
