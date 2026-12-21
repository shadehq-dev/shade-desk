<script setup lang="ts">
import type { Site } from '~/bindings'

// How far a starting site is: the steps the daemon goes through (its message names the one it is at), each done,
// current or to come, and how long it has been starting.
const props = defineProps<{ site: Site }>()
const { startedAt } = useLive()

const steps = computed(() => [
  { message: 'preparing the database', label: t('StartProgress.database') },
  { message: 'starting the API', label: t('StartProgress.api') },
  { message: 'starting the dash', label: t('StartProgress.dash') },
  { message: 'creating the owner account', label: t('StartProgress.owner') },
  { message: 'adding the sample site', label: t('StartProgress.sample') },
  ...props.site.frontendUrl ? [{ message: 'starting the frontend', label: t('StartProgress.frontend') }] : []
])
const at = computed(() => Math.max(0, steps.value.findIndex(step => step.message === props.site.message)))

const now = ref(Date.now())
const timer = setInterval(() => { now.value = Date.now() }, 1000)
onBeforeUnmount(() => clearInterval(timer))
const elapsed = computed(() => {
  const since = startedAt.value[props.site.name]
  if (!since) return ''
  const seconds = Math.max(0, Math.round((now.value - since) / 1000))
  return seconds < 60 ? t('StartProgress.seconds', { count: seconds }) : t('StartProgress.minutes', { minutes: Math.floor(seconds / 60), seconds: String(seconds % 60).padStart(2, '0') })
})
</script>

<template>
  <div class="grid gap-1.5">
    <ol class="flex flex-wrap gap-x-4 gap-y-1 text-ui" :aria-label="t('StartProgress.label', { site: site.name })">
      <li v-for="(step, index) in steps" :key="step.message" class="flex items-center gap-1.5" :class="index < at ? 'text-muted' : index === at ? 'text-highlighted' : 'text-dimmed'" :aria-current="index === at ? 'step' : undefined">
        <UIcon
          :name="index < at ? 'i-lucide-circle-check' : index === at ? 'i-lucide-loader-circle' : 'i-lucide-circle'"
          class="size-3.5"
          :class="[index < at ? 'text-success' : '', index === at ? 'animate-spin motion-reduce:animate-none' : '']"
        />
        {{ step.label }}
      </li>
    </ol>
    <p v-if="elapsed" class="text-label text-muted">
      {{ t('StartProgress.elapsed', { time: elapsed }) }}
    </p>
  </div>
</template>
