<script setup lang="ts">
import type { Module, Modules, Site } from '~/bindings'

// A site's modules: a new one from SHADE's module template, the module folders of the developer's linked to it (to link
// and unlink, each checked by SHADE's module check with its problems and a link to the place one names), and its own (a
// workspace's modules/). Each says whether SHADE loaded it and when the API last started again for a change in it; a
// running site starts again to load a link or an unlink.
const props = defineProps<{ site: Site }>()
const modules = ref<Modules | null>(null)
const loading = ref(false)
const busy = ref(false)
const toast = useToast()
const { editor } = useEditor()

/** The modules, with SHADE's check kept since the site last started; `fresh` asks SHADE again. */
async function load(fresh = false): Promise<void> {
  loading.value = true
  try {
    modules.value = await desk.modules(props.site.name, fresh)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.modules.failed'), description: failure(error) })
  } finally {
    loading.value = false
  }
}
watch(() => props.site.name, () => {
  modules.value = null
  void load()
}, { immediate: true })
// A start or a stop changes what SHADE loaded.
watch(() => props.site.state, (state, before) => {
  if (state !== before && (state === 'running' || state === 'failed')) void load()
})

async function change(folder: string, linked: boolean): Promise<void> {
  busy.value = true
  try {
    await desk.linkModule(props.site.name, folder, linked)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: linked ? t('pages.site.modules.linked') : t('pages.site.modules.unlinked') })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.modules.failed'), description: failure(error) })
  } finally {
    busy.value = false
    await load()
  }
}

async function link(): Promise<void> {
  const folder = await pickFolder(t('pages.site.modules.pick'))
  if (folder) await change(folder, true)
}

// A new module: its name, then the folder its own folder (shade-module-<name>) goes in.
// As the daemon takes it (`module_dev::check_name`).
const NAME = /^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$/
const NAME_LENGTH = 40
const making = reactive({ open: false, name: '' })
const nameProblem = computed(() => making.name && (!NAME.test(making.name) || making.name.length > NAME_LENGTH) ? t('pages.site.modules.badName', { length: NAME_LENGTH }) : null)
async function make(): Promise<void> {
  if (!making.name || nameProblem.value) return
  const parent = await pickFolder(t('pages.site.modules.pickParent', { name: `shade-module-${making.name}` }))
  if (!parent) return
  busy.value = true
  try {
    const made = await desk.newModule(props.site.name, making.name, parent)
    if (made.installError) toast.add({ color: 'warning', icon: 'i-lucide-triangle-exclamation-point', title: t('pages.site.modules.madeNotInstalled', { name: making.name }), description: made.installError, duration: 0 })
    else toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.modules.made', { name: making.name }), description: made.folder })
    making.open = false
    making.name = ''
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.modules.makeFailed'), description: failure(error) })
  } finally {
    busy.value = false
    await load()
  }
}

/** Opens a file of a module (its folder for an empty one) in the editor, at a line when one is known. */
async function open(module: Module, own: boolean, file: string, line: number | null): Promise<void> {
  if (!editor.value) return
  try {
    if (own) await desk.openFile(props.site.name, `modules/${module.name}/${file}`, editor.value, line)
    else await desk.openModuleFile(props.site.name, module.folder, file, editor.value, line)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.modules.openFailed'), description: failure(error) })
  }
}

const when = (at: string) => new Date(at).toLocaleString()
const loadedLabel = (module: Module) => module.loaded === null ? null : module.loaded ? t('pages.site.modules.loaded') : t('pages.site.modules.notLoaded')
const groups = computed(() => [
  { id: 'linked', own: false, list: modules.value?.linked ?? [] },
  { id: 'own', own: true, list: modules.value?.own ?? [] }
])
</script>

