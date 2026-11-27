<script setup lang="ts">
import type { TableColumn } from '@nuxt/ui'
import type { Process, Site } from '~/bindings'

// A site's overview: why it failed or what it is doing, its addresses and folder, where its checkout stands in git,
// and its processes with their ports.
const props = defineProps<{ site: Site }>()
const columns: TableColumn<Process>[] = [
  { accessorKey: 'name', header: t('pages.site.overview.process') },
  { accessorKey: 'port', header: t('pages.site.overview.port') },
  { accessorKey: 'pid', header: t('pages.site.overview.pid') }
]
const failed = computed(() => props.site.state === 'failed')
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
      :actions="failed ? [{ label: t('SiteCard.showLog'), icon: 'i-lucide-scroll-text', to: `/sites/${site.name}/logs?process=${failedLog(site.message)}`, color: 'neutral', variant: 'outline', size: 'xs' }] : undefined"
    />
    <section class="grid grid-cols-1 gap-2" aria-labelledby="addresses">
      <h2 id="addresses" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.overview.addresses') }}
      </h2>
      <SiteAddresses :site="site" />
    </section>
    <SiteGit :site="site" />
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
