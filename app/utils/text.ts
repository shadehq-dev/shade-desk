/*
 * The window's texts (as in Haunt): `t('common.cancel')` looks a text up in app/locales/<language>/, where each file is a
 * namespace named after its path (AppSidebar.json is `AppSidebar`, pages/index.json is `pages.index`, common.json is
 * `common`). `{name}` in a text is filled from the params; a text written as `{ "one": …, "other": … }` is picked by the
 * `count` param under the language's plural rules. A text missing falls back to its key. English only for now
 * (plans/d3-plan-2026-11-14.md, section 10): another language is one more folder of locales and one more entry here.
 */
export const LANGUAGES = ['en'] as const
export type Language = typeof LANGUAGES[number]
const language: Language = 'en'

type Texts = { [key: string]: string | Texts }

const files = import.meta.glob<Texts>('../locales/*/**/*.json', { eager: true, import: 'default' })
const tables = Object.fromEntries(LANGUAGES.map(one => [one, new Map<string, string | Texts>()])) as Record<Language, Map<string, string | Texts>>
for (const [path, texts] of Object.entries(files)) {
  const [, folder, file] = path.match(/^\.\.\/locales\/([^/]+)\/(.+)\.json$/) ?? []
  if (!folder || !file || !LANGUAGES.includes(folder as Language)) continue
  flatten(tables[folder as Language], file.replaceAll('/', '.'), texts)
}

/** Every text under its full key; a plural's forms stay together under the plural's key. */
function flatten(into: Map<string, string | Texts>, prefix: string, texts: Texts): void {
  for (const [key, value] of Object.entries(texts)) {
    const full = `${prefix}.${key}`
    if (typeof value === 'string' || 'other' in value) into.set(full, value)
    else flatten(into, full, value)
  }
}

const plurals = new Intl.PluralRules(language)

/** The text under `key`, with its `{name}`s filled from `params`. */
export function t(key: string, params: Record<string, string | number> = {}): string {
  const found = tables[language].get(key)
  if (found === undefined) return key
  let text: string
  if (typeof found === 'string') {
    text = found
  } else {
    const picked = found[plurals.select(Number(params.count ?? 0))] ?? found.other
    text = typeof picked === 'string' ? picked : key
  }
  return text.replace(/\{(\w+)\}/g, (whole, name: string) => name in params ? String(params[name]) : whole)
}

/** The window's language, for the page's `lang`. */
export function useLanguage(): Language {
  return language
}
