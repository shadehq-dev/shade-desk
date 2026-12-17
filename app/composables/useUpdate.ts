import type { Available } from '~/bindings'

/*
 * Desk's own updates (crates/desk-app/src/update.rs): looked for once when the window opens, quietly, and again from
 * Settings, where a failure is said. Nothing is installed until the developer chooses to; installing stops every site
 * and the daemon, and the app starts again.
 */
const available = ref<Available | null>(null)
const dismissed = ref(false)
const looking = ref(false)
const installing = ref(false)
let lookedOnce = false

export function useUpdate() {
  const toast = useToast()

  /** Asks the feed; `quiet` for the look at start, which says nothing when it fails (offline, a development build). */
  async function look(quiet: boolean): Promise<void> {
    looking.value = true
    try {
      available.value = await desk.checkUpdate()
      dismissed.value = false
      if (!quiet && !available.value) toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('useUpdate.newest') })
    } catch (error) {
      if (!quiet) toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('useUpdate.lookFailed'), description: failure(error) })
    } finally {
      looking.value = false
    }
  }

  /** Once per window. */
  function lookAtStart(): void {
    if (lookedOnce) return
    lookedOnce = true
    void look(true)
  }

  async function install(): Promise<void> {
    if (installing.value) return
    installing.value = true
    try {
      await desk.installUpdate()
    } catch (error) {
      toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('useUpdate.installFailed'), description: failure(error) })
      available.value = null
    } finally {
      installing.value = false
    }
  }

  return { available, dismissed, looking, installing, look, lookAtStart, install }
}
