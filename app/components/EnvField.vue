<script setup lang="ts">
import type { EnvVariable } from '~/bindings'

// One variable's field in the .env editor: its value to edit, a secret's as a password field with Show (its value from
// the daemon, hidden again after a few seconds), and Take out for a variable the file sets. A value on several lines (a
// PEM key) is shown as it is, with a note to change it in an editor: one line of input would lose its line ends.
const props = defineProps<{
  id: string
  variable: EnvVariable
  /** The value to edit: the developer's change, else the file's (empty for a secret). */
  value: string
  isSet: boolean
  /** A secret's value while it is shown. */
  shown: string | null
  edited: boolean
}>()
const emit = defineEmits<{ edit: [value: string], show: [], hide: [], takeOut: [] }>()
const placeholder = computed(() => {
  if (!props.isSet) return t('EnvField.notSet')
  return props.variable.secret && !props.edited ? t('EnvField.secretSet') : ''
})
const readOnly = computed(() => props.variable.multiline && props.isSet && !props.edited)
</script>

<template>
  <div class="flex flex-wrap items-center gap-2">
    <pre
      v-if="readOnly"
      :id="id"
      tabindex="0"
      class="min-w-0 flex-1 overflow-x-auto rounded-sm border border-default px-2 py-1 font-mono text-label"
      aria-live="polite"
    >{{ variable.secret ? (shown ?? '••••••••') : value }}</pre>
    <code
      v-else-if="shown !== null && !edited"
      :id="id"
      class="min-w-0 flex-1 overflow-x-auto rounded-sm border border-default px-2 py-1 font-mono text-label"
      aria-live="polite"
    >{{ shown }}</code>
    <UInput
      v-else
      :id="id"
      :model-value="value"
      :type="variable.secret ? 'password' : 'text'"
      :placeholder="placeholder"
      autocomplete="off"
      spellcheck="false"
      class="min-w-0 flex-1 font-mono"
      @update:model-value="emit('edit', String($event ?? ''))"
    />
    <UButton
      v-if="variable.secret && variable.set && isSet && !edited"
      size="sm"
      color="neutral"
      variant="outline"
      :icon="shown !== null ? 'i-lucide-eye-off' : 'i-lucide-eye'"
      :label="shown !== null ? t('EnvField.hide') : t('EnvField.show')"
      :aria-label="shown !== null ? t('EnvField.hideNamed', { name: variable.name }) : t('EnvField.showNamed', { name: variable.name })"
      @click="shown !== null ? emit('hide') : emit('show')"
    />
    <UButton
      v-if="isSet"
      size="sm"
      color="neutral"
      variant="ghost"
      icon="i-lucide-x"
      :label="t('EnvField.takeOut')"
      :aria-label="t('EnvField.takeOutNamed', { name: variable.name })"
      @click="emit('takeOut')"
    />
    <p v-if="readOnly" class="w-full text-ui text-muted">
      {{ t('EnvField.multiline') }}
    </p>
  </div>
</template>
