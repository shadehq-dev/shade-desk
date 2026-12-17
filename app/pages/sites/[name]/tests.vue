<script setup lang="ts">
import type { Site, TestRun, Tests } from '~/bindings'

// SHADE's tests on a site: unit or browser, every test, only what the checkout's changes reach or the files chosen;
// the run's output follows below as the logs do; its last runs are listed with how they ended. Beside it, who holds
// SHADE's test lock and which test slots this machine's checkouts hold. One run at a time per site.
const props = defineProps<{ site: Site }>()
const toast = useToast()

const suite = ref<'unit' | 'browser'>('unit')
const scope = ref<'affected' | 'all' | 'files'>('affected')
const files = ref<string[]>([])
const tests = ref<Tests | null>(null)
const starting = ref(false)
const stopping = ref(false)
const running = computed(() => !!tests.value?.running)

const suites = computed(() => [
  { label: t('pages.site.tests.unit'), value: 'unit', description: t('pages.site.tests.unitHint') },
  { label: t('pages.site.tests.browser'), value: 'browser', description: t('pages.site.tests.browserHint') }
])
const scopes = computed(() => [
  { label: t('pages.site.tests.affected'), value: 'affected' },
  { label: t('pages.site.tests.all'), value: 'all' },
  { label: t('pages.site.tests.files'), value: 'files' }
])

// The tests log, followed again from empty for each run.
const following = ref<string | null>('tests')
const { lines } = useLog(() => props.site.name, () => following.value)

async function load(): Promise<void> {
  try {
    tests.value = await desk.tests(props.site.name)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.tests.failed'), description: failure(error) })
  }
}
// The lock, the slots and a run's end change outside the window: looked at again every few seconds.
let timer: ReturnType<typeof setInterval> | undefined
onMounted(() => {
  void load()
  timer = setInterval(load, 3000)
})
onBeforeUnmount(() => clearInterval(timer))
watch(running, (now, before) => {
  if (before && !now) {
    const last = tests.value?.runs[0]
    if (last?.passed) toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.tests.passedToast', { site: props.site.name }) })
    else toast.add({ color: 'error', icon: 'i-lucide-circle-x', title: t('pages.site.tests.failedToast', { site: props.site.name }) })
  }
})

async function start(): Promise<void> {
  starting.value = true
  try {
    following.value = null
    await desk.startTests(props.site.name, suite.value, scope.value === 'files' ? files.value : [], scope.value === 'affected')
    await nextTick()
    following.value = 'tests'
    await load()
  } catch (error) {
    following.value = 'tests'
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.tests.failed'), description: failure(error) })
  } finally {
    starting.value = false
  }
}

async function stop(): Promise<void> {
  stopping.value = true
  try {
    await desk.stopTests(props.site.name)
    await load()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.tests.stopFailed'), description: failure(error) })
  } finally {
    stopping.value = false
  }
}

async function openReport(): Promise<void> {
  try {
    await desk.openReport(props.site.name)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.tests.failed'), description: failure(error) })
  }
}

/** A number of seconds as people say it. */
function duration(seconds: number | null): string {
  const whole = Math.round(seconds ?? 0)
  if (whole < 60) return t('pages.site.tests.seconds', { s: whole })
  if (whole < 3600) return t('pages.site.tests.minutes', { m: Math.floor(whole / 60), s: whole % 60 })
  return t('pages.site.tests.hours', { h: Math.floor(whole / 3600), m: Math.floor((whole % 3600) / 60) })
}
function what(run: TestRun): string {
  const suiteName = run.suite === 'browser' ? t('pages.site.tests.browser') : t('pages.site.tests.unit')
  if (run.affected) return t('pages.site.tests.whatAffected', { suite: suiteName })
  if (run.files.length) return t('pages.site.tests.whatFiles', { suite: suiteName, files: run.files.join(', ') })
  return t('pages.site.tests.whatAll', { suite: suiteName })
}
function ending(run: TestRun): { label: string, color: 'success' | 'error' | 'info' | 'neutral' } {
  if (run.id === tests.value?.running) return { label: t('pages.site.tests.running'), color: 'info' }
  if (run.passed === true) return { label: t('pages.site.tests.passed'), color: 'success' }
  if (run.passed === false) return { label: t('pages.site.tests.failedRun'), color: 'error' }
  return { label: t('pages.site.tests.unfinished'), color: 'neutral' }
}

// Kept at the end as lines come in, unless you scrolled up to read.
const view = useTemplateRef<HTMLDivElement>('view')
let atEnd = true
function scrolled(): void {
  const element = view.value
  if (element) atEnd = element.scrollHeight - element.scrollTop - element.clientHeight < 24
}
watch(lines, async () => {
  if (!atEnd) return
  await nextTick()
  if (view.value) view.value.scrollTop = view.value.scrollHeight
})
</script>

