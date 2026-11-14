/*
 * The editor a site's folder opens in: the editors found on this machine (asked once), and the one chosen, kept
 * between launches; the first found until one is chosen.
 */
const NAMES: Record<string, string> = {
  vscode: 'Visual Studio Code',
  vscodium: 'VSCodium',
  cursor: 'Cursor',
  windsurf: 'Windsurf',
  zed: 'Zed',
  webstorm: 'WebStorm',
  sublime: 'Sublime Text',
  kate: 'Kate'
}

const found = ref<string[] | null>(null)

export function useEditor() {
  const chosen = usePersisted<string | null>('editor', null, value => value === null || typeof value === 'string')
  if (found.value === null) {
    found.value = []
    void desk.editors().then((editors) => { found.value = editors }, () => {})
  }
  const editor = computed(() => (chosen.value && found.value?.includes(chosen.value) ? chosen.value : found.value?.[0]) ?? null)
  const name = (editor: string) => NAMES[editor] ?? editor
  return { found, chosen, editor, name }
}
