// Nuxt UI's "Mono" preset, as SHADE's admin has it (its app/app.config.ts); the colours are in assets/css/main.css.
export default defineAppConfig({
  ui: {
    colors: { neutral: 'neutral' },
    // A subtle alert's coloured text on its tinted background is below 4.5:1: the border and icon keep the colour, the
    // text uses the normal ones (as in the admin).
    alert: { compoundVariants: [{ variant: 'subtle' as const, class: { title: 'text-highlighted', description: 'text-default' } }] }
  }
})
