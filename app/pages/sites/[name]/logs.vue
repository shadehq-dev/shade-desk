<script setup lang="ts">
import type { Site } from '~/bindings'

// A site's logs: each process's (and setup's and the tests'), followed live, filtered by a level and a text, paused to
// read, copied; error and warning lines stand out, and an error line of the API or admin links to the admin's errors.
const props = defineProps<{ site: Site }>()
const names = ref<string[]>([])
const route = useRoute()
const toast = useToast()
// The log asked for (a failed site's "Show the log"), else the first there is.
const chosen = ref(typeof route.query.process === 'string' ? route.query.process : '')
const text = ref('')
type Level = 'all' | 'warn' | 'error'
const level = ref<Level>('all')
const levels = computed(() => [
  { label: t('pages.site.logs.levelAll'), value: 'all' },
  { label: t('pages.site.logs.levelWarn'), value: 'warn' },
  { label: t('pages.site.logs.levelError'), value: 'error' }
])

// The logs there are now, again when the site's state changes (its first start makes them).
async function loadNames(): Promise<void> {
  names.value = await desk.logs(props.site.name).catch(() => [])
  if (!chosen.value || !names.value.includes(chosen.value)) chosen.value = names.value[0] ?? ''
}
watch(() => [props.site.name, props.site.state], loadNames, { immediate: true })

const { lines, ended, problem } = useLog(() => props.site.name, () => chosen.value || null)

// Paused, the view keeps the lines it had; the new ones are counted and shown on resuming.
const paused = ref(false)
const frozen = shallowRef<string[]>([])
watch(paused, (now) => { if (now) frozen.value = lines.value })
watch(chosen, () => { paused.value = false })
const source = computed(() => paused.value ? frozen.value : lines.value)
const waiting = computed(() => paused.value ? Math.max(0, lines.value.length - frozen.value.length) : 0)

/**
 * A line's level: a JSON line's own `level` (pino's numbers or a name), else what its words say. Only error and warn
 * matter here.
 */
function lineLevel(line: string): 'error' | 'warn' | null {
  if (line.startsWith('{')) {
    try {
      const value: unknown = (JSON.parse(line) as Record<string, unknown>).level
      if (typeof value === 'number') return value >= 50 ? 'error' : value >= 40 ? 'warn' : null
      if (typeof value === 'string') {
        const name = value.toLowerCase()
        return ['error', 'fatal'].includes(name) ? 'error' : ['warn', 'warning'].includes(name) ? 'warn' : null
      }
    } catch {
      // Not JSON after all: read as text below.
    }
  }
  if (/\b(error|fatal|exception|failed|panic)\b/i.test(line)) return 'error'
  if (/\bwarn(ing)?\b/i.test(line)) return 'warn'
  return null
}

