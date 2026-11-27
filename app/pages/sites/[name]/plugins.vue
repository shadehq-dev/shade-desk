<script setup lang="ts">
import type { Plugin, Plugins, Site } from '~/bindings'

// A site's plugins: a new one from SHADE's plugin template, the plugin folders of the developer's linked to it (to link
// and unlink, each checked by SHADE's plugin check with its problems and a link to the place one names), and its own (a
// workspace's plugins/). Each says whether SHADE loaded it and when the API last started again for a change in it; a
// running site starts again to load a link or an unlink.
const props = defineProps<{ site: Site }>()
const plugins = ref<Plugins | null>(null)
const loading = ref(false)
const busy = ref(false)
const toast = useToast()
const { editor } = useEditor()

/** The plugins, with SHADE's check kept since the site last started; `fresh` asks SHADE again. */
async function load(fresh = false): Promise<void> {
  loading.value = true
  try {
    plugins.value = await desk.plugins(props.site.name, fresh)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.plugins.failed'), description: failure(error) })
  } finally {
    loading.value = false
  }
}
watch(() => props.site.name, () => {
  plugins.value = null
  void load()
}, { immediate: true })
// A start or a stop changes what SHADE loaded.
watch(() => props.site.state, (state, before) => {
  if (state !== before && (state === 'running' || state === 'failed')) void load()
})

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

// A new plugin: its name, then the folder its own folder (shade-plugin-<name>) goes in.
// As the daemon takes it (`plugin_dev::check_name`).
const NAME = /^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/
const NAME_LENGTH = 40
const making = reactive({ open: false, name: '' })
const nameProblem = computed(() => making.name && (!NAME.test(making.name) || making.name.length > NAME_LENGTH) ? t('pages.site.plugins.badName', { length: NAME_LENGTH }) : null)
async function make(): Promise<void> {
  if (!making.name || nameProblem.value) return
  const parent = await pickFolder(t('pages.site.plugins.pickParent', { name: `shade-plugin-${making.name}` }))
  if (!parent) return
  busy.value = true
  try {
    const made = await desk.newPlugin(props.site.name, making.name, parent)
    if (made.installError) toast.add({ color: 'warning', icon: 'i-lucide-triangle-alert', title: t('pages.site.plugins.madeNotInstalled', { name: making.name }), description: made.installError, duration: 0 })
    else toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.plugins.made', { name: making.name }), description: made.folder })
    making.open = false
    making.name = ''
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.plugins.makeFailed'), description: failure(error) })
  } finally {
    busy.value = false
    await load()
  }
}

/** Opens a file of a plugin (its folder for an empty one) in the editor, at a line when one is known. */
async function open(plugin: Plugin, own: boolean, file: string, line: number | null): Promise<void> {
  if (!editor.value) return
  try {
    if (own) await desk.openFile(props.site.name, `plugins/${plugin.name}/${file}`, editor.value, line)
    else await desk.openPluginFile(props.site.name, plugin.folder, file, editor.value, line)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.plugins.openFailed'), description: failure(error) })
  }
}

const when = (at: string) => new Date(at).toLocaleString()
const loadedLabel = (plugin: Plugin) => plugin.loaded === null ? null : plugin.loaded ? t('pages.site.plugins.loaded') : t('pages.site.plugins.notLoaded')
const groups = computed(() => [
  { id: 'linked', own: false, list: plugins.value?.linked ?? [] },
  { id: 'own', own: true, list: plugins.value?.own ?? [] }
])
</script>

