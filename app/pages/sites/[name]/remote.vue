<script setup lang="ts">
import type { Client, Pulled, RemoteApp, RemoteInfo, Site } from '~/bindings'

// A site's client (plans/d5-plan-2026-11-14.md, section 6): which of a client's Coolify applications it is linked to,
// pull (the client's content and settings, over SSH) and push (a Coolify deploy of code). Both ask for the client's
// name first. Clients are added in Settings.
const props = defineProps<{ site: Site }>()
const toast = useToast()
const dialog = useDialog()
const busy = ref<'link' | 'pull' | 'push' | 'unlink' | null>(null)
const clients = shallowRef<Client[]>([])
const client = ref<string | undefined>()
const apps = shallowRef<RemoteApp[]>([])
const app = ref<string | undefined>()
const info = shallowRef<RemoteInfo | null>(null)
const infoError = ref<string | null>(null)
const pulled = shallowRef<Pulled | null>(null)

async function loadClients(): Promise<void> {
  clients.value = await desk.clients().catch(() => [])
}

async function loadInfo(): Promise<void> {
  info.value = null
  infoError.value = null
  if (!props.site.remote) return
  try {
    info.value = await desk.remote(props.site.name)
  } catch (error) {
    infoError.value = failure(error)
  }
}

onMounted(async () => {
  await Promise.all([loadClients(), loadInfo()])
})
watch(() => props.site.remote, loadInfo, { deep: true })

watch(client, async (name) => {
  apps.value = []
  app.value = undefined
  if (!name) return
  try {
    apps.value = await desk.clientApps(name)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.remote.failed'), description: failure(error) })
  }
})

const clientItems = computed(() => clients.value.map(known => ({ label: known.name, value: known.name })))
const appItems = computed(() => apps.value.map(known => ({ label: `${known.name} (${known.gitBranch ?? '?'})`, value: known.uuid })))

async function link(): Promise<void> {
  if (!client.value || !app.value) return
  busy.value = 'link'
  try {
    await desk.linkRemote(props.site.name, client.value, app.value)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.remote.linked', { client: client.value }) })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.remote.failed'), description: failure(error) })
  } finally {
    busy.value = null
  }
}

async function unlink(): Promise<void> {
  busy.value = 'unlink'
  try {
    await desk.linkRemote(props.site.name, null, null)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.remote.failed'), description: failure(error) })
  } finally {
    busy.value = null
  }
}

/** Asks for the client's name; null when cancelled. */
async function typedName(kind: 'pull' | 'push'): Promise<string | null> {
  const name = props.site.remote?.client ?? ''
  const site = props.site.name
  const answer = await dialog.prompt({
    title: t(`pages.site.remote.${kind}Title`, { client: name, site }),
    description: t(`pages.site.remote.${kind}Description`, { client: name, site }),
    input: { label: t('pages.site.remote.typeClient', { client: name }), value: '', placeholder: name, match: name },
    confirm: t(`pages.site.remote.${kind}Confirm`)
  })
  return answer?.text ?? null
}

async function pull(): Promise<void> {
  const typed = await typedName('pull')
  if (typed === null) return
  busy.value = 'pull'
  pulled.value = null
  toast.add({ color: 'info', icon: 'i-lucide-download', title: t('pages.site.remote.pulling') })
  try {
    pulled.value = await desk.pull(props.site.name, typed)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.remote.pulled') })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.remote.failed'), description: failure(error) })
  } finally {
    busy.value = null
  }
}

async function push(): Promise<void> {
  const typed = await typedName('push')
  if (typed === null) return
  busy.value = 'push'
  try {
    const pushed = await desk.push(props.site.name, typed)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.remote.pushed', { app: pushed.app.name }), description: t('pages.site.remote.deployment', { id: pushed.deployment }) })
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('pages.site.remote.failed'), description: failure(error) })
  } finally {
    busy.value = null
  }
}
</script>

