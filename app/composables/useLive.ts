import type { Live, Site } from '~/bindings'

/*
 * The daemon, its sites and the actions waiting for a yes, as Rust last heard them (crates/desk-app/src/live.rs): read
 * once at start, then replaced whole by each `live` event. And what is missing on this machine, checked once.
 */
const live = shallowRef<Live>({ daemon: { state: 'connecting' }, sites: [], confirmations: [] })
const problems = ref<string[]>([])

export async function startLive(): Promise<void> {
  await listen((news) => {
    if (news.type === 'live') live.value = news.live
  })
  live.value = await desk.live()
  void desk.startup().then((startup) => { problems.value = startup.problems }, (error: unknown) => { problems.value = [failure(error)] })
}

export function useLive() {
  const site = (name: string): Site | undefined => live.value.sites.find(one => one.name === name)
  return { live, problems, site }
}
