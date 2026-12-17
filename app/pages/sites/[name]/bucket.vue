<script setup lang="ts">
import type { BucketListing, BucketObject, Site } from '~/bindings'

// The site's file bucket (RustFS) as a list, one folder at a time: its folders, then its files with their size and
// when they changed. A file opens at its address on the site's files host; deleting one asks first.
const props = defineProps<{ site: Site }>()
const prefix = ref('')
const listing = ref<BucketListing | null>(null)
const loading = ref(false)
const busy = ref<string | null>(null)
const toast = useToast()
const dialog = useDialog()
const ready = computed(() => props.site.services.includes('files') && props.site.state === 'running')

async function load(): Promise<void> {
  if (!ready.value) {
    listing.value = null
    return
  }
  loading.value = true
  try {
    listing.value = await desk.bucket(props.site.name, prefix.value)
  } catch (error) {
    listing.value = null
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.bucket.failed'), description: failure(error) })
  } finally {
    loading.value = false
  }
}
watch(() => [props.site.name, ready.value, prefix.value], load, { immediate: true })

/** The folders above this one, for the path: the bucket's top first. */
const crumbs = computed(() => {
  const parts = prefix.value.split('/').filter(Boolean)
  return parts.map((name, index) => ({ name, prefix: `${parts.slice(0, index + 1).join('/')}/` }))
})
const up = () => {
  const parts = prefix.value.split('/').filter(Boolean)
  prefix.value = parts.length > 1 ? `${parts.slice(0, -1).join('/')}/` : ''
}

const sizes = ['byte', 'kilobyte', 'megabyte', 'gigabyte', 'terabyte'] as const
function size(bytes: number): string {
  let value = bytes
  let unit = 0
  while (value >= 1024 && unit < sizes.length - 1) {
    value /= 1024
    unit += 1
  }
  return new Intl.NumberFormat(undefined, { style: 'unit', unit: sizes[unit], unitDisplay: 'narrow', maximumFractionDigits: unit ? 1 : 0 }).format(value)
}
const when = (modified: string) => modified ? new Date(modified).toLocaleString() : ''

async function open(object: BucketObject): Promise<void> {
  try {
    await desk.openObject(props.site.name, object.key)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.bucket.failed'), description: failure(error) })
  }
}

// Uploads one file into the folder being listed, under its own name.
async function upload(): Promise<void> {
  const file = await pickFile(t('pages.site.bucket.pick'), ['*'])
  if (!file) return
  const name = file.split(/[\\/]/).pop() ?? 'file'
  const key = `${prefix.value}${name}`
  busy.value = key
  try {
    await desk.uploadFile(props.site.name, key, file)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.bucket.uploaded', { name }) })
    await load()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.bucket.failed'), description: failure(error) })
  } finally {
    busy.value = null
  }
}

async function remove(object: BucketObject): Promise<void> {
  const yes = await dialog.confirm({
    title: t('pages.site.bucket.deleteTitle', { name: object.name }),
    description: t('pages.site.bucket.deleteDescription', { key: object.key }),
    confirm: t('pages.site.bucket.deleteConfirm'),
    danger: true
  })
  if (!yes) return
  busy.value = object.key
  try {
    await desk.deleteObject(props.site.name, object.key)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.bucket.deleted', { name: object.name }) })
    await load()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.bucket.failed'), description: failure(error) })
  } finally {
    busy.value = null
  }
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4 p-4">
    <p v-if="!site.services.includes('files')" class="text-ui text-muted">
      {{ t('pages.site.bucket.off') }}
      <NuxtLink :to="`/sites/${site.name}/services`" class="text-primary underline">
        {{ t('pages.site.bucket.toServices') }}
      </NuxtLink>
    </p>
    <p v-else-if="site.state !== 'running'" class="text-ui text-muted">
      {{ t('pages.site.bucket.notRunning', { site: site.name }) }}
    </p>
    <template v-if="ready">
      <p class="text-ui text-muted">
        {{ t('pages.site.bucket.intro') }}
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <nav :aria-label="t('pages.site.bucket.path')" class="min-w-0 flex-1">
          <ol class="flex flex-wrap items-center gap-1 text-ui">
            <li>
              <UButton size="sm" color="neutral" variant="link" icon="i-lucide-hard-drive" :label="t('pages.site.bucket.top')" :aria-current="prefix === '' ? 'page' : undefined" @click="prefix = ''" />
            </li>
            <li v-for="crumb in crumbs" :key="crumb.prefix" class="flex items-center gap-1">
              <UIcon name="i-lucide-chevron-right" class="size-4 text-muted" aria-hidden="true" />
              <UButton size="sm" color="neutral" variant="link" class="break-all" :label="crumb.name" :aria-current="crumb.prefix === prefix ? 'page' : undefined" @click="prefix = crumb.prefix" />
            </li>
          </ol>
        </nav>
        <UButton v-if="prefix" size="sm" color="neutral" variant="outline" icon="i-lucide-arrow-up" :label="t('pages.site.bucket.up')" @click="up" />
        <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-upload" :label="t('pages.site.bucket.upload')" :loading="!!busy" :disabled="!!busy" @click="upload" />
        <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-refresh-cw" :label="t('pages.site.bucket.refresh')" :loading="loading" @click="load" />
      </div>
      <p v-if="listing && !listing.folders.length && !listing.objects.length" class="text-ui text-muted">
        {{ t('pages.site.bucket.empty') }}
      </p>
      <ul v-else-if="listing" class="divide-y divide-default rounded-md border border-default">
        <li v-for="folder in listing.folders" :key="folder.prefix" class="flex items-center gap-2 px-3 py-2">
          <UButton
            color="neutral"
            variant="link"
            icon="i-lucide-folder"
            class="min-w-0 break-all"
            :label="folder.name"
            :aria-label="t('pages.site.bucket.openFolder', { name: folder.name })"
            @click="prefix = folder.prefix"
          />
        </li>
        <li v-for="object in listing.objects" :key="object.key" class="flex flex-wrap items-center gap-x-4 gap-y-2 px-3 py-2">
          <div class="min-w-0 flex-1">
            <p class="flex items-center gap-2 text-ui text-highlighted">
              <UIcon name="i-lucide-file" class="size-4 shrink-0 text-muted" aria-hidden="true" />
              <span class="min-w-0 break-all">{{ object.name }}</span>
            </p>
            <p class="text-label text-muted">
              {{ size(object.size ?? 0) }} · <time :datetime="object.modified">{{ when(object.modified) }}</time>
            </p>
          </div>
          <div class="flex gap-2">
            <UButton
              size="sm"
              color="neutral"
              variant="outline"
              icon="i-lucide-external-link"
              :label="t('pages.site.bucket.open')"
              :aria-label="t('pages.site.bucket.openFile', { name: object.name })"
              @click="open(object)"
            />
            <UButton
              size="sm"
              color="error"
              variant="ghost"
              icon="i-lucide-trash"
              :label="t('pages.site.bucket.delete')"
              :aria-label="t('pages.site.bucket.deleteFile', { name: object.name })"
              :loading="busy === object.key"
              :disabled="!!busy"
              @click="remove(object)"
            />
          </div>
        </li>
      </ul>
      <p v-if="listing?.cut" class="text-ui text-warning">
        {{ t('pages.site.bucket.cut') }}
      </p>
    </template>
  </div>
</template>
