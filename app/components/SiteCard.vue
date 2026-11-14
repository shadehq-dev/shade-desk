<script setup lang="ts">
import type { Site } from '~/bindings'

// One site on the Sites screen: its state and what it is doing, its addresses (opened in the browser), its folder,
// and start, stop and restart.
const props = defineProps<{ site: Site }>()
const { busy, run, open } = useSiteActions()
const doing = computed(() => busy.value[props.site.name])
const up = computed(() => props.site.state === 'running' || props.site.state === 'starting')
</script>

<template>
  <UCard :ui="{ body: 'grid gap-3 sm:p-4' }">
    <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
      <h2 class="text-base font-semibold text-highlighted">
        {{ site.name }}
      </h2>
      <SiteStateBadge :state="site.state" />
      <div class="ms-auto flex flex-wrap gap-2">
        <UButton
          v-if="!up"
          icon="i-lucide-play"
          :label="t('SiteCard.start')"
          :aria-label="t('SiteCard.startSite', { site: site.name })"
          :loading="doing === 'up'"
          :disabled="!!doing"
          @click="run(site.name, 'up')"
        />
        <template v-else>
          <UButton
            icon="i-lucide-rotate-cw"
            color="neutral"
            variant="outline"
            :label="t('SiteCard.restart')"
            :aria-label="t('SiteCard.restartSite', { site: site.name })"
            :loading="doing === 'restart'"
            :disabled="!!doing || site.state !== 'running'"
            @click="run(site.name, 'restart')"
          />
          <UButton
            icon="i-lucide-square"
            color="neutral"
            variant="outline"
            :label="t('SiteCard.stop')"
            :aria-label="t('SiteCard.stopSite', { site: site.name })"
            :loading="doing === 'down'"
            :disabled="!!doing"
            @click="run(site.name, 'down')"
          />
        </template>
      </div>
    </div>
    <p v-if="site.message" class="text-ui" :class="site.state === 'failed' ? 'text-error' : 'text-muted'">
      {{ site.message }}
    </p>
    <dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 text-ui">
      <template v-if="site.frontendUrl">
        <dt class="text-muted">
          {{ t('SiteCard.frontend') }}
        </dt>
        <dd>
          <UButton variant="link" color="neutral" class="p-0 font-mono" trailing-icon="i-lucide-external-link" :label="site.frontendUrl" :aria-label="t('SiteCard.openFrontend', { site: site.name })" @click="open(site.name, false)" />
        </dd>
      </template>
      <dt class="text-muted">
        {{ t('SiteCard.admin') }}
      </dt>
      <dd>
        <UButton variant="link" color="neutral" class="p-0 font-mono" trailing-icon="i-lucide-external-link" :label="site.adminUrl" :aria-label="t('SiteCard.openAdmin', { site: site.name })" @click="open(site.name, true)" />
      </dd>
      <dt class="text-muted">
        {{ t('SiteCard.folder') }}
      </dt>
      <dd class="truncate font-mono" :title="site.folder">
        {{ site.folder }}
      </dd>
    </dl>
  </UCard>
</template>
