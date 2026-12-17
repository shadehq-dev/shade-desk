<script setup lang="ts">
import type { Site } from '~/bindings'

// Start, or stop and restart, a site: on the Sites screen and on the site's own.
const props = defineProps<{ site: Site }>()
const { busy, run } = useSiteActions()
const doing = computed(() => busy.value[props.site.name])
const up = computed(() => props.site.state === 'running' || props.site.state === 'starting' || props.site.state === 'restarting')
</script>

<template>
  <div class="flex flex-wrap gap-2">
    <UButton
      v-if="!up"
      icon="i-lucide-play"
      :label="t('SiteButtons.start')"
      :aria-label="t('SiteButtons.startSite', { site: site.name })"
      :loading="doing === 'up'"
      :disabled="!!doing"
      @click="run(site.name, 'up')"
    />
    <template v-else>
      <UButton
        icon="i-lucide-rotate-cw"
        color="neutral"
        variant="outline"
        :label="t('SiteButtons.restart')"
        :aria-label="t('SiteButtons.restartSite', { site: site.name })"
        :loading="doing === 'restart'"
        :disabled="!!doing || site.state !== 'running'"
        @click="run(site.name, 'restart')"
      />
      <UButton
        icon="i-lucide-square"
        color="neutral"
        variant="outline"
        :label="t('SiteButtons.stop')"
        :aria-label="t('SiteButtons.stopSite', { site: site.name })"
        :loading="doing === 'down'"
        :disabled="!!doing"
        @click="run(site.name, 'down')"
      />
    </template>
  </div>
</template>
