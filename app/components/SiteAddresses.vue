<script setup lang="ts">
import type { Site } from '~/bindings'

// A site's addresses, each opened in the developer's browser, and its folder: one tone, the labels one width, so the
// cards line up.
defineProps<{ site: Site }>()
const { open } = useSiteActions()
const address = 'p-0 font-mono text-xs font-normal text-default hover:text-highlighted'
</script>

<template>
  <dl class="grid grid-cols-[5.5rem_minmax(0,1fr)] items-center gap-x-3 gap-y-1 text-ui">
    <template v-if="site.frontendUrl">
      <dt class="text-muted">
        {{ t('SiteAddresses.frontend') }}
      </dt>
      <dd class="min-w-0">
        <UButton variant="link" color="neutral" :class="address" trailing-icon="i-lucide-external-link" :label="site.frontendUrl" :aria-label="t('SiteAddresses.openFrontend', { site: site.name })" @click="open(site.name, false)" />
      </dd>
    </template>
    <dt class="text-muted">
      {{ t('SiteAddresses.admin') }}
    </dt>
    <dd class="min-w-0">
      <UButton variant="link" color="neutral" :class="address" trailing-icon="i-lucide-external-link" :label="site.adminUrl" :aria-label="t('SiteAddresses.openAdmin', { site: site.name })" @click="open(site.name, true)" />
    </dd>
    <template v-if="site.mailUrl">
      <dt class="text-muted">
        {{ t('SiteAddresses.mail') }}
      </dt>
      <dd class="min-w-0">
        <UButton variant="link" color="neutral" :class="address" trailing-icon="i-lucide-mail" :label="site.mailUrl" :aria-label="t('SiteAddresses.openMail', { site: site.name })" :to="`/sites/${site.name}/mail`" />
      </dd>
    </template>
    <dt class="text-muted">
      {{ t('SiteAddresses.folder') }}
    </dt>
    <dd class="truncate font-mono text-xs text-default" :title="site.folder">
      {{ site.folder }}
    </dd>
  </dl>
</template>
