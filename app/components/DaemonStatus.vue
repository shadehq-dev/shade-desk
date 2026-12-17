<script setup lang="ts">
// Whether the daemon runs, in the title bar, with a button to start it when it does not.
const { live } = useLive()
const starting = ref(false)
const toast = useToast()

async function startDaemon(): Promise<void> {
  starting.value = true
  try {
    await desk.startDaemon()
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('DaemonStatus.startFailed'), description: failure(error) })
  } finally {
    starting.value = false
  }
}
</script>

<template>
  <div class="flex items-center gap-2" role="status">
    <UBadge v-if="live.daemon.state === 'running'" color="success" variant="subtle" icon="i-lucide-activity" :label="t('DaemonStatus.running')" />
    <UBadge v-else-if="live.daemon.state === 'connecting'" color="neutral" variant="subtle" icon="i-lucide-loader-circle" :label="t('DaemonStatus.connecting')" :ui="{ leadingIcon: 'animate-spin motion-reduce:animate-none' }" />
    <template v-else>
      <UBadge color="warning" variant="subtle" icon="i-lucide-power-off" :label="t('DaemonStatus.stopped')" />
      <UButton size="xs" icon="i-lucide-power" :label="t('DaemonStatus.start')" :loading="starting" @click="startDaemon" />
    </template>
  </div>
</template>