// Terminal colour codes (the admin's dev server writes them) are noise in a log view.
const ANSI = /\x1b\[[0-9;]*m/g
const clean = (line: string): string => line.replace(ANSI, '')
// One long line (a start command, a JSON blob) should not stretch the whole view: clamp it unless asked for.
const LONG = 400
const full = ref(false)
const clamp = (line: string): string => (!full.value && line.length > LONG ? `${line.slice(0, LONG)}…` : line)

const shown = computed(() => {
  const wanted = text.value.trim().toLowerCase()
  return source.value.map(clean).filter((line) => {
    if (wanted && !line.toLowerCase().includes(wanted)) return false
    if (level.value === 'all') return true
    const found = lineLevel(line)
    return found === 'error' || (level.value === 'warn' && found === 'warn')
  })
})

// A JSON log line (pino's) read into its parts, so it shows as time · level · message instead of a raw blob; other
// lines stay as they are.
const LEVELS: Record<number, string> = { 10: 'TRACE', 20: 'DEBUG', 30: 'INFO', 40: 'WARN', 50: 'ERROR', 60: 'FATAL' }
interface Parts { time: string, level: string, msg: string, rest: string }
function parse(line: string): Parts | null {
  if (!line.startsWith('{')) return null
  try {
    const value = JSON.parse(line) as Record<string, unknown>
    if (typeof value !== 'object' || value === null) return null
    const { time, level, msg, ...rest } = value
    const when = typeof time === 'number' || typeof time === 'string' ? new Date(time) : null
    const restText = Object.entries(rest).map(([key, one]) => `${key}=${typeof one === 'object' ? JSON.stringify(one) : String(one)}`).join(' ')
    return {
      time: when && !isNaN(when.getTime()) ? when.toLocaleTimeString() : '',
      level: typeof level === 'number' ? LEVELS[level] ?? String(level) : String(level ?? '').toUpperCase(),
      msg: typeof msg === 'string' ? msg : '',
      rest: restText
    }
  } catch {
    return null
  }
}
const parsed = computed(() => shown.value.map(line => ({ raw: line, parts: parse(line) })))
const levelTone = (level: string): string => level === 'ERROR' || level === 'FATAL' ? 'text-error' : level === 'WARN' ? 'text-warning' : 'text-dimmed'
const filtered = computed(() => !!text.value.trim() || level.value !== 'all')
// The admin's errors page records what the API and admin report; the other logs' errors are not there.
const linksErrors = computed(() => chosen.value === 'api' || chosen.value === 'admin')
const tabs = computed(() => names.value.map(name => ({ label: name, value: name })))

/** How a line stands out: an error, a warning, or neither. */
function tone(line: string): string {
  const found = lineLevel(line)
  return found === 'error' ? 'text-error' : found === 'warn' ? 'text-warning' : ''
}

async function openErrors(): Promise<void> {
  try {
    await desk.openErrors(props.site.name)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.logs.errorsFailed'), description: failure(error) })
  }
}

async function copy(): Promise<void> {
  try {
    await navigator.clipboard.writeText(shown.value.join('\n'))
    toast.add({ color: 'success', icon: 'i-lucide-clipboard-check', title: t('pages.site.logs.copied', { count: shown.value.length }) })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.logs.copyFailed'), description: failure(error) })
  }
}

// Kept at the end as lines come in, unless you scrolled up to read.
const view = useTemplateRef<HTMLDivElement>('view')
let atEnd = true
function scrolled(): void {
  const element = view.value
  if (element) atEnd = element.scrollHeight - element.scrollTop - element.clientHeight < 24
}
watch(shown, async () => {
  if (!atEnd) return
  await nextTick()
  if (view.value) view.value.scrollTop = view.value.scrollHeight
})
function toEnd(): void {
  atEnd = true
  if (view.value) view.value.scrollTop = view.value.scrollHeight
}
</script>

<template>
  <div class="flex h-full flex-col gap-3 p-4">
    <UEmpty v-if="!names.length" icon="i-lucide-scroll-text" :title="t('pages.site.logs.none')" />
    <template v-else>
      <div class="flex flex-wrap items-center gap-2">
        <UTabs v-model="chosen" :items="tabs" :content="false" size="sm" :aria-label="t('pages.site.logs.which')" />
        <div class="ms-auto flex flex-wrap items-center gap-2">
          <USelect v-model="level" :items="levels" size="sm" :aria-label="t('pages.site.logs.level')" class="w-44" />
          <UInput v-model="text" icon="i-lucide-search" size="sm" :placeholder="t('pages.site.logs.search')" :aria-label="t('pages.site.logs.search')" class="w-48" />
          <UButton
            size="sm"
            color="neutral"
            variant="outline"
            :icon="paused ? 'i-lucide-play' : 'i-lucide-pause'"
            :label="paused ? t('pages.site.logs.resume') : t('pages.site.logs.pause')"
            :aria-pressed="paused"
            @click="paused = !paused"
          />
          <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-align-justify" :label="full ? t('pages.site.logs.clampLines') : t('pages.site.logs.fullLines')" :aria-pressed="full" @click="full = !full" />
          <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-copy" :label="t('pages.site.logs.copy')" :disabled="!shown.length" @click="copy" />
        </div>
      </div>
      <UAlert v-if="problem" color="error" variant="subtle" icon="i-lucide-circle-exclamation-point" :title="problem" />
      <p class="text-label text-muted" aria-live="polite">
        {{ filtered ? t('pages.site.logs.matching', { count: shown.length, total: source.length }) : t('pages.site.logs.shown', { count: source.length }) }}
        <span v-if="paused"> · {{ t('pages.site.logs.waiting', { count: waiting }) }}</span>
        <span v-if="ended"> · {{ t('pages.site.logs.ended') }}</span>
      </p>
      <div class="relative min-h-0 flex-1">
        <div
          ref="view"
          tabindex="0"
          role="log"
          aria-live="off"
          :aria-label="t('pages.site.logs.label', { process: chosen, site: site.name })"
          class="h-full overflow-auto rounded-md border border-default bg-muted p-3 font-mono text-xs/5 break-all whitespace-pre-wrap text-default"
          @scroll="scrolled"
        >
        <template v-if="parsed.length">
          <div v-for="(item, index) in parsed" :key="index" :class="tone(item.raw)">
            <template v-if="item.parts">
              <span v-if="item.parts.time" class="text-dimmed">{{ item.parts.time }} </span>
              <span v-if="item.parts.level" class="font-semibold" :class="levelTone(item.parts.level)">{{ item.parts.level }} </span>
              <span>{{ clamp(item.parts.msg) }}</span>
              <span v-if="item.parts.rest" class="text-dimmed"> {{ clamp(item.parts.rest) }}</span>
            </template>
            <template v-else>{{ clamp(item.raw) }}</template>
            <UButton
              v-if="linksErrors && site.state === 'running' && lineLevel(item.raw) === 'error'"
              size="xs"
              color="error"
              variant="link"
              class="p-0 align-baseline font-sans"
              :label="t('pages.site.logs.toErrors')"
              :aria-label="t('pages.site.logs.toErrorsLabel', { site: site.name })"
              @click="openErrors"
            />
          </div>
        </template>
        <p v-else class="text-muted">
          {{ text.trim() ? t('pages.site.logs.noMatch', { text: text.trim() }) : level !== 'all' ? t('pages.site.logs.noLevel') : t('pages.site.logs.empty') }}
        </p>
        </div>
        <UButton
          v-if="!atEnd && shown.length"
          size="sm"
          color="neutral"
          variant="solid"
          icon="i-lucide-arrow-down"
          :label="t('pages.site.logs.latest')"
          class="absolute bottom-3 end-3 shadow-lg"
          @click="toEnd"
        />
      </div>
    </template>
  </div>
</template>
