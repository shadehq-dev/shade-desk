<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import type { Process, Site } from '~/bindings'

// A site's overview: why it failed or what it is doing, its addresses and folder, where its checkout stands in git
// (not in the production profile: the site runs the built image, not the checkout), and its processes with their
// ports.
const props = defineProps<{ site: Site }>()
const { open, run } = useSiteActions()
const { startedAt } = useLive()

// How long the site has been running, ticking while it runs.
const now = ref(Date.now())
const timer = setInterval(() => { now.value = Date.now() }, 1000)
onBeforeUnmount(() => clearInterval(timer))
const runningFor = computed(() => {
  if (props.site.state !== 'running') return ''
  const since = startedAt.value[props.site.name]
  if (!since) return ''
  const seconds = Math.max(0, Math.round((now.value - since) / 1000))
  return seconds < 60 ? t('StartProgress.seconds', { count: seconds }) : t('StartProgress.minutes', { minutes: Math.floor(seconds / 60), seconds: String(seconds % 60).padStart(2, '0') })
})
// The admin every site gets (desk-core's ADMIN_EMAIL); its password stays in the site's .env, never shown here.
const adminEmail = 'admin@example.org'
const columns: TableColumn<Process>[] = [
  { accessorKey: 'name', header: t('pages.site.overview.process') },
  { accessorKey: 'port', header: t('pages.site.overview.port') },
  { accessorKey: 'pid', header: t('pages.site.overview.pid') }
]
const failed = computed(() => props.site.state === 'failed')

// The admin password, from Desk's block in the site's .env: in the production profile there is no .env screen, so
// the overview reveals it itself, hidden again after a few seconds like any secret.
const adminPassword = ref<string | null>(null)
let adminTimer: ReturnType<typeof setTimeout> | undefined
const SHOWN_FOR = 8000
async function showAdmin(): Promise<void> {
  if (adminPassword.value !== null) {
    adminPassword.value = null
    clearTimeout(adminTimer)
    return
  }
  try {
    adminPassword.value = await desk.adminPassword(props.site.name)
    clearTimeout(adminTimer)
    adminTimer = setTimeout(() => { adminPassword.value = null }, SHOWN_FOR)
  } catch (error) {
    useToast().add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.overview.passwordFailed'), description: failure(error) })
  }
}
async function copyAdmin(): Promise<void> {
  try {
    const password = adminPassword.value ?? await desk.adminPassword(props.site.name)
    await navigator.clipboard.writeText(password)
    useToast().add({ color: 'success', icon: 'i-lucide-clipboard-check', title: t('pages.site.overview.passwordCopied') })
  } catch (error) {
    useToast().add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.overview.passwordFailed'), description: failure(error) })
  }
}
</script>

<template>
  <div class="grid grid-cols-1 gap-4 p-4">
    <StartProgress v-if="site.state === 'starting'" :site="site" />
    <UAlert
      v-else-if="site.message"
      :color="failed ? 'error' : 'info'"
      variant="subtle"
      :icon="failed ? 'i-lucide-circle-x' : 'i-lucide-info'"
      :title="failed ? t('pages.site.overview.failed') : t('pages.site.overview.note')"
      :description="site.message"
      :actions="failed ? [{ label: t('SiteCard.showLog'), icon: 'i-lucide-scroll-text', to: `/sites/${site.name}/logs?process=${failedLog(site.message)}`, color: 'neutral', variant: 'outline', size: 'xs' }, { label: t('SiteCard.tryAgain'), icon: 'i-lucide-rotate-cw', color: 'primary', variant: 'solid', size: 'xs', onClick: () => run(site.name, 'up') }] : undefined"
    />
    <section class="grid grid-cols-1 gap-2" aria-labelledby="addresses">
      <h2 id="addresses" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.overview.addresses') }}
      </h2>
      <SiteAddresses :site="site" />
      <p v-if="runningFor" class="text-label text-muted">
        {{ t('pages.site.overview.runningFor', { time: runningFor }) }}
      </p>
    </section>
    <section class="grid grid-cols-1 gap-2" aria-labelledby="sign-in">
      <h2 id="sign-in" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.overview.signIn') }}
      </h2>
      <dl class="grid grid-cols-[5.5rem_minmax(0,1fr)] items-center gap-x-3 gap-y-1 text-ui">
        <dt class="text-muted">
          {{ t('pages.site.overview.admin') }}
        </dt>
        <dd class="min-w-0">
          <UButton variant="link" color="neutral" class="p-0 font-mono text-xs font-normal text-default hover:text-highlighted" trailing-icon="i-lucide-external-link" :label="site.adminUrl" :aria-label="t('pages.site.overview.openAdmin', { site: site.name })" @click="open(site.name, true)" />
        </dd>
        <dt class="text-muted">
          {{ t('pages.site.overview.email') }}
        </dt>
        <dd class="font-mono text-xs text-default">
          {{ adminEmail }}
        </dd>
        <dt class="text-muted">
          {{ t('pages.site.overview.password') }}
        </dt>
        <dd v-if="site.mode === 'production'" class="flex flex-wrap items-center gap-2 text-ui text-default">
          <span v-if="adminPassword !== null" class="font-mono text-xs">{{ adminPassword }}</span>
          <UButton size="xs" color="neutral" variant="outline" :icon="adminPassword !== null ? 'i-lucide-eye-off' : 'i-lucide-eye'" :label="adminPassword !== null ? t('pages.site.overview.hidePassword') : t('pages.site.overview.showPassword')" @click="showAdmin" />
          <UButton v-if="adminPassword !== null" size="xs" color="neutral" variant="outline" icon="i-lucide-clipboard" :aria-label="t('pages.site.overview.passwordCopied')" @click="copyAdmin" />
        </dd>
        <dd v-else class="text-ui text-default">
          {{ t('pages.site.overview.passwordHint') }}
          <ULink :to="`/sites/${site.name}/env`" class="underline">
            {{ t('pages.site.overview.envTab') }}
          </ULink>
        </dd>
      </dl>
    </section>
    <SiteGit v-if="site.mode !== 'production'" :site="site" />
    <section class="grid grid-cols-1 gap-2" aria-labelledby="processes">
      <h2 id="processes" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.overview.processes') }}
      </h2>
      <UTable v-if="site.processes.length" :data="site.processes" :columns="columns" class="rounded-md border border-default" />
      <p v-else class="text-ui text-muted">
        {{ t('pages.site.overview.notRunning') }}
      </p>
    </section>
  </div>
</template>
