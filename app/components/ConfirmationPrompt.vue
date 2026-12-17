<script setup lang="ts">
// An agent's migrate, restore or reset held by the daemon until the developer says yes here (plans/d3-plan-2026-11-14.md,
// section 5): the oldest one waiting, with what it will do; the site's name typed confirms it, Refuse (or closing)
// says no. The agent's call waits at most two minutes, then it is refused by itself and this goes away.
const { live } = useLive()
const toast = useToast()
const asked = computed(() => live.value.confirmations[0] ?? null)
const typed = ref('')
const busy = ref(false)
watch(() => asked.value?.id, () => { typed.value = '' })

const open = computed({
  get: () => !!asked.value,
  set: (value) => { if (!value) void answer(null) }
})

async function answer(name: string | null): Promise<void> {
  const confirmation = asked.value
  if (!confirmation || busy.value) return
  if (name !== null && name.trim() !== confirmation.site) return
  busy.value = true
  try {
    await desk.answerConfirmation(confirmation.id, name)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('ConfirmationPrompt.failed'), description: failure(error) })
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <UModal
    v-model:open="open"
    :title="asked ? t('ConfirmationPrompt.title', { action: asked.action, site: asked.site }) : ''"
    :description="asked?.what"
  >
    <template v-if="asked" #body>
      <form class="grid gap-3" @submit.prevent="answer(typed)">
        <p class="text-ui text-muted">
          {{ t('ConfirmationPrompt.hint') }}
        </p>
        <UFormField :label="t('ConfirmationPrompt.type', { site: asked.site })">
          <UInput v-model="typed" :placeholder="asked.site" class="w-full" :ui="{ base: 'font-mono' }" autocomplete="off" autofocus />
        </UFormField>
      </form>
    </template>
    <template #footer>
      <div class="flex w-full flex-wrap justify-end gap-2">
        <UButton :label="t('ConfirmationPrompt.refuse')" color="neutral" variant="ghost" :disabled="busy" @click="answer(null)" />
        <UButton
          :label="t('ConfirmationPrompt.confirm', { action: asked?.action ?? '' })"
          color="error"
          variant="soft"
          :loading="busy"
          :disabled="!asked || typed.trim() !== asked.site"
          @click="answer(typed)"
        />
      </div>
    </template>
  </UModal>
</template>
