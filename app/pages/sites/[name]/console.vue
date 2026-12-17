<script setup lang="ts">
import type { ConsoleAnswer, Site } from '~/bindings'

// SHADE's console on a site: Health (doctor's checks, run again each time the site starts, with Apply migrations beside
// a failed migrations check), then its commands as buttons and two small forms, each answer shown readably below. A
// token made here is taken out of the answer and shown once, never kept.
const props = defineProps<{ site: Site }>()
const toast = useToast()
const dialog = useDialog()

const busy = ref<string | null>(null)
const health = ref<ConsoleAnswer | null>(null)
const healthFailed = ref<string | null>(null)
const answers = ref<ConsoleAnswer[]>([])
const SCROLLBACK = 20
const token = ref<string | null>(null)
const ready = computed(() => props.site.state === 'running')

interface Check { name: string, status: string }
const migrationsFailed = computed(() => {
  if (!health.value?.json) return false
  const checks = (JSON.parse(health.value.json) as { checks?: Check[] }).checks ?? []
  return checks.some(check => check.name === 'migrations' && check.status === 'failed')
})

async function run(command: string, args: string[] = [], input: string | null = null, typed = ''): Promise<ConsoleAnswer | null> {
  busy.value = command
  try {
    return await desk.console(props.site.name, command, args, input, typed)
  } catch (error) {
    toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('pages.site.console.failed', { command }), description: failure(error) })
    return null
  } finally {
    busy.value = null
  }
}

async function checkHealth(): Promise<void> {
  if (!ready.value) return
  healthFailed.value = null
  busy.value = 'doctor'
  try {
    health.value = await desk.console(props.site.name, 'doctor', [], null, '')
  } catch (error) {
    healthFailed.value = failure(error)
  } finally {
    busy.value = null
  }
}
onMounted(checkHealth)
watch(() => props.site.state, (state, before) => {
  if (state === 'running' && before !== 'running') void checkHealth()
})

async function show(command: string, args: string[] = [], input: string | null = null, typed = ''): Promise<boolean> {
  const said = await run(command, args, input, typed)
  if (!said) return false
  answers.value = [...answers.value.slice(-(SCROLLBACK - 1)), said]
  if (!said.ok) toast.add({ color: 'warning', icon: 'i-lucide-triangle-exclamation-point', title: t('pages.site.console.notOk', { command }) })
  return said.ok
}

async function migrate(): Promise<void> {
  const yes = await dialog.confirm({
    title: t('pages.site.console.migrateTitle', { site: props.site.name }),
    description: t('pages.site.console.migrateDescription'),
    confirm: t('pages.site.console.migrateConfirm')
  })
  if (!yes) return
  if (await show('migrate')) await checkHealth()
}

async function rotate(): Promise<void> {
  const site = props.site.name
  const typed = await dialog.prompt({
    title: t('pages.site.console.rotateTitle', { site }),
    description: t('pages.site.console.rotateDescription', { site }),
    input: { label: t('pages.site.console.rotateInput', { site }), value: '', placeholder: site, match: site },
    confirm: t('pages.site.console.rotateConfirm')
  })
  if (typed) await show('rotate-secrets', [], null, typed.text)
}

// Making a member: an admin or editor has a password, an AI account none.
const ROLES = ['admin', 'editor', 'ai'] as const
const member = reactive({ email: '', name: '', role: 'editor' as (typeof ROLES)[number], password: '' })
const roles = computed(() => ROLES.map(role => ({ label: t(`pages.site.console.roles.${role}`), value: role })))
async function makeMember(): Promise<void> {
  const args = ['--email', member.email.trim(), '--name', member.name.trim(), '--role', member.role]
  const input = member.role === 'ai' ? null : member.password
  if (await show('create-member', args, input)) {
    member.password = ''
    toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('pages.site.console.memberMade', { email: member.email.trim() }) })
  }
}

