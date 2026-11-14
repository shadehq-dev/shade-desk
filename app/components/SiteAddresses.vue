<script setup lang="ts">
import type { Site } from '~/bindings'

// A site's addresses, each opened in the developer's browser, and its folder.
defineProps<{ site: Site }>()
const { open } = useSiteActions()
</script>

<template>
  <dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 text-ui">
    <template v-if="site.frontendUrl">
      <dt class="text-muted">
        {{ t('SiteAddresses.frontend') }}
      </dt>
      <dd>
        <UButton variant="link" color="neutral" class="p-0 font-mono" trailing-icon="i-lucide-external-link" :label="site.frontendUrl" :aria-label="t('SiteAddresses.openFrontend', { site: site.name })" @click="open(site.name, false)" />
      </dd>
    </template>
    <dt class="text-muted">
      {{ t('SiteAddresses.admin') }}
    </dt>
    <dd>
      <UButton variant="link" color="neutral" class="p-0 font-mono" trailing-icon="i-lucide-external-link" :label="site.adminUrl" :aria-label="t('SiteAddresses.openAdmin', { site: site.name })" @click="open(site.name, true)" />
    </dd>
    <dt class="text-muted">
      {{ t('SiteAddresses.folder') }}
    </dt>
    <dd class="truncate font-mono" :title="site.folder">
      {{ site.folder }}
    </dd>
  </dl>
</template>
