<script setup lang="ts">
import type { Check, Doctor } from '~/bindings'

// Settings: Desk's data folder, the editor a site's folder opens in, light or dark, Desk's version and its updates,
// and doctor's checks with what to do about each failed one.
definePageMeta({ title: 'pages.settings.title' })
const folder = ref('')
const { found, chosen, editor, name } = useEditor()
const colorMode = useColorMode()
const checks = shallowRef<Doctor | null>(null)
const checking = ref(false)
const toast = useToast()
const version = ref('')
const { available, looking, installing, look, install } = useUpdate()

onMounted(async () => {
  folder.value = await desk.dataFolder().catch(() => '')
  version.value = await desk.version().catch(() => '')
  await check()
})

async function check(): Promise<void> {
  checking.value = true
  try {
    checks.value = await desk.doctor()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.settings.checkFailed'), description: failure(error) })
  } finally {
    checking.value = false
  }
}

async function reveal(): Promise<void> {
  try {
    await desk.revealDataFolder()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.settings.revealFailed'), description: failure(error) })
  }
}

// Chooses another data folder: kept in the app's config, applied at the next start, which happens at once. What
// is in the old folder stays there.
async function choose(): Promise<void> {
  const picked = await pickFolder(t('pages.settings.chooseTitle'))
  if (!picked) return
  const yes = await useDialog().confirm({
    title: t('pages.settings.chooseTitle'),
    description: t('pages.settings.chooseDescription', { folder: picked }),
    confirm: t('pages.settings.chooseConfirm')
  })
  if (!yes) return
  try {
    await desk.setDataFolder(picked)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.settings.chooseFailed'), description: failure(error) })
  }
}

const editors = computed(() => (found.value ?? []).map(value => ({ label: name(value), value })))
const editorChoice = computed({ get: () => editor.value ?? undefined, set: (value) => { chosen.value = value ?? null } })
const modes = computed(() => [
  { label: t('pages.settings.system'), value: 'system' },
  { label: t('pages.settings.light'), value: 'light' },
  { label: t('pages.settings.dark'), value: 'dark' }
])
const groups = computed(() => checks.value ? [
  { id: 'tools', title: t('pages.settings.tools'), checks: checks.value.tools },
  { id: 'parts', title: t('pages.settings.parts'), checks: checks.value.parts }
] : [])
const label = (check: Check) => t(`pages.settings.check.${check.name}`)
// Passed, not started yet (expected while no site runs), or failed.
const icon = (check: Check) => check.notStarted ? 'i-lucide-circle-dashed' : check.ok ? 'i-lucide-circle-check' : 'i-lucide-circle-x'
</script>

<template>
  <div class="h-full overflow-auto">
    <div class="grid max-w-3xl grid-cols-1 gap-6 p-4">
    <section class="grid grid-cols-1 gap-2" aria-labelledby="data">
      <h2 id="data" class="text-sm font-semibold text-highlighted">
        {{ t('pages.settings.data') }}
      </h2>
      <p class="text-ui text-muted">
        {{ t('pages.settings.dataHint') }}
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <code class="min-w-0 flex-1 truncate rounded-md border border-default bg-muted px-2 py-1.5 font-mono text-xs" :title="folder">{{ folder }}</code>
        <UButton color="neutral" variant="outline" icon="i-lucide-folder-open" :label="t('pages.settings.reveal')" @click="reveal" />
        <UButton color="neutral" variant="outline" icon="i-lucide-folder-input" :label="t('pages.settings.choose')" @click="choose" />
      </div>
    </section>

    <section class="grid grid-cols-1 gap-2" aria-labelledby="editor">
      <h2 id="editor" class="text-sm font-semibold text-highlighted">
        {{ t('pages.settings.editor') }}
      </h2>
      <USelect v-if="editors.length" v-model="editorChoice" :items="editors" class="w-64" :aria-label="t('pages.settings.editor')" />
      <p v-else class="text-ui text-muted">
        {{ t('pages.settings.noEditor') }}
      </p>
    </section>

    <section class="grid grid-cols-1 gap-2" aria-labelledby="look">
      <h2 id="look" class="text-sm font-semibold text-highlighted">
        {{ t('pages.settings.look') }}
      </h2>
      <URadioGroup v-model="colorMode.preference" :items="modes" orientation="horizontal" :aria-label="t('pages.settings.look')" />
    </section>

    <section class="grid grid-cols-1 gap-2" aria-labelledby="updates">
      <h2 id="updates" class="text-sm font-semibold text-highlighted">
        {{ t('pages.settings.updates') }}
      </h2>
      <p class="text-ui text-muted">
        {{ t('pages.settings.version', { version }) }}
        {{ available ? t('pages.settings.updateOut', { version: available.version }) : t('pages.settings.updatesHint') }}
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <UButton v-if="available" icon="i-lucide-circle-arrow-up" :label="t('pages.settings.install')" :loading="installing" @click="install" />
        <UButton color="neutral" variant="outline" icon="i-lucide-refresh-cw" :label="t('pages.settings.lookForUpdates')" :loading="looking" :disabled="installing" @click="look(false)" />
      </div>
    </section>

    <section class="grid grid-cols-1 gap-3" aria-labelledby="checks">
      <div class="flex flex-wrap items-center gap-2">
        <h2 id="checks" class="text-sm font-semibold text-highlighted">
          {{ t('pages.settings.checks') }}
        </h2>
        <UButton class="ms-auto" color="neutral" variant="outline" icon="i-lucide-refresh-cw" :label="t('pages.settings.checkAgain')" :loading="checking" @click="check" />
      </div>
      <div v-for="group in groups" :key="group.id" class="grid grid-cols-1 gap-1">
        <h3 class="text-label font-medium text-muted">
          {{ group.title }}
        </h3>
        <ul class="divide-y divide-default rounded-md border border-default">
          <li v-for="item in group.checks" :key="item.name" class="flex gap-3 px-3 py-2">
            <UIcon :name="icon(item)" class="mt-0.5 size-4 shrink-0" :class="item.notStarted ? 'text-dimmed' : item.ok ? 'text-success' : 'text-error'" />
            <div class="min-w-0 flex-1">
              <p class="text-ui text-highlighted">
                {{ label(item) }}
                <span class="sr-only">{{ item.notStarted ? t('pages.settings.notStarted') : item.ok ? t('pages.settings.ok') : t('pages.settings.notOk') }}</span>
              </p>
              <!-- A failure says what to do first; what was found follows, smaller. -->
              <p v-if="item.fix" class="text-label text-default">
                {{ item.fix }}
              </p>
              <p class="break-words text-muted" :class="item.ok ? 'text-label' : 'text-[0.625rem]/4'">
                {{ item.detail }}
              </p>
            </div>
          </li>
        </ul>
      </div>
    </section>
    </div>
  </div>
</template>
