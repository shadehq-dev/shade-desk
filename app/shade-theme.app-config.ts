// Generated from shade-brand/tokens.json by shade-brand/scripts/generate.mjs. Do not edit; change the tokens and regenerate.
// The component overrides the admin and the docs share; the colours are in shade-theme.css. An app spreads `shadeUi`
// into its own app.config's `ui` and adds what is its own.

// Pills (buttons, badges, chips, pill tabs), fields and small controls, and cards, panels and modals.
const pill = 'rounded-full'
const panel = 'rounded-xl'
// Nuxt UI draws outlines as a 1 px ring, a box-shadow, which smears at fractional device pixels (half-pixel layout,
// 125% zoom) and loses the tops of cards on dark backgrounds. A border is laid out with the box and stays crisp, so
// each ringed variant is given a border of the ring's colour and its ring is switched off.
const panelBorder = 'border border-default ring-0'
// Modals, popovers, menus and toasts lift off the page; everything else is borders, not shadows.
const overlay = 'shadow-(--shade-shadow-overlay)'
const menu = `rounded-lg ${panelBorder} ${overlay}`
// The input's own `border-0` comes first; the border sits inside the box (box-border) and the size padding below takes it back. A
// keyboard-focused field gets a 1 px inset ring in the focus colour on top of the border: Nuxt UI only sets its colour.
const fieldBorder = 'box-border border border-accented ring-0 focus-visible:ring-1 focus-visible:ring-inset focus-visible:border-inverted'
// Each size's padding is a pixel less on every side, so the field's height and text stay where they were (the ring was
// inset and took no room): xs is 4 px (py-1) and 8 px (px-2), sm and md 6 and 10, lg and xl 8 and 12.
const fieldPadding = { xs: 'px-[7px] py-[3px]', sm: 'px-[9px] py-[5px]', md: 'px-[9px] py-[5px]', lg: 'px-[11px] py-[7px]', xl: 'px-[11px] py-[7px]' }
const fieldSizes = Object.fromEntries(Object.entries(fieldPadding).map(([size, base]) => [size, { base }]))
const bordered = { root: panelBorder }
// At least 44 px to touch on a phone; 36 px and less is allowed on a desktop.
const touch = 'max-md:min-h-11'

// Fields are outlined: the border-accented border on the page's background.
const field = {
  defaultVariants: { variant: 'outline' as const },
  slots: { base: `rounded-lg ${touch}` },
  variants: { variant: { outline: fieldBorder, subtle: fieldBorder }, size: fieldSizes }
}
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
  // An icon-only button is as wide as it is high on a phone. A string, as Nuxt UI's own `square` is: an object would
  // end up in its class as "[object Object]".
  button: { slots: { base: `${pill} ${touch}` }, variants: { square: { true: 'max-md:min-w-11' } } },
  badge: { slots: { base: pill }, variants: pillSizes },
  tabs: { variants: { variant: { pill: { list: pill, trigger: `${pill} before:${pill}`, indicator: pill } } } },
  card: { slots: { root: panel }, variants: { variant: { outline: bordered, subtle: bordered } } },
  pageCard: {
    slots: { root: panel },
    variants: { variant: { outline: bordered, subtle: bordered } },
    // A linked card's hover and keyboard focus used to colour the ring.
    compoundVariants: [
      { variant: 'subtle' as const, to: true, highlight: false, class: { root: 'hover:border-accented' } },
      { variant: ['outline' as const, 'subtle' as const], to: true, highlight: false, class: { root: 'has-[>a:focus-visible]:border-inverted' } }
    ]
  },
  // Table headers in the label style: mono, uppercase, spaced, muted.
  table: { slots: { th: 'font-mono text-xs uppercase tracking-[0.06em] font-medium text-muted' } },
  alert: {
    slots: { root: panel },
    // The outline and subtle variants' ring is in the colour at 25 %: the border takes it. The compound variants come
    // after the variants, and Nuxt UI's own set the ring again, so each switches it off. The class names are written
    // out, not built, so Tailwind finds them.
    variants: { variant: { outline: bordered, subtle: bordered } },
    // A subtle alert's coloured text on its tinted background is below 4.5:1 (WCAG 1.4.3): the border and icon keep
    // the colour, the text uses the normal ones.
    compoundVariants: [
      { color: 'primary' as const, variant: ['outline' as const, 'subtle' as const], class: { root: 'border-primary/25 ring-0' } },
      { color: 'secondary' as const, variant: ['outline' as const, 'subtle' as const], class: { root: 'border-secondary/25 ring-0' } },
      { color: 'success' as const, variant: ['outline' as const, 'subtle' as const], class: { root: 'border-success/25 ring-0' } },
      { color: 'info' as const, variant: ['outline' as const, 'subtle' as const], class: { root: 'border-info/25 ring-0' } },
      { color: 'warning' as const, variant: ['outline' as const, 'subtle' as const], class: { root: 'border-warning/25 ring-0' } },
      { color: 'error' as const, variant: ['outline' as const, 'subtle' as const], class: { root: 'border-error/25 ring-0' } },
      { color: 'neutral' as const, variant: 'outline' as const, class: { root: 'border-default ring-0' } },
      { color: 'neutral' as const, variant: 'subtle' as const, class: { root: 'border-accented ring-0' } },
      { variant: 'subtle' as const, class: { title: 'text-highlighted', description: 'text-default' } }
    ]
  },
  modal: { variants: { fullscreen: { false: { content: `${panel} ${panelBorder} ${overlay}` } } } },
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
  // A fixed-size box (size-8): the border sits inside it, so no padding to take back.
  pinInput: { ...field, variants: { variant: field.variants.variant } }
}