<template>
  <div class="grid grid-cols-1 gap-4 p-4">
    <div class="flex flex-wrap items-center gap-2">
      <UButton icon="i-lucide-plus" :label="t('pages.site.plugins.new')" :disabled="busy" @click="making.open = !making.open" />
      <UButton color="neutral" variant="outline" icon="i-lucide-link" :label="t('pages.site.plugins.link')" :loading="busy" :disabled="busy" @click="link" />
      <UButton class="ms-auto" color="neutral" variant="outline" icon="i-lucide-refresh-cw" :label="t('pages.site.plugins.checkAgain')" :loading="loading" :disabled="loading" @click="load(true)" />
    </div>

    <form v-if="making.open" class="grid gap-2 rounded-md border border-default p-3" aria-labelledby="new-plugin" @submit.prevent="make">
      <h2 id="new-plugin" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.plugins.newTitle') }}
      </h2>
      <p class="text-ui text-muted">
        {{ t('pages.site.plugins.newHint') }}
      </p>
      <div class="flex flex-wrap items-end gap-2">
        <UFormField :label="t('pages.site.plugins.name')" :error="nameProblem ?? undefined" :help="nameProblem ? undefined : t('pages.site.plugins.nameHint')">
          <UInput v-model="making.name" autocomplete="off" spellcheck="false" placeholder="opening-times" class="font-mono" />
        </UFormField>
        <UButton type="submit" icon="i-lucide-folder-plus" :label="t('pages.site.plugins.make')" :loading="busy" :disabled="busy || !making.name || !!nameProblem" />
      </div>
    </form>

    <UAlert
      v-if="plugins?.checkError"
      color="warning"
      variant="subtle"
      icon="i-lucide-triangle-alert"
      :title="t('pages.site.plugins.checkFailed')"
      :description="plugins.checkError"
    />

    <section v-for="group in groups" :key="group.id" class="grid grid-cols-1 gap-2" :aria-labelledby="`plugins-${group.id}`">
      <h2 :id="`plugins-${group.id}`" class="text-sm font-semibold text-highlighted">
        {{ group.own ? t('pages.site.plugins.ownTitle') : t('pages.site.plugins.linkedTitle') }}
      </h2>
      <p v-if="!group.own" class="text-ui text-muted">
        {{ t('pages.site.plugins.linkedHint') }}
      </p>
      <p v-if="!plugins && loading" class="text-ui text-muted">
        {{ t('pages.site.plugins.checking') }}
      </p>
      <ul v-else-if="group.list.length" class="divide-y divide-default rounded-md border border-default">
        <li v-for="plugin in group.list" :key="plugin.folder" class="grid min-w-0 grid-cols-1 gap-2 px-3 py-2">
          <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
            <div class="min-w-0 flex-1 basis-48">
              <p class="flex flex-wrap items-center gap-2 text-ui text-highlighted">
                {{ plugin.name }}
                <UBadge v-if="loadedLabel(plugin)" size="sm" variant="subtle" :color="plugin.loaded ? 'success' : 'warning'" :label="loadedLabel(plugin)!" />
                <UBadge v-if="plugin.problems?.length" size="sm" variant="subtle" color="error" :label="t('pages.site.plugins.problems', { count: plugin.problems.length })" />
                <UBadge v-else-if="plugin.problems" size="sm" variant="subtle" color="success" :label="t('pages.site.plugins.checked')" />
              </p>
              <p class="truncate font-mono text-label text-muted" :title="plugin.folder">
                {{ plugin.folder }}
              </p>
            </div>
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-code"
              :label="t('pages.site.plugins.open')"
              :aria-label="t('pages.site.plugins.openPlugin', { plugin: plugin.name })"
              :disabled="!editor"
              @click="open(plugin, group.own, '', null)"
            />
            <UButton
              v-if="!group.own"
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-unlink"
              :label="t('pages.site.plugins.unlink')"
              :aria-label="t('pages.site.plugins.unlinkPlugin', { plugin: plugin.name })"
              :disabled="busy"
              @click="change(plugin.folder, false)"
            />
          </div>

          <ul v-if="plugin.problems?.length" class="grid grid-cols-1 gap-1" :aria-label="t('pages.site.plugins.problemsOf', { plugin: plugin.name })">
            <li v-for="(problem, index) in plugin.problems" :key="index" class="flex flex-wrap items-start gap-2 text-ui text-error">
              <span class="min-w-0 flex-1 break-words">{{ problem.message }}</span>
              <UButton
                v-if="problem.file"
                size="xs"
                color="neutral"
                variant="link"
                :label="problem.line ? `${problem.file}:${problem.line}` : problem.file"
                :aria-label="t('pages.site.plugins.openAt', { file: problem.file, line: problem.line ?? 1 })"
                :disabled="!editor"
                @click="open(plugin, group.own, problem.file, problem.line)"
              />
            </li>
          </ul>

          <div v-if="plugin.build" class="grid min-w-0 grid-cols-1 gap-1 text-ui" :class="plugin.build.failed ? 'text-error' : 'text-muted'">
            <p class="flex flex-wrap items-center gap-2">
              <span>
                {{ plugin.build.failed ? t('pages.site.plugins.buildFailed', { file: plugin.build.file }) : t('pages.site.plugins.built', { file: plugin.build.file }) }}
                <time :datetime="plugin.build.at">{{ when(plugin.build.at) }}</time>
              </span>
              <UButton
                v-if="plugin.build.errorFile"
                size="xs"
                color="neutral"
                variant="link"
                :label="plugin.build.errorLine ? `${plugin.build.errorFile}:${plugin.build.errorLine}` : plugin.build.errorFile"
                :aria-label="t('pages.site.plugins.openAt', { file: plugin.build.errorFile, line: plugin.build.errorLine ?? 1 })"
                :disabled="!editor"
                @click="open(plugin, group.own, plugin.build.errorFile, plugin.build.errorLine)"
              />
            </p>
            <details v-if="plugin.build.said.length" class="min-w-0">
              <summary class="cursor-pointer">
                {{ t('pages.site.plugins.said') }}
              </summary>
              <pre class="mt-1 max-h-64 overflow-auto rounded-sm border border-default p-2 font-mono text-label whitespace-pre-wrap break-all text-default">{{ plugin.build.said.join('\n') }}</pre>
            </details>
          </div>
        </li>
      </ul>
      <p v-else class="text-ui text-muted">
        {{ group.own ? t('pages.site.plugins.noneOwn') : t('pages.site.plugins.noneLinked') }}
      </p>
    </section>
  </div>
</template>
