<script setup lang="ts">
import type { State } from '~/bindings'

// A site's state in words, coloured, with a spinner while it starts or restarts: the word carries it, never the colour alone.
const props = defineProps<{ state: State }>()
const colors = { running: 'success', starting: 'warning', restarting: 'warning', failed: 'error', stopped: 'neutral' } as const
const icons = { running: 'i-lucide-circle-check', starting: 'i-lucide-loader-circle', restarting: 'i-lucide-loader-circle', failed: 'i-lucide-circle-x', stopped: 'i-lucide-circle-pause' } as const
</script>

<template>
  <UBadge
    :color="colors[props.state]"
    variant="subtle"
    :label="t(`SiteStateBadge.${props.state}`)"
    :icon="icons[props.state]"
    :ui="{ leadingIcon: props.state === 'starting' || props.state === 'restarting' ? 'animate-spin motion-reduce:animate-none' : '' }"
  />
</template>
