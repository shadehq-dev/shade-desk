/*
 * The tab each site's screen was last on (overview, logs, files, .env, database, snapshots, modules, services, console, tests, queue, mail, bucket), kept between launches, so a
 * site opens where you left it. A site in the production profile has no files, modules or tests screen, so it opens on the overview instead.
 */
export const SITE_TABS = ['logs', 'files', 'env', 'database', 'snapshots', 'modules', 'services', 'console', 'tests', 'queue', 'mail', 'bucket'] as const
const PRODUCTION_TABS = ['logs', 'env', 'database', 'snapshots', 'services', 'console', 'queue', 'mail', 'bucket'] as const

export function useSiteTabs() {
  const last = usePersisted<Record<string, string>>('site-tabs', {}, value => !!value && typeof value === 'object' && !Array.isArray(value))
  /** The address of a site's screen, on the tab it was last on (one its mode shows). */
  const link = (site: string, mode = 'dev') => {
    const tab = last.value[site]
    const shown = (mode === 'production' ? PRODUCTION_TABS : SITE_TABS) as readonly string[]
    return tab && shown.includes(tab) ? `/sites/${site}/${tab}` : `/sites/${site}`
  }
  const remember = (site: string, tab: string | null) => {
    if ((last.value[site] ?? '') !== (tab ?? '')) last.value = { ...last.value, [site]: tab ?? '' }
  }
  return { link, remember }
}

/** The log most likely to say why a site failed, from the daemon's message. */
export function failedLog(message: string | null): string {
  const text = (message ?? '').toLowerCase()
  if (text.includes('frontend')) return 'site'
  if (text.includes('admin')) return 'admin'
  if (text.includes('api')) return 'api'
  return 'setup'
}
