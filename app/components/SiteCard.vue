<script setup lang="ts">
import type { Site } from '~/bindings'

// One site on the Sites screen: its name (to its own screen), its state and what it is doing, its addresses and
// folder, and start, stop and restart.
defineProps<{ site: Site }>()
</script>

<template>
  <UCard :ui="{ body: 'grid gap-3 sm:p-4' }">
    <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
      <h2 class="text-base font-semibold text-highlighted">
        <ULink :to="`/sites/${site.name}`" class="hover:underline">
          {{ site.name }}
        </ULink>
      </h2>
      <SiteStateBadge :state="site.state" />
      <SiteButtons :site="site" class="ms-auto" />
    </div>
    <p v-if="site.message" class="text-ui" :class="site.state === 'failed' ? 'text-error' : 'text-muted'">
      {{ site.message }}
    </p>
    <SiteAddresses :site="site" />
  </UCard>
</template>
