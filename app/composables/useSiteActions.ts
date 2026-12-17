/*
 * Starting, stopping and restarting a site, from any screen: which site is busy with what (its buttons wait), and a
 * failure said in a toast. The site's own state comes from the daemon's events meanwhile (useLive).
 */
export type SiteAction = 'up' | 'down' | 'restart'

const busy = ref<Record<string, SiteAction>>({})

export function useSiteActions() {
  const toast = useToast()
  async function run(site: string, action: SiteAction): Promise<void> {
    if (busy.value[site]) return
    busy.value = { ...busy.value, [site]: action }
    try {
      await desk[action](site)
    } catch (error) {
      // A start that failed is said on the site itself, with its log (SiteCard, the overview); anything else here.
      if (useLive().site(site)?.state !== 'failed' || action === 'down') toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t(`useSiteActions.failed.${action}`, { site }), description: failure(error) })
    } finally {
      const { [site]: _, ...rest } = busy.value
      busy.value = rest
    }
  }
  async function open(site: string, admin: boolean): Promise<void> {
    try {
      await desk.openSite(site, admin)
    } catch (error) {
      toast.add({ color: 'error', icon: 'i-lucide-circle-exclamation-point', title: t('useSiteActions.failed.open', { site }), description: failure(error) })
    }
  }
  return { busy, run, open }
}
