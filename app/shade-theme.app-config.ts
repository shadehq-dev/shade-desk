// Generated from shade-brand/tokens.json by shade-brand/scripts/generate.mjs. Do not edit; change the tokens and regenerate.
// The component overrides the admin and the docs share; the colours are in shade-theme.css. An app spreads `shadeUi`
// into its own app.config's `ui` and adds what is its own.

// Pills (buttons, badges, chips, pill tabs), fields and small controls, and cards, panels and modals.
const pill = 'rounded-full'
const panel = 'rounded-xl'
// Modals, popovers, menus and toasts lift off the page; everything else is borders, not shadows.
const overlay = 'shadow-(--shade-shadow-overlay)'
const menu = `rounded-lg ${overlay}`
// At least 44 px to touch on a phone; 36 px and less is allowed on a desktop.
const touch = 'max-md:min-h-11'

// Fields are outlined: the border-accented ring on the page's background.
const field = { defaultVariants: { variant: 'outline' as const }, slots: { base: `rounded-lg ${touch}` } }
// The default placeholder colour of a select is a step lighter than an input's: the readable one (WCAG 1.4.3).
const readablePlaceholder = { ...field, slots: { ...field.slots, placeholder: 'truncate text-toned', content: menu } }
const pillSizes = { size: Object.fromEntries(['xs', 'sm', 'md', 'lg', 'xl'].map(size => [size, { base: pill }])) }

export const shadeUi = {
  // Both are the neutral scale: the actual colours are the --ui-* variables in shade-theme.css, and anything reading
  // the names (Docus's share images, say) stays monochrome instead of Nuxt UI's green.
  colors: {
    primary: 'neutral',
    neutral: 'neutral'
  },
  button: { slots: { base: `${pill} ${touch}` }, variants: { square: { true: { base: 'max-md:min-w-11' } } } },
  badge: { slots: { base: pill }, variants: pillSizes },
  tabs: { variants: { variant: { pill: { list: pill, trigger: `${pill} before:${pill}`, indicator: pill } } } },
  card: { slots: { root: panel } },
  pageCard: { slots: { root: panel } },
  // Table headers in the label style: mono, uppercase, spaced, muted.
  table: { slots: { th: 'font-mono text-xs uppercase tracking-[0.06em] font-medium text-muted' } },
  alert: {
    slots: { root: panel },
    // A subtle alert's coloured text on its tinted background is below 4.5:1 (WCAG 1.4.3): the border and icon keep
    // the colour, the text uses the normal ones.
    compoundVariants: [{ variant: 'subtle' as const, class: { title: 'text-highlighted', description: 'text-default' } }]
  },
  modal: { variants: { fullscreen: { false: { content: `${panel} ${overlay}` } } } },
  toast: { slots: { root: `${panel} ${overlay}` } },
  popover: { slots: { content: menu } },
  dropdownMenu: { slots: { content: menu } },
  contextMenu: { slots: { content: menu } },
  input: field,
  select: readablePlaceholder,
  textarea: field,
  selectMenu: readablePlaceholder,
  inputMenu: { ...field, slots: { ...field.slots, content: menu, tagsItem: pill } },
  inputNumber: field,
  inputTags: { ...field, slots: { ...field.slots, item: pill } },
  inputDate: field,
  inputTime: field,
  pinInput: field
}