// Making a token: its kind from SHADE's list; a data token's collections, an automation token's actions.
const KINDS = ['build', 'read', 'mcp', 'data', 'automation'] as const
const tokenForm = reactive({ email: 'admin@example.org', kind: 'read' as (typeof KINDS)[number], name: '', expires: '', grants: [] as string[], actions: [] as string[] })
const kinds = computed(() => KINDS.map(kind => ({ label: t(`pages.site.console.kinds.${kind}`), value: kind })))
async function makeToken(): Promise<void> {
  const args = ['--email', tokenForm.email.trim(), '--kind', tokenForm.kind, '--name', tokenForm.name.trim()]
  if (tokenForm.expires) args.push('--expires', tokenForm.expires)
  if (tokenForm.kind === 'data') for (const grant of tokenForm.grants) args.push('--grant', grant)
  if (tokenForm.kind === 'automation') for (const action of tokenForm.actions) args.push('--action', action)
  const said = await run('create-token', args)
  if (!said) return
  // The token is shown once, on its own; the answer keeps the rest.
  if (said.json) {
    const { token: made, ...rest } = JSON.parse(said.json) as { token?: string }
    token.value = typeof made === 'string' ? made : null
    said.json = JSON.stringify(rest)
  }
  answers.value = [...answers.value.slice(-(SCROLLBACK - 1)), said]
  if (said.ok) tokenForm.name = ''
}
async function copyToken(): Promise<void> {
  if (!token.value) return
  await navigator.clipboard.writeText(token.value)
  toast.add({ color: 'success', icon: 'i-lucide-clipboard-check', title: t('pages.site.console.copied') })
}
</script>

