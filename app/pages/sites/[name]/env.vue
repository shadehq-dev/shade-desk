<script setup lang="ts">
import type { EnvProblem, EnvVariable, Site, SiteEnv } from '~/bindings'

// A site's .env as a form: SHADE's variables with their descriptions, then the file's others. A secret's value is never
// loaded with the list: Show asks for it and hides it again after a few seconds. Changes are checked by SHADE before
// they are saved (Save anyway past its problems), a copy of the old file is kept, and a running site is offered a
// restart. Desk's own block is shown read only, its password masked until Show asks for it (then hidden again
// after a few seconds, like any secret's).
const adminPassword = ref<string | null>(null)
let adminTimer: ReturnType<typeof setTimeout> | undefined
async function showAdmin(): Promise<void> {
  if (adminPassword.value !== null) {
    adminPassword.value = null
    clearTimeout(adminTimer)
    return
  }
  try {
    adminPassword.value = await desk.adminPassword(props.site.name)
    clearTimeout(adminTimer)
    adminTimer = setTimeout(() => { adminPassword.value = null }, SHOWN_FOR)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.env.passwordFailed'), description: failure(error) })
  }
}
async function copyAdmin(): Promise<void> {
  try {
    const password = adminPassword.value ?? await desk.adminPassword(props.site.name)
    await navigator.clipboard.writeText(password)
    toast.add({ color: 'success', icon: 'i-lucide-clipboard-check', title: t('pages.site.env.passwordCopied') })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.env.copyFailed'), description: failure(error) })
  }
}
// The block as shown: the password's masked line opened while it is shown.
const blockShown = computed(() => (env.value?.block ?? []).map(line => adminPassword.value !== null && line.includes('••••••••') ? line.replace('••••••••', adminPassword.value) : line))
const props = defineProps<{ site: Site }>()
const toast = useToast()
const dialog = useDialog()
const { run } = useSiteActions()

const SHOWN_FOR = 8000
const env = ref<SiteEnv | null>(null)
const failed = ref<string | null>(null)
const busy = ref(false)
const filter = ref('')
// What the developer changed and has not saved: new values, and variables taken out.
const edits = ref<Record<string, string>>({})
const removed = ref<string[]>([])
// Problems SHADE found with the last save tried, which was not written.
const refused = ref<EnvProblem[] | null>(null)
const shown = ref<Record<string, string>>({})
const timers = new Map<string, ReturnType<typeof setTimeout>>()

const changed = computed(() => Object.keys(edits.value).length + removed.value.length > 0)
const problems = computed(() => refused.value ?? env.value?.problems ?? [])
const problemOf = (name: string) => problems.value.filter(problem => problem.name === name).map(problem => problem.message).join(' ')
const fileProblems = computed(() => problems.value.filter(problem => !problem.name))
// A name that says it holds a secret, as SHADE's API decides it for its own (and the daemon for a variable SHADE does
// not list): what is added by hand is masked as a listed one is.
const SECRET_NAME = /SECRET|KEY|TOKEN|PASSWORD|DSN|HEADERS|DATABASE_URL$|REDIS_URL$/
const matches = (variable: EnvVariable) => {
  const text = filter.value.trim().toLowerCase()
  return !text || variable.name.toLowerCase().includes(text) || (variable.description ?? '').toLowerCase().includes(text)
}
const shades = computed(() => (env.value?.variables ?? []).filter(variable => variable.description !== null && matches(variable)))
const others = computed(() => [
  ...(env.value?.variables ?? []).filter(variable => variable.description === null),
  ...Object.keys(edits.value)
    .filter(name => !env.value?.variables.some(variable => variable.name === name))
    .map(name => ({ name, description: null, secret: SECRET_NAME.test(name), required: false, set: false, value: null, multiline: false, desk: false }))
].filter(matches))

async function load(): Promise<void> {
  failed.value = null
  try {
    env.value = await desk.siteEnv(props.site.name)
  } catch (error) {
    failed.value = failure(error)
  }
}
function hideAll(): void {
  timers.forEach(timer => clearTimeout(timer))
  timers.clear()
  shown.value = {}
}
watch(() => props.site.name, () => {
  discard()
  hideAll()
  env.value = null
  void load()
}, { immediate: true })
onBeforeUnmount(hideAll)

function discard(): void {
  edits.value = {}
  removed.value = []
  refused.value = null
}

/** The value the form shows: the edit, else the file's (none for a secret). */
function valueOf(variable: EnvVariable): string {
  return edits.value[variable.name] ?? (removed.value.includes(variable.name) ? '' : variable.value ?? '')
}
function edit(variable: EnvVariable, value: string): void {
  // A field reports its own value as it mounts (a password field does): that is no change.
  if (value === valueOf(variable)) return
  refused.value = null
  removed.value = removed.value.filter(name => name !== variable.name)
  if (!variable.secret && variable.set && value === variable.value) {
    const { [variable.name]: _, ...rest } = edits.value
    edits.value = rest
  } else {
    edits.value = { ...edits.value, [variable.name]: value }
  }
}
function takeOut(variable: EnvVariable): void {
  refused.value = null
  const { [variable.name]: _, ...rest } = edits.value
  edits.value = rest
  if (variable.set) removed.value = [...removed.value, variable.name]
}
const isSet = (variable: EnvVariable) => !removed.value.includes(variable.name) && (variable.set || variable.name in edits.value)

