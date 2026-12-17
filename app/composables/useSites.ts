/*
 * Adding a site (a folder chosen, a name given or the folder's), making a new one (SHADE cloned) and removing one (its data kept, or removed too once
 * the site's name is typed). Failures are said in a toast; the sites themselves change through the daemon's events.
 */
export function useSites() {
  const toast = useToast()
  const dialog = useDialog()
  const failed = (title: string, error: unknown) => toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title, description: failure(error) })

  async function add(): Promise<void> {
    const folder = await pickFolder(t('useSites.pickFolder'))
    if (!folder) return
    const named = await dialog.prompt({
      title: t('useSites.addTitle'),
      description: t('useSites.addDescription', { folder }),
      input: { label: t('useSites.name'), value: await desk.suggestName(folder).catch(() => ''), check: name => (name ? desk.checkSiteName(name) : Promise.resolve(null)) },
      confirm: t('useSites.add')
    })
    if (!named) return
    try {
      await desk.addSite(folder, named.text || null)
      toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('useSites.added') })
    } catch (error) {
      failed(t('useSites.addFailed'), error)
    }
  }

  /** A new site: SHADE cloned into Desk's checkouts with its packages (minutes), under a name given here. */
  async function create(): Promise<void> {
    const named = await dialog.prompt({
      title: t('useSites.newTitle'),
      description: t('useSites.newDescription'),
      input: { label: t('useSites.name'), value: '', check: name => (name ? desk.checkSiteName(name) : Promise.resolve(null)) },
      confirm: t('useSites.next')
    })
    if (!named?.text) return
    // The four frameworks' starters alike, then the use-case starters; none chosen for you (Dimitri, 14 November 2026).
    const starter = await dialog.choose({
      title: t('useSites.starterTitle', { site: named.text }),
      description: t('useSites.starterDescription'),
      choices: [
        { label: 'Astro', value: 'astro' },
        { label: 'Next.js', value: 'next' },
        { label: 'Nuxt', value: 'nuxt' },
        { label: 'SvelteKit', value: 'sveltekit' },
        { label: t('useSites.contentSite'), value: 'content-site' },
        { label: t('useSites.shopAndBooking'), value: 'shop-and-booking' },
        { label: t('useSites.noFrontend'), value: 'none' }
      ]
    })
    if (!starter) return
    toast.add({ color: 'info', icon: 'i-lucide-git-branch', title: t('useSites.cloning', { site: named.text }) })
    try {
      await desk.newSite(named.text, starter === 'none' ? null : starter)
      toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('useSites.created', { site: named.text }) })
    } catch (error) {
      failed(t('useSites.newFailed'), error)
    }
  }

  /** True once the site is removed. */
  async function remove(site: string): Promise<boolean> {
    const how = await dialog.choose({
      title: t('useSites.removeTitle', { site }),
      description: t('useSites.removeDescription', { site }),
      choices: [
        { label: t('useSites.keepData'), value: 'keep', color: 'primary' },
        { label: t('useSites.removeData'), value: 'data', color: 'error' }
      ]
    })
    if (!how) return false
    let typed = ''
    if (how === 'data') {
      const answer = await dialog.prompt({
        title: t('useSites.removeDataTitle', { site }),
        description: t('useSites.removeDataDescription', { site }),
        input: { label: t('useSites.typeName', { site }), value: '', placeholder: site, match: site },
        confirm: t('useSites.removeData')
      })
      if (!answer) return false
      typed = answer.text
    }
    try {
      await desk.removeSite(site, how === 'data', typed)
      toast.add({ color: 'success', icon: 'i-lucide-circle-check', title: t('useSites.removed', { site }) })
      return true
    } catch (error) {
      failed(t('useSites.removeFailed', { site }), error)
      return false
    }
  }

  return { add, create, remove }
}
