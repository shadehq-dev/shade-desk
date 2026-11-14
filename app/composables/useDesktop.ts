/** Whether the page runs in the desktop app (Tauri), not in a browser through the development bridge (as in Haunt). */
export function useDesktop() {
  const inApp = import.meta.client && '__TAURI__' in window
  return { inApp }
}
