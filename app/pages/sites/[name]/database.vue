<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import type { Site, Table } from '~/bindings'

// A site's database: one read-only query at a time (the daemon's query_db, as the site's read role), its answer as a
// table.
const props = defineProps<{ site: Site }>()
const sql = ref('')
const running = ref(false)
const answer = shallowRef<Table | null>(null)
const problem = ref<string | null>(null)

async function run(): Promise<void> {
  if (running.value || !sql.value.trim()) return
  running.value = true
  problem.value = null
  try {
    answer.value = await desk.query(props.site.name, sql.value)
  } catch (error) {
    answer.value = null
    problem.value = failure(error)
  } finally {
    running.value = false
  }
}

// Each column by its place, since a query may name two the same.
const columns = computed<TableColumn<Record<string, string>>[]>(() => (answer.value?.columns ?? []).map((name, at) => ({ accessorKey: `c${at}`, header: name })))
const rows = computed(() => (answer.value?.rows ?? []).map(row => Object.fromEntries(row.map((value, at) => [`c${at}`, value]))))
</script>

<template>
  <div class="grid grid-cols-1 gap-3 p-4">
    <form class="grid grid-cols-1 gap-2" @submit.prevent="run">
      <UFormField :label="t('pages.site.database.query')" :help="t('pages.site.database.runHint')">
        <UTextarea
          v-model="sql"
          :rows="4"
          autoresize
          class="w-full"
          :placeholder="t('pages.site.database.placeholder')"
          :ui="{ base: 'font-mono text-xs' }"
          spellcheck="false"
          @keydown.ctrl.enter.prevent="run"
          @keydown.meta.enter.prevent="run"
        />
      </UFormField>
      <div>
        <UButton type="submit" icon="i-lucide-play" :label="t('pages.site.database.run')" :loading="running" :disabled="!sql.trim()" />
      </div>
    </form>
    <UAlert v-if="problem" color="error" variant="subtle" icon="i-lucide-circle-alert" :title="t('pages.site.database.failed')">
      <template #description>
        <p class="font-mono text-xs whitespace-pre-wrap">
          {{ problem }}
        </p>
      </template>
    </UAlert>
    <section v-if="answer" class="grid grid-cols-1 gap-2" :aria-label="t('pages.site.database.result')">
      <p class="text-label text-muted" aria-live="polite">
        {{ t('pages.site.database.rows', { count: answer.rows.length }) }}
        <span v-if="answer.note"> · {{ answer.note }}</span>
      </p>
      <UTable
        v-if="answer.columns.length"
        :data="rows"
        :columns="columns"
        :empty="t('pages.site.database.nothing')"
        class="max-h-[60vh] rounded-md border border-default"
        :ui="{ td: 'font-mono text-xs whitespace-pre-wrap align-top', th: 'font-mono text-xs' }"
        sticky
      />
      <p v-else class="text-ui text-muted">
        {{ t('pages.site.database.nothing') }}
      </p>
    </section>
  </div>
</template>
