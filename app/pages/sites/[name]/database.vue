<script setup lang="ts">
import type { DropdownMenuItem, TableColumn } from '@nuxt/ui'
import type { Site, Table } from '~/bindings'

// A site's database: one read-only query at a time (the daemon's query_db, as the site's read role), its answer as a
// table to copy as CSV. A table picked from the list fills in a query of its readable columns; the last queries run
// on the site are kept to run again.
const props = defineProps<{ site: Site }>()
const sql = ref('')
const running = ref(false)
const answer = shallowRef<Table | null>(null)
const problem = ref<string | null>(null)
const toast = useToast()

const HISTORY = 10
const history = usePersisted<Record<string, string[]>>('queries', {}, value => !!value && typeof value === 'object' && !Array.isArray(value))
const recent = computed(() => history.value[props.site.name] ?? [])
function keep(query: string): void {
  const kept = [query, ...recent.value.filter(one => one !== query)].slice(0, HISTORY)
  history.value = { ...history.value, [props.site.name]: kept }
}

async function run(): Promise<void> {
  const query = sql.value.trim()
  if (running.value || !query) return
  running.value = true
  problem.value = null
  try {
    answer.value = await desk.query(props.site.name, query)
    keep(query)
  } catch (error) {
    answer.value = null
    problem.value = failure(error)
  } finally {
    running.value = false
  }
}

// The tables with the columns the read role may read (information_schema lists only those), each quoted.
const tables = ref<{ name: string, columns: string }[]>([])
const tablesProblem = ref<string | null>(null)
async function loadTables(): Promise<void> {
  tablesProblem.value = null
  try {
    const listed = await desk.query(props.site.name, `SELECT table_name, string_agg(format('%I', column_name), ', ' ORDER BY ordinal_position) FROM information_schema.columns WHERE table_schema = 'public' GROUP BY table_name ORDER BY table_name`)
    tables.value = listed.rows.map(row => ({ name: row[0] ?? '', columns: row[1] ?? '*' })).filter(table => table.name)
  } catch (error) {
    tables.value = []
    tablesProblem.value = failure(error)
  }
}
watch(() => props.site.name, loadTables, { immediate: true })
const tableFilter = ref('')
const filteredTables = computed(() => {
  const wanted = tableFilter.value.trim().toLowerCase()
  return tables.value.filter(table => !wanted || table.name.toLowerCase().includes(wanted) || table.columns.toLowerCase().includes(wanted))
})
function pickTable(name: string): void {
  const table = tables.value.find(one => one.name === name)
  if (!table) return
  sql.value = `SELECT ${table.columns}\nFROM "${table.name.replaceAll('"', '""')}"\nLIMIT 20`
  void run()
}

const recentItems = computed<DropdownMenuItem[]>(() => recent.value.map(query => ({
  label: query.replace(/\s+/g, ' ').slice(0, 80),
  onSelect: () => { sql.value = query }
})))

// Each column by its place, since a query may name two the same.
const columns = computed<TableColumn<Record<string, string>>[]>(() => (answer.value?.columns ?? []).map((name, at) => ({ accessorKey: `c${at}`, header: name })))
const rows = computed(() => (answer.value?.rows ?? []).map(row => Object.fromEntries(row.map((value, at) => [`c${at}`, value]))))

/** The answer as CSV: every field quoted when it holds a comma, a quote or a line break. */
function csv(table: Table): string {
  const field = (value: string) => /[",\r\n]/.test(value) ? `"${value.replaceAll('"', '""')}"` : value
  return [table.columns, ...table.rows].map(row => row.map(field).join(',')).join('\n')
}
async function copy(): Promise<void> {
  if (!answer.value) return
  try {
    await navigator.clipboard.writeText(csv(answer.value))
    toast.add({ color: 'success', icon: 'i-lucide-clipboard-check', title: t('pages.site.database.copied') })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.database.copyFailed'), description: failure(error) })
  }
}
</script>

<template>
  <div class="grid grid-cols-1 gap-3 p-4 md:grid-cols-[16rem_minmax(0,1fr)]">
    <aside class="grid content-start gap-2 self-start md:sticky md:top-4" aria-labelledby="db-tables">
      <div class="flex items-center gap-2">
        <h2 id="db-tables" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.database.tables') }}
        </h2>
        <UDropdownMenu class="ms-auto" :items="recentItems" :disabled="!recent.length">
          <UButton size="xs" color="neutral" variant="outline" icon="i-lucide-rotate-ccw-clock" :label="t('pages.site.database.recent')" :disabled="!recent.length" />
        </UDropdownMenu>
      </div>
      <p v-if="tablesProblem" class="text-ui text-error">
        {{ tablesProblem }}
      </p>
      <template v-else>
        <UInput v-model="tableFilter" icon="i-lucide-search" size="sm" :placeholder="t('pages.site.database.findTable')" :aria-label="t('pages.site.database.findTable')" />
        <ul v-if="filteredTables.length" class="max-h-96 divide-y divide-default overflow-auto rounded-md border border-default" role="listbox" :aria-label="t('pages.site.database.tables')">
          <li v-for="table in filteredTables" :key="table.name">
            <button type="button" class="block w-full px-3 py-1.5 text-start hover:bg-elevated" role="option" :aria-selected="false" @click="pickTable(table.name)">
              <span class="block truncate font-mono text-label text-highlighted">{{ table.name }}</span>
              <span class="block truncate text-label text-muted">{{ table.columns }}</span>
            </button>
          </li>
        </ul>
        <p v-else class="text-ui text-muted">
          {{ t('pages.site.database.noTables') }}
        </p>
      </template>
    </aside>
    <div class="grid min-w-0 grid-cols-1 content-start gap-3">
    <form class="grid grid-cols-1 content-start gap-2" @submit.prevent="run">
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
      <div class="flex flex-wrap gap-2">
        <UButton type="submit" icon="i-lucide-play" :label="t('pages.site.database.run')" :loading="running" :disabled="!sql.trim()" />
        <UButton color="neutral" variant="outline" icon="i-lucide-eraser" :label="t('pages.site.database.clear')" :disabled="!sql || running" @click="sql = ''" />
      </div>
    </form>
    <UAlert v-if="problem" color="error" variant="subtle" icon="i-lucide-circle-exclamation-point" :title="t('pages.site.database.failed')">
      <template #description>
        <p class="font-mono text-xs whitespace-pre-wrap">
          {{ problem }}
        </p>
      </template>
    </UAlert>
    <section v-if="answer" class="grid grid-cols-1 gap-2" :aria-label="t('pages.site.database.result')">
      <div class="flex flex-wrap items-center gap-2">
        <p class="text-label text-muted" aria-live="polite">
          {{ t('pages.site.database.rows', { count: answer.rows.length }) }}
          <span v-if="answer.note"> · {{ answer.note }}</span>
        </p>
        <UButton class="ms-auto" size="xs" color="neutral" variant="outline" icon="i-lucide-copy" :label="t('pages.site.database.copy')" :disabled="!answer.columns.length" @click="copy" />
      </div>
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
    <UEmpty
      v-else-if="!problem"
      icon="i-lucide-table"
      :title="t('pages.site.database.idle')"
      variant="naked"
      class="rounded-md border border-dashed border-default"
    />
    </div>
  </div>
</template>
