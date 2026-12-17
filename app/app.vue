<script setup lang="ts">
import { en } from '@nuxt/ui/locale'

/*
 * The window: its own title bar on top, the sidebar on the left, the toolbar above the screen, and what is missing on
 * this machine and a newer Shade Desk under the title bar.
 */
const { problems } = useLive()
useHead({ title: 'Shade Desk', htmlAttrs: { lang: useLanguage() }, link: [{ rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' }] })
</script>

<template>
  <UApp :locale="en">
    <div class="flex h-dvh flex-col">
      <TitleBar />
      <UAlert v-if="problems.length" color="error" variant="subtle" icon="i-lucide-circle-exclamation-point" :title="t('app.missing')" class="rounded-none">
        <template #description>
          <p v-for="problem in problems" :key="problem">
            {{ problem }}
          </p>
        </template>
      </UAlert>
      <UpdateOffer />
      <div class="flex min-h-0 flex-1">
        <AppSidebar />
        <div class="flex min-w-0 flex-1 flex-col">
          <AppToolbar />
          <!-- Relative, so what is positioned inside a screen (sr-only texts) is clipped by it, never by the page. One scroller per screen: this one stays put, the screens scroll. -->
          <main class="relative min-h-0 flex-1 overflow-hidden">
            <NuxtPage />
          </main>
        </div>
      </div>
    </div>
    <AppDialog />
    <ConfirmationPrompt />
    <AppPalette />
  </UApp>
</template>