<template>
  <div class="grid grid-cols-1 gap-6 p-4">
    <p v-if="!ready" class="text-ui text-muted">
      {{ t('pages.site.console.notRunning') }}
    </p>

    <section class="grid grid-cols-1 gap-3" aria-labelledby="console-health">
      <div class="flex flex-wrap items-center gap-2">
        <h2 id="console-health" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.console.health') }}
        </h2>
        <UButton
          v-if="migrationsFailed"
          size="sm"
          icon="i-lucide-database-zap"
          :label="t('pages.site.console.migrate')"
          :loading="busy === 'migrate'"
          :disabled="!ready || busy !== null"
          @click="migrate"
        />
        <UButton
          class="ms-auto"
          size="sm"
          color="neutral"
          variant="outline"
          icon="i-lucide-refresh-cw"
          :label="t('pages.site.console.runAgain')"
          :loading="busy === 'doctor'"
          :disabled="!ready || busy !== null"
          @click="checkHealth"
        />
      </div>
      <p v-if="healthFailed" class="text-ui text-error">
        {{ healthFailed }}
      </p>
      <ConsoleResult v-else-if="health" :answer="health" />
      <p v-else-if="ready" class="text-ui text-muted">
        {{ t('pages.site.console.checking') }}
      </p>
    </section>

    <section class="grid grid-cols-1 gap-3" aria-labelledby="console-commands">
      <h2 id="console-commands" class="text-sm font-semibold text-highlighted">
        {{ t('pages.site.console.commands') }}
      </h2>
      <div class="flex flex-wrap gap-2">
        <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-activity" :label="t('pages.site.console.status')" :loading="busy === 'status'" :disabled="!ready || busy !== null" @click="show('status')" />
        <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-stethoscope" :label="t('pages.site.console.doctor')" :loading="busy === 'doctor'" :disabled="!ready || busy !== null" @click="show('doctor')" />
        <UButton size="sm" color="neutral" variant="outline" icon="i-lucide-database-zap" :label="t('pages.site.console.migrate')" :loading="busy === 'migrate'" :disabled="busy !== null" @click="migrate" />
        <UButton size="sm" color="error" variant="outline" icon="i-lucide-key-round" :label="t('pages.site.console.rotate')" :loading="busy === 'rotate-secrets'" :disabled="busy !== null" @click="rotate" />
      </div>
      <p class="text-ui text-muted">
        {{ t('pages.site.console.commandsHint') }}
      </p>

      <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
        <form class="grid content-start gap-2 rounded-md border border-default p-3" aria-labelledby="console-member" @submit.prevent="makeMember">
          <h3 id="console-member" class="text-sm font-semibold text-highlighted">
            {{ t('pages.site.console.memberTitle') }}
          </h3>
          <UFormField :label="t('pages.site.console.email')" required>
            <UInput v-model="member.email" type="email" required autocomplete="off" class="w-full" />
          </UFormField>
          <UFormField :label="t('pages.site.console.name')" required>
            <UInput v-model="member.name" required autocomplete="off" class="w-full" />
          </UFormField>
          <UFormField :label="t('pages.site.console.role')">
            <USelect v-model="member.role" :items="roles" class="w-full" />
          </UFormField>
          <UFormField v-if="member.role !== 'ai'" :label="t('pages.site.console.password')" :help="t('pages.site.console.passwordHint')" required>
            <UInput v-model="member.password" type="password" required autocomplete="new-password" class="w-full" />
          </UFormField>
          <p v-else class="text-ui text-muted">
            {{ t('pages.site.console.aiHint') }}
          </p>
          <UButton type="submit" size="sm" class="justify-self-start" icon="i-lucide-user-plus" :label="t('pages.site.console.memberMake')" :loading="busy === 'create-member'" :disabled="!ready || busy !== null" />
        </form>

        <form class="grid content-start gap-2 rounded-md border border-default p-3" aria-labelledby="console-token" @submit.prevent="makeToken">
          <h3 id="console-token" class="text-sm font-semibold text-highlighted">
            {{ t('pages.site.console.tokenTitle') }}
          </h3>
          <UFormField :label="t('pages.site.console.tokenEmail')" required>
            <UInput v-model="tokenForm.email" type="email" required autocomplete="off" class="w-full" />
          </UFormField>
          <UFormField :label="t('pages.site.console.kind')">
            <USelect v-model="tokenForm.kind" :items="kinds" class="w-full" />
          </UFormField>
          <UFormField :label="t('pages.site.console.tokenName')" required>
            <UInput v-model="tokenForm.name" required autocomplete="off" class="w-full" />
          </UFormField>
          <UFormField :label="t('pages.site.console.expires')" :help="t('pages.site.console.expiresHint')" :required="tokenForm.kind === 'automation'">
            <UInput v-model="tokenForm.expires" type="date" :required="tokenForm.kind === 'automation'" class="w-full" />
          </UFormField>
          <UFormField v-if="tokenForm.kind === 'data'" :label="t('pages.site.console.grants')" :help="t('pages.site.console.grantsHint')">
            <UInputTags v-model="tokenForm.grants" class="w-full" />
          </UFormField>
          <UFormField v-if="tokenForm.kind === 'automation'" :label="t('pages.site.console.actions')" :help="t('pages.site.console.actionsHint')">
            <UInputTags v-model="tokenForm.actions" class="w-full" />
          </UFormField>
          <UButton type="submit" size="sm" class="justify-self-start" icon="i-lucide-key" :label="t('pages.site.console.tokenMake')" :loading="busy === 'create-token'" :disabled="!ready || busy !== null" />
        </form>
      </div>
    </section>

    <UAlert
      v-if="token"
      color="warning"
      variant="subtle"
      icon="i-lucide-key-round"
      :title="t('pages.site.console.tokenOnce')"
      :description="t('pages.site.console.tokenOnceHint')"
    >
      <template #actions>
        <code class="w-full overflow-x-auto rounded-sm border border-default px-2 py-1 font-mono text-label">{{ token }}</code>
        <UButton size="sm" icon="i-lucide-clipboard" :label="t('pages.site.console.copy')" @click="copyToken" />
        <UButton size="sm" color="neutral" variant="outline" :label="t('pages.site.console.done')" @click="token = null" />
      </template>
    </UAlert>

    <section v-if="answers.length" class="grid grid-cols-1 gap-2" aria-labelledby="console-answer">
      <div class="flex items-center gap-2">
        <h2 id="console-answer" class="text-sm font-semibold text-highlighted">
          {{ t('pages.site.console.answers') }}
        </h2>
        <UButton class="ms-auto" size="xs" color="neutral" variant="outline" icon="i-lucide-eraser" :label="t('pages.site.console.clearAnswers')" @click="answers = []" />
      </div>
      <div class="grid grid-cols-1 gap-3" aria-live="polite">
        <div v-for="(one, index) in answers" :key="`${one.command}-${index}`" class="overflow-hidden rounded-md border border-default bg-muted">
          <p class="border-b border-default px-3 py-1.5 font-mono text-label text-muted">
            <span class="text-success" aria-hidden="true">❯</span> shade {{ one.command }}
          </p>
          <div class="p-3">
            <ConsoleResult :answer="one" />
          </div>
        </div>
      </div>
    </section>
  </div>
</template>
