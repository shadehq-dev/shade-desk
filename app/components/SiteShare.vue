<script setup lang="ts">
import type { ShareInfo, Site } from '~/bindings'

// A site's share link: switched on while the site runs with a frontend, then its public address, the user and password
// to pass on (the password hidden until shown), and when it ends. The password comes from the daemon on asking; the
// site's state carries only the address.
const props = defineProps<{ site: Site }>()
const info = ref<ShareInfo | null>(null)
const busy = ref(false)
const shown = ref(false)
const toast = useToast()
const failed = (error: unknown) => toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title: t('SiteShare.failed'), description: failure(error) })

const canShare = computed(() => props.site.state === 'running' && !!props.site.frontendUrl)
const until = computed(() => (props.site.share ? new Date(props.site.share.expiresAt).toLocaleString() : ''))

async function load(): Promise<void> {
  if (!props.site.share) {
    info.value = null
    shown.value = false
    return
  }
  try {
    info.value = await desk.shareInfo(props.site.name)
  } catch (error) {
    failed(error)
  }
}
watch(() => [props.site.name, props.site.share?.url], load, { immediate: true })

async function change(on: boolean): Promise<void> {
  busy.value = true
  if (on) toast.add({ color: 'info', icon: 'i-lucide-loader', title: t('SiteShare.opening') })
  try {
    info.value = await desk.share(props.site.name, on)
  } catch (error) {
    failed(error)
  } finally {
    busy.value = false
  }
}

async function copy(text: string, what: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text)
    toast.add({ color: 'success', icon: 'i-lucide-clipboard-check', title: t('SiteShare.copied', { what }) })
  } catch (error) {
    failed(error)
  }
}
</script>

<template>
  <section class="grid grid-cols-1 gap-2" aria-labelledby="share">
    <div class="flex flex-wrap items-center gap-3">
      <h2 id="share" class="text-sm font-semibold text-highlighted">
        {{ t('SiteShare.title') }}
      </h2>
      <USwitch
        class="ms-auto"
        :model-value="!!site.share"
        :loading="busy"
        :disabled="busy || (!site.share && !canShare)"
        :aria-label="t('SiteShare.switch', { site: site.name })"
        aria-describedby="share-hint"
        @update:model-value="(on: boolean) => change(on)"
      />
    </div>
    <p id="share-hint" class="text-ui text-muted">
      {{ canShare || site.share ? t('SiteShare.hint') : t('SiteShare.needsFrontend') }}
    </p>
    <dl v-if="site.share" class="grid grid-cols-[5.5rem_minmax(0,1fr)] items-center gap-x-3 gap-y-1 text-ui">
      <dt class="text-muted">
        {{ t('SiteShare.address') }}
      </dt>
      <dd class="flex min-w-0 items-center gap-1">
        <UButton variant="link" color="neutral" class="min-w-0 p-0 font-mono text-xs font-normal text-default hover:text-highlighted" trailing-icon="i-lucide-external-link" :label="site.share.url" :aria-label="t('SiteShare.open', { site: site.name })" @click="desk.openShare(site.name).catch(failed)" />
        <UButton size="xs" color="neutral" variant="ghost" icon="i-lucide-copy" :aria-label="t('SiteShare.copyAddress')" @click="copy(site.share.url, t('SiteShare.address'))" />
      </dd>
      <template v-if="info">
        <dt class="text-muted">
          {{ t('SiteShare.user') }}
        </dt>
        <dd class="font-mono text-xs text-default">
          {{ info.user }}
        </dd>
        <dt class="text-muted">
          {{ t('SiteShare.password') }}
        </dt>
        <dd class="flex min-w-0 items-center gap-1">
          <span class="truncate font-mono text-xs text-default">{{ shown ? info.password : '••••••••••••' }}</span>
          <UButton size="xs" color="neutral" variant="ghost" :icon="shown ? 'i-lucide-eye-off' : 'i-lucide-eye'" :aria-label="shown ? t('SiteShare.hide') : t('SiteShare.show')" :aria-pressed="shown" @click="shown = !shown" />
          <UButton size="xs" color="neutral" variant="ghost" icon="i-lucide-copy" :aria-label="t('SiteShare.copyPassword')" @click="copy(info.password, t('SiteShare.password'))" />
        </dd>
      </template>
      <dt class="text-muted">
        {{ t('SiteShare.until') }}
      </dt>
      <dd class="text-xs text-default">
        {{ until }}
      </dd>
    </dl>
  </section>
</template>
