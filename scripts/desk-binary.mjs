// Builds the shade-desk program (the command line and the daemon) for release and puts it where the installer takes
// it from: crates/desk-app/binaries/shade-desk-<target triple>[.exe], Tauri's name for an external binary
// (crates/desk-app/tauri.bundle.json). The app starts it from beside itself (crates/desk-app/src/startup.rs).
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const host = execFileSync('rustc', ['-vV'], { encoding: 'utf8' }).match(/^host: (.+)$/m)?.[1]
if (!host) throw new Error('rustc -vV names no host target')
execFileSync('cargo', ['build', '--release', '-p', 'shade-desk'], { cwd: root, stdio: 'inherit' })
const exe = process.platform === 'win32' ? '.exe' : ''
const target = join(root, 'crates', 'desk-app', 'binaries', `shade-desk-${host}${exe}`)
mkdirSync(dirname(target), { recursive: true })
copyFileSync(join(root, 'target', 'release', `shade-desk${exe}`), target)
console.log(`shade-desk for ${host}: ${target}`)
