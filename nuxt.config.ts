// https://nuxt.com/docs/api/configuration/nuxt-config
export default defineNuxtConfig({
  modules: ['@nuxt/ui'],

  // The window of a desktop app: built to static files the app loads itself (`nuxt generate`); it talks to the app's
  // Rust side, never to a server of its own.
  ssr: false,

  // Routes after a #, so a reload in the app's window finds its page among the built files.
  router: { options: { hashMode: true } },

  devtools: { enabled: false },

  css: ['~/assets/css/main.css'],

  // The Lucide icons the code names, bundled into the window; nothing is fetched from elsewhere, fonts included.
  ui: { fonts: false },
  icon: {
    provider: 'none',
    fallbackToApi: false,
    serverBundle: false,
    // The scanner's default glob skips .ts files, where the tab bar's icons are named (useSiteScreens.ts).
    clientBundle: { scan: { globInclude: ['**/*.{vue,jsx,tsx,ts,md,mdc,mdx,yml,yaml}'] } }
  },

  // The front's dev server (plans/d3-plan-2026-11-14.md, section 10).
  devServer: { host: '127.0.0.1', port: 4778 },

  // While the app is worked on in a browser, its calls go to the app's development bridge (crates/desk-app/src/devbridge.rs).
  nitro: { devProxy: { '/__desk': { target: 'http://127.0.0.1:4781/__desk' } } },

  // The generated bindings (app/bindings.ts) import Tauri's invoke, and the folder picker its dialog; bundled up front, so the dev server does not reload for it.
  vite: { optimizeDeps: { include: ['@tauri-apps/api/core', '@tauri-apps/plugin-dialog'] } },

  compatibilityDate: '2026-06-30',

  typescript: {
    strict: true,
    tsConfig: { compilerOptions: { noUncheckedIndexedAccess: true } }
  }
})
