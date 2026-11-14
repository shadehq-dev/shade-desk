/**
 * Whether the page runs in the desktop app (Tauri), not in a browser through the development bridge, and on macOS,
 * where the window keeps the system's buttons (as in Haunt).
 */
export function useDesktop() {
  const inApp = import.meta.client && '__TAURI__' in window
  const mac = import.meta.client && /Mac/.test(navigator.userAgent)
  return { inApp, mac }
}