async function show(variable: EnvVariable): Promise<void> {
  try {
    shown.value = { ...shown.value, [variable.name]: await desk.envValue(props.site.name, variable.name) }
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.env.showFailed', { name: variable.name }), description: failure(error) })
    return
  }
  clearTimeout(timers.get(variable.name))
  timers.set(variable.name, setTimeout(() => hide(variable.name), SHOWN_FOR))
}
function hide(name: string): void {
  const { [name]: _, ...rest } = shown.value
  shown.value = rest
  clearTimeout(timers.get(name))
  timers.delete(name)
}

const adding = reactive({ name: '', value: '' })
const NAME = /^[A-Za-z_][A-Za-z0-9_]*$/
const addProblem = computed(() => {
  const name = adding.name.trim()
  if (!name) return null
  if (!NAME.test(name)) return t('pages.site.env.badName')
  if (env.value?.variables.some(variable => variable.name === name && variable.set) || name in edits.value) return t('pages.site.env.taken', { name })
  return null
})
function add(): void {
  const name = adding.name.trim()
  if (!name || addProblem.value) return
  refused.value = null
  removed.value = removed.value.filter(each => each !== name)
  edits.value = { ...edits.value, [name]: adding.value }
  adding.name = ''
  adding.value = ''
}

async function save(force = false): Promise<void> {
  busy.value = true
  try {
    const saved = await desk.saveEnv(props.site.name, edits.value, removed.value, force)
    if (!saved.saved) {
      refused.value = saved.problems
      toast.add({ color: 'warning', icon: 'i-lucide-triangle-exclamation-point', title: t('pages.site.env.refused') })
      return
    }
    discard()
    await load()
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.env.saved'), description: saved.backup ? t('pages.site.env.backup', { path: saved.backup }) : undefined })
    if (props.site.state === 'running') {
      const yes = await dialog.confirm({
        title: t('pages.site.env.restartTitle', { site: props.site.name }),
        description: t('pages.site.env.restartDescription'),
        confirm: t('pages.site.env.restart')
      })
      if (yes) await run(props.site.name, 'restart')
    }
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.env.saveFailed'), description: failure(error) })
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4 p-4">
    <div class="flex flex-wrap items-center gap-2">
      <code class="min-w-0 truncate font-mono text-label text-muted" :title="env?.path">{{ env?.path }}</code>
      <div class="ms-auto flex flex-wrap gap-2">
        <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-refresh-cw" :label="t('pages.site.env.reload')" :disabled="busy || changed" @click="load" />
        <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-undo-2" :label="t('pages.site.env.discard')" :disabled="busy || !changed" @click="discard" />
        <UButton size="sm" icon="i-lucide-save" :label="t('pages.site.env.save')" :loading="busy" :disabled="busy || !changed" @click="save()" />
      </div>
    </div>

    <p v-if="failed" class="text-ui text-error">
      {{ failed }}
    </p>
    <p v-else-if="!env" class="text-ui text-muted">
      {{ t('pages.site.env.loading') }}
    </p>

    <template v-else>
      <UAlert
        v-if="refused"
        color="warning"
        variant="subtle"
        icon="i-lucide-triangle-exclamation-point"
        :title="t('pages.site.env.refusedTitle')"
        :description="t('pages.site.env.refusedHint')"
        aria-live="polite"
      >
        <template #actions>
          <UButton size="sm" color="warning" :label="t('pages.site.env.saveAnyway')" :disabled="busy" @click="save(true)" />
        </template>
      </UAlert>
      <UAlert
        v-else-if="problems.length"
        color="warning"
        variant="subtle"
        icon="i-lucide-triangle-exclamation-point"
        :title="t('pages.site.env.problems', { count: problems.length })"
        :description="t('pages.site.env.problemsHint')"
      />
      <ul v-if="fileProblems.length" class="grid gap-1 text-ui text-error">
        <li v-for="problem in fileProblems" :key="problem.message">
          {{ problem.message }}
        </li>
      </ul>

      <UInput v-model="filter" icon="i-lucide-search" :placeholder="t('pages.site.env.filter')" :aria-label="t('pages.site.env.filter')" class="w-full sm:max-w-sm" />

      <section class="grid grid-cols-1 gap-2" aria-labelledby="env-shade">
        <h2 id="env-shade" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.env.shades') }}
        </h2>
        <p v-if="!shades.length" class="text-ui text-muted">
          {{ t('pages.site.env.none') }}
        </p>
        <div v-for="variable in shades" :key="variable.name" class="grid gap-1 rounded-md border border-default p-2 sm:grid-cols-[minmax(0,16rem)_minmax(0,1fr)] sm:gap-x-4" :class="{ 'border-warning': problemOf(variable.name) }">
          <div class="grid content-start gap-1">
            <div class="flex flex-wrap items-center gap-2">
              <label :for="`env-${variable.name}`" class="font-mono text-label font-semibold text-highlighted">{{ variable.name }}</label>
              <UBadge v-if="variable.required" size="sm" color="neutral" variant="subtle" :label="t('pages.site.env.required')" />
              <UBadge v-if="variable.secret" size="sm" color="warning" variant="subtle" icon="i-lucide-lock" :label="t('pages.site.env.secret')" />
              <UBadge v-if="variable.desk" size="sm" color="info" variant="subtle" :label="t('pages.site.env.desks')" />
              <UBadge v-if="variable.name in edits || removed.includes(variable.name)" size="sm" color="primary" variant="subtle" :label="t('pages.site.env.changed')" />
            </div>
            <p class="text-label text-muted">
              {{ variable.description || t('pages.site.env.noDescription') }}
            </p>
            <p v-if="variable.desk" class="text-label text-muted">
              {{ t('pages.site.env.desksHint') }}
            </p>
          </div>
          <div class="grid content-start gap-1">
            <EnvField
              :id="`env-${variable.name}`"
              :variable="variable"
              :value="valueOf(variable)"
              :is-set="isSet(variable)"
              :shown="shown[variable.name] ?? null"
              :edited="variable.name in edits"
              @edit="edit(variable, $event)"
              @show="show(variable)"
              @hide="hide(variable.name)"
              @take-out="takeOut(variable)"
            />
            <p v-if="problemOf(variable.name)" class="text-ui text-error">
              {{ problemOf(variable.name) }}
            </p>
          </div>
        </div>
      </section>

      <section class="grid grid-cols-1 gap-2" aria-labelledby="env-others">
        <h2 id="env-others" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.env.others') }}
        </h2>
        <p class="text-ui text-muted">
          {{ t('pages.site.env.othersHint') }}
        </p>
        <div v-for="variable in others" :key="variable.name" class="grid gap-1 rounded-md border border-default p-2">
          <div class="flex flex-wrap items-center gap-2">
            <label :for="`env-${variable.name}`" class="font-mono text-label font-semibold text-highlighted">{{ variable.name }}</label>
            <UBadge v-if="variable.secret" size="sm" color="warning" variant="subtle" icon="i-lucide-lock" :label="t('pages.site.env.secret')" />
            <UBadge v-if="variable.name in edits || removed.includes(variable.name)" size="sm" color="primary" variant="subtle" :label="t('pages.site.env.changed')" />
          </div>
          <EnvField
            :id="`env-${variable.name}`"
            :variable="variable"
            :value="valueOf(variable)"
            :is-set="isSet(variable)"
            :shown="shown[variable.name] ?? null"
            :edited="variable.name in edits"
            @edit="edit(variable, $event)"
            @show="show(variable)"
            @hide="hide(variable.name)"
            @take-out="takeOut(variable)"
          />
        </div>
        <form class="flex flex-wrap items-end gap-2" aria-labelledby="env-add" @submit.prevent="add">
          <h3 id="env-add" class="sr-only">
            {{ t('pages.site.env.add') }}
          </h3>
          <UFormField :label="t('pages.site.env.name')" :error="addProblem ?? undefined">
            <UInput v-model="adding.name" autocomplete="off" spellcheck="false" class="font-mono" />
          </UFormField>
          <UFormField :label="t('pages.site.env.value')">
            <UInput v-model="adding.value" :type="SECRET_NAME.test(adding.name.trim()) ? 'password' : 'text'" autocomplete="off" spellcheck="false" class="font-mono" />
          </UFormField>
          <UButton type="submit" size="sm" color="neutral" variant="outline" icon="i-lucide-plus" :label="t('pages.site.env.add')" :disabled="!adding.name.trim() || !!addProblem" />
        </form>
      </section>

      <section v-if="env.block.length" class="grid grid-cols-1 gap-2" aria-labelledby="env-block">
        <h2 id="env-block" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.env.block') }}
        </h2>
        <div class="flex flex-wrap items-center gap-2">
          <p class="min-w-0 flex-1 text-ui text-muted">
            {{ t('pages.site.env.blockHint') }}
          </p>
          <UButton size="sm" color="neutral" variant="outline" :icon="adminPassword !== null ? 'i-lucide-eye-off' : 'i-lucide-eye'" :label="adminPassword !== null ? t('pages.site.env.hidePassword') : t('pages.site.env.showPassword')" @click="showAdmin" />
          <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-clipboard" :label="t('pages.site.env.copyPassword')" @click="copyAdmin" />
        </div>
        <pre class="overflow-x-auto rounded-md border border-default bg-elevated p-3 font-mono text-label" aria-live="polite">{{ blockShown.join('\n') }}</pre>
      </section>
    </template>
  </div>
</template>
