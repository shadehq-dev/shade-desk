/*
 * Adding a site (a folder chosen, a name given or the folder's) and removing one (its data kept, or removed too once
 * the site's name is typed). Failures are said in a toast; the sites themselves change through the daemon's events.
 */
export function useSites() {
  const toast = useToast()
  const dialog = useDialog()
  const failed = (title: string, error: unknown) => toast.add({ color: 'error', icon: 'i-lucide-circle-alert', title, description: failure(error) })

  async function add(): Promise<void> {
    const folder = await pickFolder(t('useSites.pickFolder'))
    if (!folder) return
    const named = await dialog.prompt({
      title: t('useSites.addTitle'),
      description: t('useSites.addDescription', { folder }),
      input: { label: t('useSites.name'), value: '', placeholder: folder.split(/[\\/]/).filter(Boolean).pop()?.toLowerCase() ?? '', required: false },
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

  return { add, remove }
}
