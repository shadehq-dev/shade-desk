<script setup lang="ts">
// A newer Shade Desk, under the title bar: installed only when chosen here. Later hides it until the next start.
const { available, dismissed, installing, lookAtStart, install } = useUpdate()
onMounted(lookAtStart)
</script>

<template>
  <UAlert
    v-if="available && !dismissed"
    color="info"
    variant="subtle"
    icon="i-lucide-circle-arrow-up"
    :title="t('UpdateOffer.title', { version: available.version })"
    :description="t('UpdateOffer.what')"
    class="rounded-none"
    :actions="[
      { label: t('UpdateOffer.install'), color: 'info', variant: 'solid', loading: installing, onClick: install },
      { label: t('UpdateOffer.later'), color: 'neutral', variant: 'ghost', disabled: installing, onClick: () => { dismissed = true } }
    ]"
    orientation="horizontal"
  />
</template>
