<script setup lang="ts">
import type { ConsoleAnswer } from '~/bindings'

// What one of SHADE's console commands answered, readable: a doctor's checks as a list, any other object as its
// fields (a part with `ok` as a badge and its message); the raw JSON a click away. A token is never in here: the
// Console page takes it out and shows it once on its own.
const props = defineProps<{ answer: ConsoleAnswer }>()

type Json = string | number | boolean | null | Json[] | { [key: string]: Json }
const parsed = computed<Record<string, Json> | null>(() => {
  if (!props.answer.json) return null
  const value = JSON.parse(props.answer.json) as Json
  return value && typeof value === 'object' && !Array.isArray(value) ? value : null
})

interface Check { name: string, status: string, message: string }
const checks = computed<Check[] | null>(() => {
  const list = parsed.value?.checks
  return Array.isArray(list) ? list.filter((one): one is { [key: string]: Json } => !!one && typeof one === 'object' && !Array.isArray(one)).map(one => ({ name: String(one.name), status: String(one.status), message: String(one.message ?? '') })) : null
})

/** A field's value as a sentence: a part's message, a list's items, anything else as compact JSON. */
function shown(value: Json): string {
  if (value === null) return '-'
  if (Array.isArray(value)) return value.length ? value.map(item => typeof item === 'object' ? JSON.stringify(item) : String(item)).join(', ') : '-'
  if (typeof value === 'object') {
    if (typeof value.message === 'string') return value.message
    const { ok: _ok, ...rest } = value
    return Object.entries(rest).map(([key, item]) => `${key}: ${shown(item)}`).join('; ') || '-'
  }
  return String(value)
}
function okOf(value: Json): boolean | null {
  if (typeof value === 'boolean') return value
  return value && typeof value === 'object' && !Array.isArray(value) && typeof value.ok === 'boolean' ? value.ok : null
}
const fields = computed(() => Object.entries(parsed.value ?? {}).filter(([key]) => key !== 'checks'))

const STATUS_COLOURS: Record<string, 'success' | 'warning' | 'error'> = { ok: 'success', warning: 'warning', failed: 'error' }
</script>

<template>
  <div class="grid grid-cols-1 gap-3">
    <ul v-if="checks" class="divide-y divide-default rounded-md border border-default">
      <li v-for="check in checks" :key="check.name" class="flex flex-wrap items-baseline gap-x-3 gap-y-1 px-3 py-2">
        <UBadge :color="STATUS_COLOURS[check.status] ?? 'neutral'" variant="subtle" :label="t(`ConsoleResult.status.${check.status}`)" />
        <span class="font-mono text-label text-highlighted">{{ check.name }}</span>
        <span class="basis-full text-ui text-muted">{{ check.message }}</span>
      </li>
    </ul>
    <dl v-if="fields.length" class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 rounded-md border border-default px-3 py-2 text-ui">
      <template v-for="[key, value] in fields" :key="key">
        <dt class="font-mono text-label text-muted">
          {{ key }}
        </dt>
        <dd class="flex flex-wrap items-baseline gap-2 break-words">
          <UBadge v-if="okOf(value) !== null" :color="okOf(value) ? 'success' : 'error'" variant="subtle" :label="okOf(value) ? t('ConsoleResult.ok') : t('ConsoleResult.notOk')" />
          <span v-if="typeof value !== 'boolean'">{{ shown(value) }}</span>
        </dd>
      </template>
    </dl>
    <pre v-if="answer.said" class="max-h-64 overflow-auto rounded-md border border-default p-2 font-mono text-label whitespace-pre-wrap">{{ answer.said }}</pre>
    <details v-if="answer.json" class="text-ui">
      <summary class="cursor-pointer rounded-sm text-highlighted focus-visible:outline-2 focus-visible:outline-primary">
        {{ t('ConsoleResult.raw') }}
      </summary>
      <pre class="mt-1 max-h-80 overflow-auto rounded-md border border-default p-2 font-mono text-label">{{ JSON.stringify(parsed, null, 2) }}</pre>
    </details>
  </div>
</template>
