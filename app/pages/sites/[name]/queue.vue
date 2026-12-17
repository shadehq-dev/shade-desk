<script setup lang="ts">
import type { FailedJob, QueueReport, Site } from '~/bindings'

// A site's queue, from SHADE's queue command: per queue the jobs waiting, in flight, failed and finished in the days
// chosen, and the newest that failed with their error. A job's data never shows: SHADE keeps none once a job finished.
// A failed job that delivers an event can run again; SHADE has no way to cancel one. Looked at again every 15 seconds
// while the site runs.
const props = defineProps<{ site: Site }>()
const toast = useToast()

const DAYS: number[] = [1, 7, 30]
const days = ref<number>(7)
const report = ref<QueueReport | null>(null)
const failed = ref<string | null>(null)
const loading = ref(false)
const running = ref<string | null>(null)
const dayItems = computed(() => DAYS.map(value => ({ label: value === 1 ? t('pages.site.queue.day') : t('pages.site.queue.days', { count: value }), value })))

// Each load is counted: only the last one asked fills the page, so an answer for a site or days left behind is dropped.
let asked = 0
async function load(): Promise<void> {
  const mine = ++asked
  loading.value = true
  try {
    const answer = await desk.queue(props.site.name, days.value)
    if (mine !== asked) return
    report.value = answer
    failed.value = null
  } catch (error) {
    if (mine === asked) failed.value = failure(error)
  } finally {
    if (mine === asked) loading.value = false
  }
}
watch([() => props.site.name, days], () => {
  report.value = null
  void load()
}, { immediate: true })
let timer: ReturnType<typeof setInterval> | undefined
onMounted(() => {
  timer = setInterval(() => {
    if (props.site.state === 'running' && !loading.value) void load()
  }, 15000)
})
onBeforeUnmount(() => clearInterval(timer))

const dialog = useDialog()
async function runAgain(job: FailedJob): Promise<void> {
  const yes = await dialog.confirm({
    title: t('pages.site.queue.runAgainTitle', { queue: job.queue }),
    description: t('pages.site.queue.runAgainDescription', { id: job.id, site: props.site.name }),
    confirm: t('pages.site.queue.runAgain')
  })
  if (!yes) return
  running.value = job.id
  try {
    await desk.runJobAgain(props.site.name, job.id)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.queue.ranAgain', { queue: job.queue }) })
    await load()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.queue.runAgainFailed'), description: failure(error) })
  } finally {
    running.value = null
  }
}

const when = (at: string) => new Date(at).toLocaleString()
const total = computed(() => (report.value?.queues ?? []).reduce((sum, each) => sum + each.waiting + each.inFlight + each.failed + each.finished, 0))
</script>

<template>
  <div class="grid grid-cols-1 gap-4 p-4">
    <div class="flex flex-wrap items-center gap-2">
      <USelect v-model="days" :items="dayItems" :aria-label="t('pages.site.queue.daysLabel')" class="w-40" />
      <p v-if="report" class="text-ui text-muted">
        {{ t('pages.site.queue.since', { since: when(report.since) }) }}
      </p>
      <UButton class="ms-auto" color="neutral" variant="outline" icon="i-lucide-refresh-cw" :label="t('pages.site.queue.refresh')" :loading="loading" :disabled="loading" @click="load" />
    </div>

    <p v-if="failed" class="text-ui text-error">
      {{ failed }}
    </p>
    <p v-else-if="!report" class="text-ui text-muted">
      {{ t('pages.site.queue.loading') }}
    </p>

    <template v-if="report">
      <section class="grid grid-cols-1 gap-2" aria-labelledby="queue-queues">
        <h2 id="queue-queues" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.queue.queues') }}
        </h2>
        <UEmpty
          v-if="!total"
          icon="i-lucide-list-checks"
          :title="t('pages.site.queue.none')"
          variant="naked"
          class="rounded-md border border-dashed border-default"
        />
        <div v-else class="overflow-x-auto rounded-md border border-default">
          <table class="w-full text-ui">
            <thead class="text-start text-muted">
              <tr class="border-b border-default">
                <th scope="col" class="px-3 py-2 text-start font-medium">
                  {{ t('pages.site.queue.queue') }}
                </th>
                <th scope="col" class="px-3 py-2 text-end font-medium">
                  {{ t('pages.site.queue.waiting') }}
                </th>
                <th scope="col" class="px-3 py-2 text-end font-medium">
                  {{ t('pages.site.queue.inFlight') }}
                </th>
                <th scope="col" class="px-3 py-2 text-end font-medium">
                  {{ t('pages.site.queue.failedCount') }}
                </th>
                <th scope="col" class="px-3 py-2 text-end font-medium">
                  {{ t('pages.site.queue.finished') }}
                </th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="each in report.queues" :key="each.queue" class="border-b border-default last:border-0">
                <th scope="row" class="px-3 py-2 text-start font-mono text-label font-normal whitespace-nowrap text-highlighted">
                  {{ each.queue }}
                </th>
                <td class="px-3 py-2 text-end tabular-nums">
                  {{ each.waiting }}
                </td>
                <td class="px-3 py-2 text-end tabular-nums">
                  {{ each.inFlight }}
                </td>
                <td class="px-3 py-2 text-end tabular-nums" :class="{ 'text-error': each.failed }">
                  {{ each.failed }}
                </td>
                <td class="px-3 py-2 text-end tabular-nums">
                  {{ each.finished }}
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <section class="grid grid-cols-1 gap-2" aria-labelledby="queue-failed">
        <h2 id="queue-failed" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.queue.failedTitle') }}
        </h2>
        <p class="text-ui text-muted">
          {{ t('pages.site.queue.failedHint') }}
        </p>
        <ul v-if="report.failed.length" class="divide-y divide-default rounded-md border border-default">
          <li v-for="job in report.failed" :key="job.id" class="grid min-w-0 grid-cols-1 gap-1 px-3 py-2">
            <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
              <p class="min-w-0 flex-1 basis-48 text-ui">
                <span class="font-mono text-label text-highlighted">{{ job.queue }}</span>
                <span class="text-muted"> · {{ t('pages.site.queue.tries', { count: job.attempts }) }} · <time :datetime="job.failedAt">{{ when(job.failedAt) }}</time></span>
              </p>
              <UButton
                v-if="job.runAgain"
                size="sm"
                color="neutral"
                variant="outline"
                icon="i-lucide-rotate-ccw"
                :label="t('pages.site.queue.runAgain')"
                :aria-label="t('pages.site.queue.runAgainJob', { queue: job.queue, id: job.id })"
                :loading="running === job.id"
                :disabled="running !== null"
                @click="runAgain(job)"
              />
              <span v-else class="text-label text-muted">{{ t('pages.site.queue.cannotRunAgain') }}</span>
            </div>
            <p class="font-mono text-label text-muted">
              {{ job.id }}
            </p>
            <pre class="overflow-x-auto rounded-sm border border-default p-2 font-mono text-label whitespace-pre-wrap break-words text-error">{{ job.error ?? t('pages.site.queue.noError') }}</pre>
          </li>
        </ul>
        <UEmpty
          v-else
          icon="i-lucide-circle-check"
          :title="t('pages.site.queue.noneFailed')"
          variant="naked"
          class="rounded-md border border-dashed border-default"
        />
      </section>
    </template>
  </div>
</template>
