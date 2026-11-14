<script setup lang="ts">
import type { Site } from '~/bindings'

// A site's logs: each process's (and setup's and the tests'), followed live, filtered by a text.
const props = defineProps<{ site: Site }>()
const names = ref<string[]>([])
const chosen = ref('')
const text = ref('')

// The logs there are now, again when the site's state changes (its first start makes them).
async function loadNames(): Promise<void> {
  names.value = await desk.logs(props.site.name).catch(() => [])
  if (!chosen.value || !names.value.includes(chosen.value)) chosen.value = names.value[0] ?? ''
}
watch(() => [props.site.name, props.site.state], loadNames, { immediate: true })

const { lines, ended, problem } = useLog(() => props.site.name, () => chosen.value || null)
const shown = computed(() => {
  const wanted = text.value.trim().toLowerCase()
  return wanted ? lines.value.filter(line => line.toLowerCase().includes(wanted)) : lines.value
})
const tabs = computed(() => names.value.map(name => ({ label: name, value: name })))

// Kept at the end as lines come in, unless you scrolled up to read.
const view = useTemplateRef<HTMLPreElement>('view')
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
      <div class="flex flex-wrap items-center gap-3">
        <UTabs v-model="chosen" :items="tabs" :content="false" size="sm" :aria-label="t('pages.site.logs.which')" />
        <UInput v-model="text" icon="i-lucide-search" :placeholder="t('pages.site.logs.search')" :aria-label="t('pages.site.logs.search')" class="ms-auto w-56" />
      </div>
      <UAlert v-if="problem" color="error" variant="subtle" icon="i-lucide-circle-alert" :title="problem" />
      <p class="text-label text-muted" aria-live="polite">
        {{ text.trim() ? t('pages.site.logs.matching', { count: shown.length, total: lines.length }) : t('pages.site.logs.shown', { count: lines.length }) }}
        <span v-if="ended"> · {{ t('pages.site.logs.ended') }}</span>
      </p>
      <pre
        ref="view"
        tabindex="0"
        :aria-label="t('pages.site.logs.label', { process: chosen, site: site.name })"
        class="min-h-0 flex-1 overflow-auto rounded-md border border-default bg-muted p-3 font-mono text-xs/5 whitespace-pre-wrap break-all text-default"
        @scroll="scrolled"
      >{{ shown.length ? shown.join('\n') : text.trim() ? t('pages.site.logs.noMatch', { text: text.trim() }) : t('pages.site.logs.empty') }}</pre>
    </template>
  </div>
</template>
