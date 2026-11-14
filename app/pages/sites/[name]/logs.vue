<script setup lang="ts">
import type { Site } from '~/bindings'

// A site's logs: each process's (and setup's and the tests'), followed live, filtered by a text, paused to read,
// copied; error and warning lines stand out.
const props = defineProps<{ site: Site }>()
const names = ref<string[]>([])
const route = useRoute()
const toast = useToast()
// The log asked for (a failed site's "Show the log"), else the first there is.
const chosen = ref(typeof route.query.process === 'string' ? route.query.process : '')
const text = ref('')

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

const shown = computed(() => {
  const wanted = text.value.trim().toLowerCase()
  return wanted ? source.value.filter(line => line.toLowerCase().includes(wanted)) : source.value
})
const tabs = computed(() => names.value.map(name => ({ label: name, value: name })))

/** How a line stands out: an error, a warning, or neither. */
function tone(line: string): string {
  if (/\b(error|fatal|exception|failed|panic)\b/i.test(line)) return 'text-error'
  if (/\bwarn(ing)?\b/i.test(line)) return 'text-warning'
  return ''
}

async function copy(): Promise<void> {
  try {
    await navigator.clipboard.writeText(shown.value.join('\n'))
    toast.add({ color: 'success', icon: 'i-lucide-clipboard-check', title: t('pages.site.logs.copied', { count: shown.value.length }) })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.logs.copyFailed'), description: failure(error) })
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
</script>

<template>
  <div class="flex h-full flex-col gap-3 p-4">
    <UEmpty v-if="!names.length" icon="i-lucide-scroll-text" :title="t('pages.site.logs.none')" />
    <template v-else>
      <div class="flex flex-wrap items-center gap-2">
        <UTabs v-model="chosen" :items="tabs" :content="false" size="sm" :aria-label="t('pages.site.logs.which')" />
        <div class="ms-auto flex flex-wrap items-center gap-2">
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
          <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-copy" :label="t('pages.site.logs.copy')" :disabled="!shown.length" @click="copy" />
        </div>
      </div>
      <UAlert v-if="problem" color="error" variant="subtle" icon="i-lucide-circle-alert" :title="problem" />
      <p class="text-label text-muted" aria-live="polite">
        {{ text.trim() ? t('pages.site.logs.matching', { count: shown.length, total: source.length }) : t('pages.site.logs.shown', { count: source.length }) }}
        <span v-if="paused"> · {{ t('pages.site.logs.waiting', { count: waiting }) }}</span>
        <span v-if="ended"> · {{ t('pages.site.logs.ended') }}</span>
      </p>
      <div
        ref="view"
        tabindex="0"
        role="log"
        aria-live="off"
        :aria-label="t('pages.site.logs.label', { process: chosen, site: site.name })"
        class="min-h-0 flex-1 overflow-auto rounded-md border border-default bg-muted p-3 font-mono text-xs/5 break-all whitespace-pre-wrap text-default"
        @scroll="scrolled"
      >
        <template v-if="shown.length">
          <div v-for="(line, index) in shown" :key="index" :class="tone(line)">
            {{ line }}
          </div>
        </template>
        <p v-else class="text-muted">
          {{ text.trim() ? t('pages.site.logs.noMatch', { text: text.trim() }) : t('pages.site.logs.empty') }}
        </p>
      </div>
    </template>
  </div>
</template>
