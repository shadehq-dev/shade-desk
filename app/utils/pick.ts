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