<template>
  <div class="grid max-w-3xl grid-cols-1 gap-4 p-4">
    <p class="text-ui text-muted">
      {{ t('pages.site.remote.intro') }}
    </p>

    <section v-if="site.remote" class="grid grid-cols-1 gap-3 rounded-md border border-default p-3" aria-labelledby="remote-linked">
      <h2 id="remote-linked" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.remote.linkedTo', { client: site.remote.client }) }}
      </h2>
      <dl v-if="info" class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-ui">
        <dt class="text-muted">
          {{ t('pages.site.remote.app') }}
        </dt>
        <dd class="min-w-0 truncate">
          {{ info.app.name }} <span class="font-mono text-label text-muted">{{ info.app.uuid }}</span>
        </dd>
        <dt class="text-muted">
          {{ t('pages.site.remote.branch') }}
        </dt>
        <dd class="font-mono text-label">
          {{ info.app.gitBranch ?? '?' }}
        </dd>
        <dt class="text-muted">
          {{ t('pages.site.remote.ssh') }}
        </dt>
        <dd class="font-mono text-label">
          {{ info.client.ssh }}
        </dd>
      </dl>
      <p v-else-if="infoError" class="text-ui text-error">
        {{ infoError }}
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <UButton icon="i-lucide-download" :label="t('pages.site.remote.pull')" :loading="busy === 'pull'" :disabled="busy !== null" @click="pull" />
        <UButton icon="i-lucide-rocket" color="neutral" variant="outline" :label="t('pages.site.remote.push')" :loading="busy === 'push'" :disabled="busy !== null" @click="push" />
        <UButton class="ms-auto" icon="i-lucide-unlink" color="neutral" variant="ghost" :label="t('pages.site.remote.unlink')" :loading="busy === 'unlink'" :disabled="busy !== null" @click="unlink" />
      </div>
      <p class="text-ui text-muted">
        {{ t('pages.site.remote.pullHint') }}
      </p>
    </section>

    <section v-else class="grid grid-cols-1 gap-3 rounded-md border border-default p-3" aria-labelledby="remote-link">
      <h2 id="remote-link" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.remote.linkTitle') }}
      </h2>
      <p v-if="!clients.length" class="text-ui text-muted">
        {{ t('pages.site.remote.noClients') }}
        <ULink to="/settings" class="text-primary underline">
          {{ t('pages.site.remote.toSettings') }}
        </ULink>
      </p>
      <div v-else class="flex flex-wrap items-end gap-2">
        <UFormField :label="t('pages.site.remote.client')">
          <USelect v-model="client" :items="clientItems" class="w-48" :placeholder="t('pages.site.remote.pickClient')" />
        </UFormField>
        <UFormField :label="t('pages.site.remote.app')">
          <USelect v-model="app" :items="appItems" class="w-64" :disabled="!client" :placeholder="t('pages.site.remote.pickApp')" />
        </UFormField>
        <UButton icon="i-lucide-link" :label="t('pages.site.remote.link')" :disabled="!client || !app || busy !== null" :loading="busy === 'link'" @click="link" />
      </div>
    </section>

    <section v-if="pulled" class="grid grid-cols-1 gap-2" aria-labelledby="remote-pulled">
      <h2 id="remote-pulled" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.remote.lastPull') }}
      </h2>
      <p class="truncate font-mono text-label text-muted" :title="pulled.file">
        {{ pulled.file }}
      </p>
      <p v-if="pulled.switchedOn.length" class="text-ui">
        {{ t('pages.site.remote.switchedOn', { plugins: pulled.switchedOn.join(', ') }) }}
      </p>
      <ul v-if="pulled.notes.length" class="list-disc ps-5 text-ui text-warning">
        <li v-for="note in pulled.notes" :key="note">
          {{ note }}
        </li>
      </ul>
      <p class="text-ui text-muted">
        {{ t('pages.site.remote.secrets') }}
      </p>
    </section>
  </div>
</template>
