<script setup lang="ts">
import type { Git, Site } from '~/bindings'

// Where a site's checkout stands in git, read when the overview opens and on asking: its branch and commit, how far
// ahead of and behind its upstream, what is not committed, and the submodules not checked out as pinned. Asking
// fetches the remotes first, so the ahead and behind are against the remote now; without a network the last fetch's
// state is read and the fetch's error shown.
const props = defineProps<{ site: Site }>()
const git = ref<Git | null>(null)
const problem = ref<string | null>(null)
const reading = ref(false)

async function load(fetch = false): Promise<void> {
  reading.value = true
  try {
    git.value = fetch ? await desk.fetchGit(props.site.name) : await desk.git(props.site.name)
    problem.value = null
  } catch (error) {
    if (!fetch) {
      git.value = null
      problem.value = failure(error)
    } else {
      // The fetch needs the remote; the status read does not.
      try {
        git.value = await desk.git(props.site.name)
        problem.value = failure(error)
      } catch (readError) {
        git.value = null
        problem.value = failure(readError)
      }
    }
  } finally {
    reading.value = false
  }
}
watch(() => props.site.name, () => load(), { immediate: true })
</script>

<template>
  <section class="grid grid-cols-1 gap-2" aria-labelledby="git">
    <div class="flex items-center gap-2">
      <h2 id="git" class="text-sm font-semibold text-highlighted">
        {{ t('SiteGit.title') }}
      </h2>
      <UButton
        size="xs"
        color="neutral"
        variant="ghost"
        icon="i-lucide-refresh-cw"
        :aria-label="t('SiteGit.refresh')"
        :loading="reading"
        @click="load(true)"
      />
    </div>
    <p v-if="problem" class="text-ui text-muted">
      {{ problem }}
    </p>
    <div v-else-if="git" class="grid gap-2 rounded-md border border-default px-3 py-2">
      <div class="flex flex-wrap items-center gap-2 text-ui">
        <UIcon name="i-lucide-git-branch" class="size-4 text-muted" aria-hidden="true" />
        <span class="font-mono text-highlighted">{{ git.branch ?? t('SiteGit.detached') }}</span>
        <span v-if="git.commit" class="font-mono text-label text-muted">{{ git.commit }}</span>
        <template v-if="git.upstream">
          <UBadge color="neutral" variant="subtle" :label="t('SiteGit.ahead', { count: git.ahead })" />
          <UBadge :color="git.behind ? 'warning' : 'neutral'" variant="subtle" :label="t('SiteGit.behind', { count: git.behind })" />
          <span class="font-mono text-label text-muted">{{ git.upstream }}</span>
        </template>
        <span v-else class="text-label text-muted">{{ t('SiteGit.noUpstream') }}</span>
      </div>
      <details v-if="git.uncommitted" class="text-ui">
        <summary class="cursor-pointer rounded-sm text-highlighted focus-visible:outline-2 focus-visible:outline-primary">
          {{ t('SiteGit.uncommitted', { count: git.uncommitted }) }}
        </summary>
        <ul class="mt-1 grid gap-0.5">
          <li v-for="change in git.changes" :key="change.path" class="flex gap-2 font-mono text-label">
            <span class="w-6 shrink-0 text-muted">{{ change.status }}</span>
            <span class="break-all">{{ change.path }}</span>
          </li>
          <li v-if="git.uncommitted > git.changes.length" class="text-label text-muted">
            {{ t('SiteGit.more', { count: git.uncommitted - git.changes.length }) }}
          </li>
        </ul>
      </details>
      <p v-else class="text-ui text-muted">
        {{ t('SiteGit.clean') }}
      </p>
      <ul v-if="git.submodules.length" class="grid gap-1" :aria-label="t('SiteGit.submodules')">
        <li v-for="submodule in git.submodules" :key="submodule.path" class="flex flex-wrap items-center gap-2 text-ui">
          <UBadge :color="submodule.state === 'differs' ? 'warning' : 'error'" variant="subtle" :label="t(`SiteGit.state.${submodule.state}`)" />
          <span class="font-mono">{{ submodule.path }}</span>
          <span class="font-mono text-label text-muted">
            {{ t('SiteGit.commits', { checkedOut: submodule.checkedOut ?? '-', pinned: submodule.pinned ?? '-' }) }}
          </span>
        </li>
      </ul>
    </div>
  </section>
</template>
