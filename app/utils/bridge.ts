import { commands } from '~/bindings'
import type { Live } from '~/bindings'

/*
 * The window's calls to the app's Rust side (as in Haunt): the commands of app/bindings.ts, written from
 * crates/desk-app/src/api.rs, so their names, arguments and answers are typed from the Rust. A failed call throws
 * Rust's message (a sentence). In the app they go through Tauri's `invoke`; while the app is worked on in a browser,
 * through the development bridge the dev server forwards to (crates/desk-app/src/devbridge.rs). The daemon's token
 * stays in Rust either way.
 */

/**
 * What Rust says by itself, as the event `desk`: the live state, the lines of a followed log (useLog), and a site whose
 * snapshots changed.
 */
export type News =
  | { type: 'live', live: Live }
  | { type: 'snapshots', site: string }
  | { type: 'log', follow: string, lines: string[] }
  | { type: 'logEnd', follow: string }
  | { type: 'working', name: string, message: string | null }

interface Tauri {
  event: { listen: <T>(name: string, handler: (event: { payload: T }) => void) => Promise<() => void> }
}

function tauri(): Tauri | null {
  return import.meta.client && '__TAURI__' in window ? (window as unknown as { __TAURI__: Tauri }).__TAURI__ : null
}

// In a browser there is no Tauri: the bindings' `invoke` posts to the development bridge instead.
if (import.meta.client && !tauri()) {
  (window as unknown as { __TAURI_INTERNALS__: object }).__TAURI_INTERNALS__ = {
    async invoke(command: string, args: object = {}) {
      const answer = await fetch(`/__desk/call/${command}`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-desk': '1' }, body: JSON.stringify(args) })
      const body = await answer.json().catch(() => null) as unknown
      if (!answer.ok) throw (body as { message?: string } | null)?.message ?? t('common.noAnswer', { status: answer.status })
      return body
    }
  }
}

/** Every piece of news from Rust; returns a function that stops listening. */
export async function listen(handler: (news: News) => void): Promise<() => void> {
  const app = tauri()
  if (app) return app.event.listen<News>('desk', event => handler(event.payload))
  // The development bridge's server-sent events, read with fetch (an EventSource cannot send the x-desk header). The
  // bridge says something every 15 seconds; a stream quiet for longer (the dev server's proxy hung while the app was
  // still starting) is dropped and opened again.
  const stop = new AbortController()
  void (async () => {
    while (!stop.signal.aborted) {
      const attempt = new AbortController()
      const quit = () => attempt.abort()
      stop.signal.addEventListener('abort', quit)
      let watchdog = setTimeout(quit, 20000)
      try {
        const answer = await fetch('/__desk/events', { headers: { 'x-desk': '1' }, signal: attempt.signal })
        if (!answer.ok || !answer.body) throw new Error('no stream')
        const reader = answer.body.pipeThrough(new TextDecoderStream()).getReader()
        let buffer = ''
        for (;;) {
          const { value, done } = await reader.read()
          clearTimeout(watchdog)
          watchdog = setTimeout(quit, 20000)
          if (done) break
          buffer += value
          let end: number
          while ((end = buffer.indexOf('\n\n')) >= 0) {
            const block = buffer.slice(0, end)
            buffer = buffer.slice(end + 2)
            const data = block.split('\n').filter(line => line.startsWith('data: ')).map(line => line.slice(6)).join('\n')
            if (data) handler(JSON.parse(data) as News)
          }
        }
      } catch { /* the app is starting or restarting: try again */ }
      clearTimeout(watchdog)
      stop.signal.removeEventListener('abort', quit)
      if (!stop.signal.aborted) await new Promise(resolve => setTimeout(resolve, 1000))
    }
  })()
  return () => stop.abort()
}

/** The commands, as the window calls them. */
export const desk = commands

/** A failed call's message: Rust's sentence, or what the browser said. */
export function failure(error: unknown): string {
  return typeof error === 'string' ? error : error instanceof Error ? error.message : String(error)
}
