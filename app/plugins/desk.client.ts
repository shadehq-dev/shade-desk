/* Starts the window's line to the app's Rust side: the daemon's live state first, so the first screen has it. */
export default defineNuxtPlugin(async () => {
  await startLive()
})
