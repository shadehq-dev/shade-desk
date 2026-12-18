import type { NavigationMenuItem } from '@nuxt/ui'

/*
 * A site's screens as tabs (the site screen's bar and the command palette share this): overview, logs, files, .env,
 * database, snapshots, modules, services, console, tests, queue, and mail and bucket when those services are on.
 * A site in the production profile shows only what runs and observes it: the checkout's screens (files, modules)
 * and the tests are development-only and left out. The .env stays: a production instance needs its environment
 * (SHADE_TRUSTED_MODULE_KEYS, say), which Desk passes to the container.
 */
const DEV_ONLY_TABS = ['files', 'modules', 'tests'] as const

export function siteScreens(name: string, services: string[], mode = 'dev'): NavigationMenuItem[] {
  const screens: [tab: string | null, item: NavigationMenuItem][] = [
    [null, { label: t('pages.site.overviewTab'), icon: 'i-lucide-gauge', to: `/sites/${name}`, exact: true }],
    ['logs', { label: t('pages.site.logsTab'), icon: 'i-lucide-scroll-text', to: `/sites/${name}/logs` }],
    ['files', { label: t('pages.site.filesTab'), icon: 'i-lucide-folder-tree', to: `/sites/${name}/files` }],
    ['env', { label: t('pages.site.envTab'), icon: 'i-lucide-file-key', to: `/sites/${name}/env` }],
    ['database', { label: t('pages.site.databaseTab'), icon: 'i-lucide-database', to: `/sites/${name}/database` }],
    ['snapshots', { label: t('pages.site.snapshotsTab'), icon: 'i-lucide-rotate-ccw-clock', to: `/sites/${name}/snapshots` }],
    ['modules', { label: t('pages.site.modulesTab'), icon: 'i-lucide-puzzle', to: `/sites/${name}/modules` }],
    ['services', { label: t('pages.site.servicesTab'), icon: 'i-lucide-container', to: `/sites/${name}/services` }],
    ['console', { label: t('pages.site.consoleTab'), icon: 'i-lucide-terminal', to: `/sites/${name}/console` }],
    ['tests', { label: t('pages.site.testsTab'), icon: 'i-lucide-flask-conical', to: `/sites/${name}/tests` }],
    ['queue', { label: t('pages.site.queueTab'), icon: 'i-lucide-list-ordered', to: `/sites/${name}/queue` }],
    ...(services.includes('mail') ? [['mail', { label: t('pages.site.mailTab'), icon: 'i-lucide-mail', to: `/sites/${name}/mail` }] as [string, NavigationMenuItem]] : []),
    ...(services.includes('files') ? [['bucket', { label: t('pages.site.bucketTab'), icon: 'i-lucide-hard-drive', to: `/sites/${name}/bucket` }] as [string, NavigationMenuItem]] : [])
  ]
  return screens
    .filter(([tab]) => mode !== 'production' || tab === null || !DEV_ONLY_TABS.includes(tab as typeof DEV_ONLY_TABS[number]))
    .map(([, item]) => item)
}
