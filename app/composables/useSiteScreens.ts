import type { NavigationMenuItem } from '@nuxt/ui'

/*
 * A site's screens as tabs (the site screen's bar and the command palette share this): overview, logs, files, .env,
 * database, snapshots, modules, services, console, tests, queue, and mail and bucket when those services are on.
 */
export function siteScreens(name: string, services: string[]): NavigationMenuItem[] {
  return [
    { label: t('pages.site.overviewTab'), icon: 'i-lucide-gauge', to: `/sites/${name}`, exact: true },
    { label: t('pages.site.logsTab'), icon: 'i-lucide-scroll-text', to: `/sites/${name}/logs` },
    { label: t('pages.site.filesTab'), icon: 'i-lucide-folder-tree', to: `/sites/${name}/files` },
    { label: t('pages.site.envTab'), icon: 'i-lucide-file-key', to: `/sites/${name}/env` },
    { label: t('pages.site.databaseTab'), icon: 'i-lucide-database', to: `/sites/${name}/database` },
    { label: t('pages.site.snapshotsTab'), icon: 'i-lucide-rotate-ccw-clock', to: `/sites/${name}/snapshots` },
    { label: t('pages.site.modulesTab'), icon: 'i-lucide-puzzle', to: `/sites/${name}/modules` },
    { label: t('pages.site.servicesTab'), icon: 'i-lucide-container', to: `/sites/${name}/services` },
    { label: t('pages.site.consoleTab'), icon: 'i-lucide-terminal', to: `/sites/${name}/console` },
    { label: t('pages.site.testsTab'), icon: 'i-lucide-flask-conical', to: `/sites/${name}/tests` },
    { label: t('pages.site.queueTab'), icon: 'i-lucide-list-ordered', to: `/sites/${name}/queue` },
    ...(services.includes('mail') ? [{ label: t('pages.site.mailTab'), icon: 'i-lucide-mail', to: `/sites/${name}/mail` }] : []),
    ...(services.includes('files') ? [{ label: t('pages.site.bucketTab'), icon: 'i-lucide-hard-drive', to: `/sites/${name}/bucket` }] : [])
  ]
}
