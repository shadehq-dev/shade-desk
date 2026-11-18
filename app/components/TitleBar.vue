<script setup lang="ts">
// The window's top row, as in Haunt: Desk's mark and name, the search (the command palette), whether the daemon runs,
// and the window's own buttons (on macOS the system's, at the left). Drag the empty space to move the window,
// double-click it to maximise. In a browser (the development bridge) there is no window to move, and no buttons.
const { inApp, mac } = useDesktop()
const palette = useState('palette', () => false)
</script>

<template>
  <!-- Three columns, the outer two as wide as each other, so the search sits in the window's centre whatever is beside it. -->
  <div data-tauri-drag-region class="grid h-10 shrink-0 grid-cols-[1fr_auto_1fr] items-center gap-3 border-b border-default bg-elevated/40 select-none">
    <div data-tauri-drag-region class="flex h-full min-w-0 items-center gap-3 justify-self-stretch" :class="inApp && mac ? 'pl-20' : 'pl-3'">
      <img src="/favicon.svg" alt="" class="pointer-events-none size-4 shrink-0 dark:invert">
      <span data-tauri-drag-region class="-ms-1 truncate text-xs font-semibold text-highlighted">Shade Desk</span>
    </div>
    <UButton
      size="xs"
      color="neutral"
      variant="outline"
      icon="i-lucide-search"
      class="w-56 justify-start px-2.5 text-muted"
      :aria-label="t('TitleBar.searchLabel')"
      @click="palette = true"
    >
      {{ t('TitleBar.search') }}
      <span class="ms-auto flex gap-0.5"><UKbd :value="mac ? 'meta' : 'ctrl'" size="sm" /><UKbd value="K" size="sm" /></span>
    </UButton>
    <div data-tauri-drag-region class="flex h-full items-center justify-end gap-3 justify-self-stretch">
      <DaemonStatus />
      <WindowControls v-if="inApp && !mac" />
      <div v-else class="w-1" />
    </div>
  </div>
</template>
