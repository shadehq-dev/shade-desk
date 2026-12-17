<script setup lang="ts">
import type { Site } from '~/bindings'

// A site's services: Mail (Mailpit), Files (RustFS) and Services (shade-programs), each a switch, with what it is and
// a way to its page. Files sets a set-up site up again, so it asks for the site's name first; the services host asks
// for a shade-programs checkout the first time.
const props = defineProps<{ site: Site }>()
const busy = ref<string | null>(null)
const checkout = ref<string | null>(null)
const toast = useToast()
const dialog = useDialog()

type Service = 'mail' | 'files' | 'services'
interface Row { id: Service, name: string, hint: string, icon: string, open?: string, warning?: string }
const services = computed<Row[]>(() => [
  { id: 'mail', name: t('pages.site.services.mailName'), hint: t('pages.site.services.mailHint'), icon: 'i-lucide-mail', open: t('pages.site.services.openMail') },
  { id: 'files', name: t('pages.site.services.filesName'), hint: t('pages.site.services.filesHint'), icon: 'i-lucide-hard-drive', open: t('pages.site.services.openFiles'), warning: t('pages.site.services.filesWarning') },
  { id: 'services', name: t('pages.site.services.servicesName'), hint: t('pages.site.services.servicesHint'), icon: 'i-lucide-boxes', warning: t('pages.site.services.servicesWarning') }
])
const isOn = (id: Service) => props.site.services.includes(id)

async function loadCheckout(): Promise<void> {
  try {
    checkout.value = await desk.servicesCheckout()
  } catch {
    checkout.value = null
  }
}
onMounted(loadCheckout)

async function change(row: Row, on: boolean): Promise<void> {
  const site = props.site.name
  let typed = ''
  if (row.id === 'files') {
    const answer = await dialog.prompt({
      title: t('pages.site.services.filesTitle', { site }),
      description: t('pages.site.services.filesDescription', { site }),
      input: { label: t('pages.site.services.filesInput', { site }), value: '', placeholder: site, match: site },
      confirm: t('pages.site.services.filesConfirm')
    })
    if (!answer) return
    typed = answer.text
  }
  let folder: string | null = null
  if (row.id === 'services' && on && !checkout.value) {
    folder = await pickFolder(t('pages.site.services.pickCheckout'))
    if (!folder) return
  }
  busy.value = row.id
  if (row.id === 'services' && on) toast.add({ color: 'info', icon: 'i-lucide-hammer', title: t('pages.site.services.building') })
  try {
    await desk.switchService(site, row.id, on, typed, folder)
    const title = on ? t('pages.site.services.switchedOn', { service: row.name }) : t('pages.site.services.switchedOff', { service: row.name })
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.services.failed'), description: failure(error) })
  } finally {
    busy.value = null
    await loadCheckout()
  }
}

async function open(id: Service): Promise<void> {
  try {
    await desk.openService(props.site.name, id)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.services.failed'), description: failure(error) })
  }
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4 p-4">
    <p class="text-ui text-muted">
      {{ t('pages.site.services.intro') }}
    </p>
    <ul class="divide-y divide-default rounded-md border border-default">
      <li v-for="row in services" :key="row.id" class="grid grid-cols-1 gap-2 px-3 py-3">
        <div class="flex flex-wrap items-center gap-3">
          <UIcon :name="row.icon" class="size-5 shrink-0 text-muted" aria-hidden="true" />
          <h2 class="text-sm font-semibold text-highlighted">
            {{ row.name }}
          </h2>
          <UButton
            v-if="row.open && isOn(row.id) && site.state === 'running'"
            size="sm"
            color="neutral"
            variant="outline"
            icon="i-lucide-external-link"
            :label="row.open"
            @click="open(row.id)"
          />
          <USwitch
            class="ms-auto"
            :model-value="isOn(row.id)"
            :loading="busy === row.id"
            :disabled="busy !== null"
            :aria-label="t('pages.site.services.switchLabel', { service: row.name, site: site.name })"
            :aria-describedby="`service-${row.id}-hint`"
            @update:model-value="(on: boolean) => change(row, on)"
          />
        </div>
        <p :id="`service-${row.id}-hint`" class="text-ui text-muted">
          {{ row.hint }}
        </p>
        <p v-if="row.warning" class="text-ui text-warning">
          {{ row.warning }}
        </p>
        <p v-if="row.id === 'services'" class="truncate font-mono text-label text-muted" :title="checkout ?? undefined">
          {{ checkout ? t('pages.site.services.checkout', { folder: checkout }) : t('pages.site.services.noCheckout') }}
        </p>
      </li>
    </ul>
  </div>
</template>
