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
  return { live, problems, site, startedAt }
}
