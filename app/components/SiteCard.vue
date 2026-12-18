<script setup lang="ts">
import type { Site } from '~/bindings'

// One site on the Sites screen: its name (to its own screen, on the tab it was last on), its state, how far a start
// is or why it failed (with its log), its addresses and folder, and start, stop and restart.
const props = defineProps<{ site: Site }>()
const { link } = useSiteTabs()
const { startedAt, workingStep } = useLive()
const { run } = useSiteActions()
const log = computed(() => `/sites/${props.site.name}/logs?process=${failedLog(props.site.message)}`)
// What a site being taken apart is at right now, as a label.
const working = computed(() => workingStep(props.site.name))

// A one-line summary under the addresses: how many processes run and which services are on, plus how long it has run.
const now = ref(Date.now())
const timer = setInterval(() => { now.value = Date.now() }, 1000)
onBeforeUnmount(() => clearInterval(timer))
const summary = computed(() => {
  const parts: string[] = []
  if (props.site.state === 'running') {
    parts.push(t('SiteCard.processes', { count: props.site.processes.length }))
    const since = startedAt.value[props.site.name]
    if (since) {
      const seconds = Math.max(0, Math.round((now.value - since) / 1000))
      const time = seconds < 60 ? t('StartProgress.seconds', { count: seconds }) : t('StartProgress.minutes', { minutes: Math.floor(seconds / 60), seconds: String(seconds % 60).padStart(2, '0') })
      parts.push(t('SiteCard.runningFor', { time }))
    }
  }
  if (props.site.services.length) parts.push(props.site.services.join(', '))
  return parts.join(' · ')
})
</script>

<template>
  <UCard :ui="{ body: 'grid gap-3 sm:p-4' }">
    <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
      <h2 class="text-base font-semibold text-highlighted">
        <ULink :to="link(site.name, site.mode)" class="text-highlighted hover:underline">
          {{ site.name }}
        </ULink>
      </h2>
      <SiteStateBadge :state="site.state" />
      <SiteButtons :site="site" class="ms-auto" />
    </div>
    <StartProgress v-if="site.state === 'starting'" :site="site" />
    <UAlert
      v-else-if="site.state === 'failed'"
      color="error"
      variant="subtle"
      icon="i-lucide-circle-x"
      :title="t('SiteCard.failed')"
      :description="site.message ?? undefined"
      :actions="[{ label: t('SiteCard.showLog'), icon: 'i-lucide-scroll-text', to: log, color: 'neutral', variant: 'outline', size: 'xs' }, { label: t('SiteCard.tryAgain'), icon: 'i-lucide-rotate-cw', color: 'primary', variant: 'solid', size: 'xs', onClick: () => run(site.name, 'up') }]"
    />
    <p v-else-if="site.message" class="text-ui text-muted">
      {{ site.message }}
    </p>
    <SiteAddresses :site="site" />
    <p v-if="working" class="flex items-center gap-1.5 text-label text-muted" aria-live="polite">
      <UIcon name="i-lucide-loader-circle" class="size-3.5 animate-spin motion-reduce:animate-none" aria-hidden="true" />
      {{ working }}…
    </p>
    <p v-else-if="summary" class="text-label text-muted">
      {{ summary }}
    </p>
  </UCard>
</template>
