<script setup lang="ts">
// The Sites screen: every site the daemon knows, each with its state, addresses and folder, to start and stop. While
// the daemon is not running there is nothing to show but that; with no sites, how to add one.
definePageMeta({ title: 'pages.index.title' })
const { live } = useLive()
</script>

<template>
  <div class="grid gap-3 p-4">
    <UEmpty
      v-if="live.daemon.state === 'connecting'"
      icon="i-lucide-loader-circle"
      :title="t('pages.index.connecting')"
      :ui="{ avatar: 'animate-spin motion-reduce:animate-none' }"
    />
    <UEmpty
      v-else-if="live.daemon.state === 'stopped'"
      icon="i-lucide-power-off"
      :title="t('pages.index.stopped')"
      :description="live.daemon.problem ?? t('pages.index.stoppedHint')"
    />
    <UEmpty
      v-else-if="!live.sites.length"
      icon="i-lucide-server"
      :title="t('pages.index.empty')"
    >
      <template #description>
        {{ t('pages.index.emptyHint') }}
        <code class="mt-2 block font-mono text-highlighted">shade-desk add ../shade-workspace --name workspace</code>
      </template>
    </UEmpty>
    <ul v-else class="grid gap-3" :aria-label="t('pages.index.title')">
      <li v-for="site in live.sites" :key="site.name">
        <SiteCard :site="site" />
      </li>
    </ul>
  </div>
</template>