<template>
  <div class="grid grid-cols-1 gap-6 p-4">
    <form class="grid grid-cols-1 gap-3" aria-labelledby="tests-run" @submit.prevent="start">
      <h2 id="tests-run" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.tests.run') }}
      </h2>
      <URadioGroup v-model="suite" :items="suites" orientation="horizontal" :legend="t('pages.site.tests.suite')" />
      <URadioGroup v-model="scope" :items="scopes" orientation="horizontal" :legend="t('pages.site.tests.which')" />
      <UFormField v-if="scope === 'files'" :label="t('pages.site.tests.filesLabel')" :help="t('pages.site.tests.filesHint')" required>
        <UInputTags v-model="files" class="w-full" :placeholder="suite === 'browser' ? 'tests/tokens.spec.ts' : 'apps/api/test/console/doctor.test.ts'" />
      </UFormField>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          type="submit"
          size="sm"
          icon="i-lucide-play"
          :label="t('pages.site.tests.start')"
          :loading="starting || running"
          :disabled="running || starting || (scope === 'files' && !files.length)"
        />
        <UButton
          v-if="running"
          size="sm"
          color="error"
          variant="outline"
          icon="i-lucide-square"
          :label="t('pages.site.tests.stop')"
          :loading="stopping"
          :disabled="stopping"
          @click="stop"
        />
        <UButton
          v-if="tests?.report"
          size="sm"
          color="neutral"
          variant="outline"
          icon="i-lucide-external-link"
          :label="t('pages.site.tests.openReport')"
          @click="openReport"
        />
        <span v-if="running" class="text-ui text-muted">{{ t('pages.site.tests.runningHint') }}</span>
      </div>
    </form>

    <section class="grid grid-cols-1 gap-2" aria-labelledby="tests-output">
      <h2 id="tests-output" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.tests.output') }}
      </h2>
      <div
        ref="view"
        tabindex="0"
        role="log"
        aria-live="off"
        :aria-label="t('pages.site.tests.outputLabel', { site: site.name })"
        class="h-64 overflow-auto rounded-md border border-default bg-muted p-3 font-mono text-xs/5 break-all whitespace-pre-wrap text-default"
        @scroll="scrolled"
      >
        <template v-if="lines.length">
          <div v-for="(line, index) in lines" :key="index">
            {{ line }}
          </div>
        </template>
        <p v-else class="text-muted">
          {{ t('pages.site.tests.noOutput') }}
        </p>
      </div>
    </section>

    <div class="grid grid-cols-1 gap-6 md:grid-cols-2">
      <section class="grid content-start grid-cols-1 gap-2" aria-labelledby="tests-last">
        <h2 id="tests-last" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.tests.last') }}
        </h2>
        <p v-if="!tests?.runs.length" class="text-ui text-muted">
          {{ t('pages.site.tests.none') }}
        </p>
        <ul v-else class="divide-y divide-default rounded-md border border-default">
          <li v-for="run in tests.runs" :key="run.id" class="grid gap-1 px-3 py-2">
            <div class="flex flex-wrap items-center gap-2">
              <UBadge :color="ending(run).color" variant="subtle" :label="ending(run).label" />
              <span class="min-w-0 break-words text-ui text-highlighted">{{ what(run) }}</span>
            </div>
            <p class="text-label text-muted">
              <time :datetime="run.started">{{ new Date(run.started).toLocaleString() }}</time>
              <span v-if="run.seconds !== null"> · {{ duration(run.seconds) }}</span>
            </p>
            <p v-if="run.message" class="text-label text-error">
              {{ run.message }}
            </p>
          </li>
        </ul>
      </section>

      <section class="grid content-start grid-cols-1 gap-2" aria-labelledby="tests-machine">
        <h2 id="tests-machine" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.tests.machine') }}
        </h2>
        <p class="text-ui text-muted">
          {{ t('pages.site.tests.machineHint') }}
        </p>
        <div class="grid min-w-0 grid-cols-1 gap-1 rounded-md border border-default px-3 py-2 text-ui">
          <p class="font-semibold text-highlighted">
            {{ t('pages.site.tests.lock') }}
          </p>
          <p v-if="tests?.holder" class="break-words">
            {{ t('pages.site.tests.heldBy', { command: tests.holder.command, time: duration(tests.holder.seconds) }) }}
            <span class="block font-mono text-label break-all text-muted">{{ tests.holder.checkout }}</span>
          </p>
          <p v-else class="text-muted">
            {{ t('pages.site.tests.lockFree') }}
          </p>
        </div>
        <div class="grid min-w-0 grid-cols-1 gap-1 rounded-md border border-default px-3 py-2 text-ui">
          <p class="font-semibold text-highlighted">
            {{ t('pages.site.tests.slots') }}
          </p>
          <ul v-if="tests?.slots.length" class="grid gap-1">
            <li v-for="slot in tests.slots" :key="slot.slot" class="break-words">
              {{ t('pages.site.tests.slot', { slot: slot.slot, time: duration(slot.seconds) }) }}
              <span class="block font-mono text-label break-all text-muted">{{ slot.checkout }}</span>
            </li>
          </ul>
          <p v-else class="text-muted">
            {{ t('pages.site.tests.noSlots') }}
          </p>
        </div>
      </section>
    </div>
  </div>
</template>
