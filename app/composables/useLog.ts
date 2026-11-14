/*
 * One followed log (crates/desk-app/src/logs.rs): the site's process log, its last lines and then each new one, while
 * the caller's scope lives; following again when the site or the process changes. At most MAX lines are kept.
 */
const MAX = 5000

export function useLog(site: () => string, process: () => string | null) {
  const lines = shallowRef<string[]>([])
  const ended = ref(false)
  const problem = ref<string | null>(null)
  let follow: string | null = null

  function stop(): void {
    if (follow) void desk.stopLog(follow).catch(() => {})
    follow = null
  }

  onNews((news) => {
    if (news.type === 'log' && news.follow === follow) {
      const next = lines.value.concat(news.lines)
      lines.value = next.length > MAX ? next.slice(-MAX) : next
    } else if (news.type === 'logEnd' && news.follow === follow) {
      ended.value = true
    }
  })

  watch([site, process], async ([name, which]) => {
    stop()
    lines.value = []
    ended.value = false
    problem.value = null
    if (!which) return
    const id = `${name}:${which}:${Date.now()}:${Math.random().toString(36).slice(2)}`
    follow = id
    try {
      await desk.followLog(name, which, id)
    } catch (error) {
      if (follow === id) problem.value = failure(error)
    }
  }, { immediate: true })

  onScopeDispose(stop)
  return { lines, ended, problem }
}
