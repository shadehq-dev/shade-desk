<script setup lang="ts">
import type { Site } from '~/bindings'

// The site's Mailpit inbox in Desk: Mailpit's own page in a frame, through the .localhost proxy, so what the site sent
// is read beside it. The frame may run Mailpit's scripts but never moves Desk's window elsewhere.
const props = defineProps<{ site: Site }>()
const toast = useToast()
const frame = ref<HTMLIFrameElement | null>(null)
const ready = computed(() => !!props.site.mailUrl && props.site.state === 'running')

function reload(): void {
  if (frame.value && props.site.mailUrl) frame.value.src = props.site.mailUrl
}

async function openOutside(): Promise<void> {
  try {
    await desk.openService(props.site.name, 'mail')
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.mail.failed'), description: failure(error) })
  }
}
</script>

<template>
  <div class="flex h-full min-h-0 flex-col gap-2 p-4">
    <p v-if="!site.mailUrl" class="text-ui text-muted">
      {{ t('pages.site.mail.off') }}
      <NuxtLink :to="`/sites/${site.name}/services`" class="text-primary underline">
        {{ t('pages.site.mail.toServices') }}
      </NuxtLink>
    </p>
    <p v-else-if="site.state !== 'running'" class="text-ui text-muted">
      {{ t('pages.site.mail.notRunning', { site: site.name }) }}
    </p>
    <template v-if="ready">
      <div class="flex flex-wrap items-center gap-2">
        <p class="min-w-0 flex-1 text-ui text-muted">
          {{ t('pages.site.mail.intro') }}
        </p>
        <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-refresh-cw" :label="t('pages.site.mail.reload')" @click="reload" />
        <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-external-link" :label="t('pages.site.mail.open')" @click="openOutside" />
      </div>
      <iframe
        ref="frame"
        :src="site.mailUrl ?? undefined"
        :title="t('pages.site.mail.frame', { site: site.name })"
        class="min-h-0 w-full flex-1 rounded-md border border-default bg-white"
        sandbox="allow-scripts allow-same-origin allow-forms allow-popups allow-downloads"
        referrerpolicy="no-referrer"
      />
    </template>
  </div>
</template>
