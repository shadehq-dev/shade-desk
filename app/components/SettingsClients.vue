<script setup lang="ts">
import type { Client } from '~/bindings'

// Settings' clients (plans/d5-plan-2026-11-14.md, section 6): each a Coolify address, its API token and the SSH host
// of its server. The token goes to the daemon, which checks it on Coolify and never gives it back.
const clients = shallowRef<Client[]>([])
const draftName = ref('')
const coolify = ref('')
const ssh = ref('')
const token = ref('')
const adding = ref(false)
const toast = useToast()
const dialog = useDialog()

async function load(): Promise<void> {
  try {
    clients.value = await desk.clients()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('SettingsClients.failed'), description: failure(error) })
  }
}
onMounted(load)

const ready = computed(() => !!(draftName.value.trim() && coolify.value.trim() && ssh.value.trim() && token.value))

async function add(): Promise<void> {
  if (!ready.value) return
  adding.value = true
  try {
    await desk.addClient(draftName.value, coolify.value, ssh.value, token.value)
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('SettingsClients.added', { client: draftName.value.trim() }) })
    draftName.value = ''
    coolify.value = ''
    ssh.value = ''
    await load()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('SettingsClients.failed'), description: failure(error) })
  } finally {
    // Never kept in the window longer than needed.
    token.value = ''
    adding.value = false
  }
}

async function remove(client: Client): Promise<void> {
  const yes = await dialog.confirm({
    title: t('SettingsClients.removeTitle', { client: client.name }),
    description: t('SettingsClients.removeDescription', { client: client.name }),
    confirm: t('SettingsClients.removeConfirm'),
    danger: true
  })
  if (!yes) return
  try {
    await desk.removeClient(client.name)
    await load()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('SettingsClients.failed'), description: failure(error) })
  }
}
</script>

<template>
  <section class="grid grid-cols-1 gap-2" aria-labelledby="clients">
    <h2 id="clients" class="text-sm font-semibold text-highlighted">
      {{ t('SettingsClients.title') }}
    </h2>
    <p class="text-ui text-muted">
      {{ t('SettingsClients.hint') }}
    </p>
    <ul v-if="clients.length" class="divide-y divide-default rounded-md border border-default">
      <li v-for="client in clients" :key="client.name" class="flex flex-wrap items-center gap-3 px-3 py-2">
        <span class="text-sm font-medium text-highlighted">{{ client.name }}</span>
        <span class="min-w-0 truncate font-mono text-label text-muted">{{ client.coolify }}</span>
        <span class="font-mono text-label text-muted">ssh {{ client.ssh }}</span>
        <UButton
          class="ms-auto"
          size="sm"
          color="neutral"
          variant="ghost"
          icon="i-lucide-trash-2"
          :aria-label="t('SettingsClients.remove', { client: client.name })"
          @click="remove(client)"
        />
      </li>
    </ul>
    <form class="grid grid-cols-1 gap-2 rounded-md border border-default p-3 sm:grid-cols-2" @submit.prevent="add">
      <UFormField :label="t('SettingsClients.name')">
        <UInput v-model="draftName" placeholder="voorbeeld" class="w-full" autocomplete="off" />
      </UFormField>
      <UFormField :label="t('SettingsClients.coolify')">
        <UInput v-model="coolify" placeholder="https://coolify.example.org" class="w-full" autocomplete="off" />
      </UFormField>
      <UFormField :label="t('SettingsClients.ssh')" :description="t('SettingsClients.sshHint')">
        <UInput v-model="ssh" placeholder="voorbeeld-server" class="w-full" autocomplete="off" />
      </UFormField>
      <UFormField :label="t('SettingsClients.token')" :description="t('SettingsClients.tokenHint')">
        <UInput v-model="token" type="password" class="w-full" autocomplete="off" />
      </UFormField>
      <div class="sm:col-span-2">
        <UButton type="submit" icon="i-lucide-plus" :label="t('SettingsClients.add')" :disabled="!ready" :loading="adding" />
      </div>
    </form>
  </section>
</template>
