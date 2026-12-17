<script setup lang="ts">
import type { Site, Snapshot } from '~/bindings'

// A site's snapshots: take one under a label, restore one (the site's name typed first, as for an agent), delete one.
const props = defineProps<{ site: Site }>()
const snapshots = ref<Snapshot[]>([])
const label = ref('')
const busy = ref<string | null>(null)
const toast = useToast()
const dialog = useDialog()

async function load(): Promise<void> {
  try {
    snapshots.value = await desk.snapshots(props.site.name)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.snapshots.failed'), description: failure(error) })
  }
}
watch(() => props.site.name, load, { immediate: true })
onNews((news) => {
  if (news.type === 'snapshots' && news.site === props.site.name) void load()
})

const when = (snapshot: Snapshot) => new Date(snapshot.takenAt).toLocaleString()
const size = (snapshot: Snapshot) => {
  const units = ['B', 'KiB', 'MiB', 'GiB']
  let value = snapshot.size
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit += 1
  }
  return `${new Intl.NumberFormat(undefined, { maximumFractionDigits: unit ? 1 : 0 }).format(value)} ${units[unit]}`
}

async function act(key: string, work: () => Promise<unknown>, done: string): Promise<void> {
  busy.value = key
  try {
    await work()
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: done })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.snapshots.failed'), description: failure(error) })
  } finally {
    busy.value = null
  }
}

function take(): Promise<void> {
  return act('take', async () => {
    await desk.takeSnapshot(props.site.name, label.value.trim())
    label.value = ''
  }, t('pages.site.snapshots.taken'))
}

async function restore(snapshot: Snapshot): Promise<void> {
  const site = props.site.name
  const answer = await dialog.prompt({
    title: t('pages.site.snapshots.restoreTitle', { site }),
    description: t('pages.site.snapshots.restoreDescription', { site, when: when(snapshot) }),
    input: { label: t('pages.site.snapshots.restoreInput', { site }), value: '', placeholder: site, match: site },
    confirm: t('pages.site.snapshots.restoreConfirm')
  })
  if (!answer) return
  await act(snapshot.id, () => desk.restoreSnapshot(site, snapshot.id, answer.text), t('pages.site.snapshots.restored', { site, when: when(snapshot) }))
}

async function remove(snapshot: Snapshot): Promise<void> {
  const yes = await dialog.confirm({
    title: t('pages.site.snapshots.deleteTitle'),
    description: t('pages.site.snapshots.deleteDescription', { when: when(snapshot), label: snapshot.label || t('pages.site.snapshots.noLabel') }),
    confirm: t('pages.site.snapshots.deleteConfirm'),
    danger: true
  })
  if (yes) await act(snapshot.id, () => desk.deleteSnapshot(props.site.name, snapshot.id), t('pages.site.snapshots.deleted'))
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4 p-4">
    <form class="grid grid-cols-1 gap-2" @submit.prevent="take">
      <UFormField :label="t('pages.site.snapshots.label')" :help="t('pages.site.snapshots.takeHint')">
        <div class="flex flex-wrap gap-2">
          <UInput v-model="label" :placeholder="t('pages.site.snapshots.labelPlaceholder')" maxlength="80" class="min-w-0 flex-1" />
          <UButton type="submit" icon="i-lucide-camera" :label="t('pages.site.snapshots.take')" :loading="busy === 'take'" :disabled="!!busy" />
        </div>
      </UFormField>
    </form>
    <section class="grid grid-cols-1 gap-2" aria-labelledby="snapshots">
      <h2 id="snapshots" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.snapshots.list') }}
      </h2>
      <UEmpty
        v-if="!snapshots.length"
        icon="i-lucide-camera"
        :title="t('pages.site.snapshots.none')"
        :description="t('pages.site.snapshots.noneHint')"
        variant="naked"
        class="rounded-md border border-dashed border-default"
      />
      <ul v-else class="divide-y divide-default rounded-md border border-default">
        <li v-for="snapshot in snapshots" :key="snapshot.id" class="flex flex-wrap items-center gap-x-4 gap-y-2 px-3 py-2">
          <div class="min-w-0 flex-1">
            <p class="truncate text-ui text-highlighted" :class="{ 'text-muted italic': !snapshot.label }">
              {{ snapshot.label || t('pages.site.snapshots.noLabel') }}
            </p>
            <p class="text-label text-muted">
              {{ t('pages.site.snapshots.takenAt') }} <time :datetime="snapshot.takenAt">{{ when(snapshot) }}</time> · {{ size(snapshot) }} · <span class="font-mono">{{ snapshot.id }}</span>
            </p>
          </div>
          <div class="flex gap-2">
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-archive-arrow-up"
              :label="t('pages.site.snapshots.restore')"
              :aria-label="t('pages.site.snapshots.restoreSnapshot', { when: when(snapshot) })"
              :loading="busy === snapshot.id"
              :disabled="!!busy"
              @click="restore(snapshot)"
            />
            <UButton
              size="sm"
              color="error"
              variant="ghost"
              icon="i-lucide-trash"
              :label="t('pages.site.snapshots.delete')"
              :aria-label="t('pages.site.snapshots.deleteSnapshot', { when: when(snapshot) })"
              :disabled="!!busy"
              @click="remove(snapshot)"
            />
          </div>
        </li>
      </ul>
    </section>
  </div>
</template>
