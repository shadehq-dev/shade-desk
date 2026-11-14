<script setup lang="ts">
import type { Site } from '~/bindings'

// One site on the Sites screen: its name (to its own screen, on the tab it was last on), its state, how far a start
// is or why it failed (with its log), its addresses and folder, and start, stop and restart.
const props = defineProps<{ site: Site }>()
const { link } = useSiteTabs()
const log = computed(() => `/sites/${props.site.name}/logs?process=${failedLog(props.site.message)}`)
</script>

<template>
  <UCard :ui="{ body: 'grid gap-3 sm:p-4' }">
    <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
      <h2 class="text-base font-semibold text-highlighted">
        <ULink :to="link(site.name)" class="text-highlighted hover:underline">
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
      :actions="[{ label: t('SiteCard.showLog'), icon: 'i-lucide-scroll-text', to: log, color: 'neutral', variant: 'outline', size: 'xs' }]"
    />
    <p v-else-if="site.message" class="text-ui text-muted">
      {{ site.message }}
    </p>
    <SiteAddresses :site="site" />
  </UCard>
</template>
