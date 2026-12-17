import type { Live, Site } from '~/bindings'
import type { News } from '~/utils/bridge'

/*
 * The daemon, its sites and the actions waiting for a yes, as Rust last heard them (crates/desk-app/src/live.rs): read
 * once at start, then replaced whole by each `live` event. And what is missing on this machine, checked once. The
 * other news goes to whoever asked for it (`onNews`).
 */
const live = shallowRef<Live>({ daemon: { state: 'connecting' }, sites: [], confirmations: [] })
const problems = ref<string[]>([])
const listeners = new Set<(news: News) => void>()
/** When the window saw each starting site start (Date.now()), for how long it has been at it. */
const startedAt = shallowRef<Record<string, number>>({})
/** A site being made or taken apart right now, by name: the step it is at (a `working` news with no message clears it). */
const working = shallowRef<Record<string, string>>({})

function noteStarts(next: Live): void {
  const before = startedAt.value
  const now: Record<string, number> = {}
  for (const site of next.sites) {
    if (site.state === 'starting') now[site.name] = before[site.name] ?? Date.now()
  }
  startedAt.value = now
}

/** Every piece of news from Rust while the caller's scope lives. */
export function onNews(handler: (news: News) => void): void {
  listeners.add(handler)
  onScopeDispose(() => listeners.delete(handler))
}

export async function startLive(): Promise<void> {
  await listen((news) => {
    if (news.type === 'live') {
      noteStarts(news.live)
      live.value = news.live
    }
    if (news.type === 'working') {
      const next = { ...working.value }
      if (news.message === null) delete next[news.name]
      else next[news.name] = news.message
      working.value = next
    }
    for (const listener of listeners) listener(news)
  })
  // Asked again until the app answers: in a browser the development bridge may still be starting.
  for (;;) {
    try {
      live.value = await desk.live()
      noteStarts(live.value)
      break
    } catch {
      await new Promise(resolve => setTimeout(resolve, 1000))
    }
  }
  void desk.startup().then((startup) => { problems.value = startup.problems }, (error: unknown) => { problems.value = [failure(error)] })
}

export function useLive() {
  const site = (name: string): Site | undefined => live.value.sites.find(one => one.name === name)
  /** The step a site being made or taken apart is at, as a label (the daemon's `working` news). */
  const workingStep = (name: string): string | null => {
    const raw = working.value[name]
    if (!raw) return null
    if (raw === 'cloning SHADE') return t('SiteCard.stepShade')
    if (raw === "installing SHADE's packages") return t('SiteCard.stepInstall')
    if (raw === 'cloning the frontend kit') return t('SiteCard.stepFrontendKit')
    if (raw.startsWith('cloning the ') && raw.endsWith(' module')) return t('SiteCard.stepModule')
    if (raw.startsWith('copying the ')) return t('SiteCard.stepStarter')
    if (raw.startsWith('installing the ')) return t('SiteCard.stepStarterPackages')
    if (raw === "removing the site's data") return t('SiteCard.stepRemovingData')
    if (raw === 'forgetting the site') return t('SiteCard.stepForgetting')
    if (raw.startsWith('importing: ')) return t('SiteCard.stepImport')
    return raw
  }
  return { live, problems, site, startedAt, working, workingStep }
}