<template>
  <div class="grid grid-cols-1 gap-4 p-4">
    <div class="flex flex-wrap items-center gap-2">
      <UButton icon="i-lucide-plus" :label="t('pages.site.modules.new')" :disabled="busy" @click="making.open = !making.open" />
      <UButton color="neutral" variant="outline" icon="i-lucide-link" :label="t('pages.site.modules.link')" :loading="busy" :disabled="busy" @click="link" />
      <UButton class="ms-auto" color="neutral" variant="outline" icon="i-lucide-refresh-cw" :label="t('pages.site.modules.checkAgain')" :loading="loading" :disabled="loading" @click="load(true)" />
    </div>

    <form v-if="making.open" class="grid gap-2 rounded-md border border-default p-3" aria-labelledby="new-module" @submit.prevent="make">
      <h2 id="new-module" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.modules.newTitle') }}
      </h2>
      <p class="text-ui text-muted">
        {{ t('pages.site.modules.newHint') }}
      </p>
      <div class="flex flex-wrap items-end gap-2">
        <UFormField :label="t('pages.site.modules.name')" :error="nameProblem ?? undefined" :help="nameProblem ? undefined : t('pages.site.modules.nameHint')">
          <UInput v-model="making.name" autocomplete="off" spellcheck="false" placeholder="opening-times" class="font-mono" />
        </UFormField>
        <UButton type="submit" icon="i-lucide-folder-plus" :label="t('pages.site.modules.make')" :loading="busy" :disabled="busy || !making.name || !!nameProblem" />
      </div>
    </form>

    <UAlert
      v-if="modules?.checkError"
      color="warning"
      variant="subtle"
      icon="i-lucide-triangle-exclamation-point"
      :title="t('pages.site.modules.checkFailed')"
      :description="modules.checkError"
    />

    <section v-for="group in groups" :key="group.id" class="grid grid-cols-1 gap-2" :aria-labelledby="`modules-${group.id}`">
      <h2 :id="`modules-${group.id}`" class="text-sm font-semibold text-highlighted">
        {{ group.own ? t('pages.site.modules.ownTitle') : t('pages.site.modules.linkedTitle') }}
      </h2>
      <p v-if="!group.own" class="text-ui text-muted">
        {{ t('pages.site.modules.linkedHint') }}
      </p>
      <p v-if="!modules && loading" class="text-ui text-muted">
        {{ t('pages.site.modules.checking') }}
      </p>
      <ul v-else-if="group.list.length" class="divide-y divide-default rounded-md border border-default">
        <li v-for="module in group.list" :key="module.folder" class="grid min-w-0 grid-cols-1 gap-2 px-3 py-2">
          <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
            <div class="min-w-0 flex-1 basis-48">
              <p class="flex flex-wrap items-center gap-2 text-ui text-highlighted">
                {{ module.name }}
                <UBadge v-if="loadedLabel(module)" size="sm" variant="subtle" :color="module.loaded ? 'success' : 'warning'" :label="loadedLabel(module)!" />
                <UBadge v-if="module.problems?.length" size="sm" variant="subtle" color="error" :label="t('pages.site.modules.problems', { count: module.problems.length })" />
                <UBadge v-else-if="module.problems" size="sm" variant="subtle" color="success" :label="t('pages.site.modules.checked')" />
              </p>
              <p class="truncate font-mono text-label text-muted" :title="module.folder">
                {{ module.folder }}
              </p>
            </div>
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-code"
              :label="t('pages.site.modules.open')"
              :aria-label="t('pages.site.modules.openModule', { module: module.name })"
              :disabled="!editor"
              @click="open(module, group.own, '', null)"
            />
            <UButton
              v-if="!group.own"
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-unlink"
              :label="t('pages.site.modules.unlink')"
              :aria-label="t('pages.site.modules.unlinkModule', { module: module.name })"
              :disabled="busy"
              @click="change(module.folder, false)"
            />
          </div>

          <ul v-if="module.problems?.length" class="grid grid-cols-1 gap-1" :aria-label="t('pages.site.modules.problemsOf', { module: module.name })">
            <li v-for="(problem, index) in module.problems" :key="index" class="flex flex-wrap items-start gap-2 text-ui text-error">
              <span class="min-w-0 flex-1 break-words">{{ problem.message }}</span>
              <UButton
                v-if="problem.file"
                size="xs"
                color="neutral"
                variant="link"
                :label="problem.line ? `${problem.file}:${problem.line}` : problem.file"
                :aria-label="t('pages.site.modules.openAt', { file: problem.file, line: problem.line ?? 1 })"
                :disabled="!editor"
                @click="open(module, group.own, problem.file, problem.line)"
              />
            </li>
          </ul>

          <div v-if="module.build" class="grid min-w-0 grid-cols-1 gap-1 text-ui" :class="module.build.failed ? 'text-error' : 'text-muted'">
            <p class="flex flex-wrap items-center gap-2">
              <span>
                {{ module.build.failed ? t('pages.site.modules.buildFailed', { file: module.build.file }) : t('pages.site.modules.built', { file: module.build.file }) }}
                <time :datetime="module.build.at">{{ when(module.build.at) }}</time>
              </span>
              <UButton
                v-if="module.build.errorFile"
                size="xs"
                color="neutral"
                variant="link"
                :label="module.build.errorLine ? `${module.build.errorFile}:${module.build.errorLine}` : module.build.errorFile"
                :aria-label="t('pages.site.modules.openAt', { file: module.build.errorFile, line: module.build.errorLine ?? 1 })"
                :disabled="!editor"
                @click="open(module, group.own, module.build.errorFile, module.build.errorLine)"
              />
            </p>
            <details v-if="module.build.said.length" class="min-w-0">
              <summary class="cursor-pointer">
                {{ t('pages.site.modules.said') }}
              </summary>
              <pre class="mt-1 max-h-64 overflow-auto rounded-sm border border-default p-2 font-mono text-label whitespace-pre-wrap break-all text-default">{{ module.build.said.join('\n') }}</pre>
            </details>
          </div>
        </li>
      </ul>
      <p v-else class="text-ui text-muted">
        {{ group.own ? t('pages.site.modules.noneOwn') : t('pages.site.modules.noneLinked') }}
      </p>
    </section>
  </div>
</template>
