import { open } from '@tauri-apps/plugin-dialog'

/*
 * A folder chosen by the developer: the system's folder picker in the app; in a browser, where there is none (the
 * development bridge), the path typed into the app's dialog. Null when cancelled.
 */
export async function pickFolder(title: string): Promise<string | null> {
  if (useDesktop().inApp) {
    const picked = await open({ directory: true, multiple: false, title })
    return typeof picked === 'string' ? picked : null
  }
  const answer = await useDialog().prompt({ title, input: { label: t('utils.pick.path'), value: '' }, confirm: t('utils.pick.choose') })
  return answer?.text || null
}

/** A file chosen by the developer, for extensions like ['tar']: the system's picker in the app, a typed path in a browser. */
export async function pickFile(title: string, extensions: string[]): Promise<string | null> {
  if (useDesktop().inApp) {
    const picked = await open({ directory: false, multiple: false, title, filters: [{ name: title, extensions }] })
    return typeof picked === 'string' ? picked : null
  }
  const answer = await useDialog().prompt({ title, input: { label: t('utils.pick.path'), value: '' }, confirm: t('utils.pick.choose') })
  return answer?.text || null
}
