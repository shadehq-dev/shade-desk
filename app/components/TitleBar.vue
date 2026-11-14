<script setup lang="ts">
// The window's top row, as in Haunt: Desk's mark and name, and the window's own buttons (on macOS the system's, at
// the left). Drag the empty space to move the window, double-click it to maximise. In a browser (the development
// bridge) there is no window to move, and no buttons.
const { inApp, mac } = useDesktop()
</script>

<template>
  <div data-tauri-drag-region class="flex h-10 shrink-0 items-center border-b border-default bg-elevated/40 select-none" :class="inApp && mac ? 'pl-20' : 'pl-3'">
    <img src="/favicon.svg" alt="" class="pointer-events-none size-4 dark:invert">
    <span data-tauri-drag-region class="ms-2 text-xs font-semibold text-highlighted">Shade Desk</span>
    <div data-tauri-drag-region class="h-full flex-1" />
    <WindowControls v-if="inApp && !mac" />
  </div>
</template>
