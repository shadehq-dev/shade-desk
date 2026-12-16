/**
 * Exports an instance's content and settings from the command line (decision 0007 point 11.12): for a developer's machine
 * (Shade Desk's pull) or another instance, loaded there with `import --content`. It holds no person and no secret.
 *
 * Usage (from the repository root or apps/api; in the production container: `node console/export.mjs`):
 *   export --content --out <file>   writes the .tar to a new file (never over an existing one)
 *   export --content --out -        writes the .tar to stdout, for `docker exec … > content.tar`; the log goes to stderr
 *
 * The .tar is SHADE's export format (`shade-export/1`, its manifest's `scope` is `content`): collections and their entries
 * with drafts, the media library with each original, the site's and the
 * providers' settings, and each module's settings. Never the team, accounts, form submissions, modules' own data, tokens,
 * passwords, two-factor data, sessions, secret settings, visitor IP hashes or the audit and error logs. The whole
 * instance, with its people, is exported from the admin only, after signing in again.
 *
 * It reads the same settings as the API (DATABASE_URL, the storage settings, the module packages' folder), so run it
 * where the API runs. It loads the installed modules without starting them, and refuses when one cannot be loaded or is
 * switched on but not installed: its collections would be missing. Audited `instance.export` (scope `content`) as the console.
 *
 * Exit code: 0 written, 1 refused or failed.
 */
import { createWriteStream } from 'node:fs'
import { resolve } from 'node:path'
import { Readable } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import { pathToFileURL } from 'node:url'
import { parseArgs } from 'node:util'
import { configureLog, isShadeError, startContentExport, type ContentExportParts, type InstanceExport } from '@shadestack/core/services'
import { createDb } from '@shadestack/core/db'
import { createFilesFor } from '../bootstrap/files.ts'
import { loadConfig } from '../config.ts'
import { loadEnvFiles } from '../env-file.ts'
import { consoleContext } from './context.ts'
import { loadConsoleModules } from './modules.ts'

const USAGE = 'usage: export --content --out <file> | export --content --out -   (the whole instance is exported from the admin only)'

export interface ExportDeps {
  /** Loads the modules; resolves to the names of those that could not be loaded or are on but not installed. */
  plugins: () => Promise<{ leftOut: string[] }>
  start: () => Promise<InstanceExport & { parts: ContentExportParts }>
  /** Writes the body to a new file (`wx`), or to stdout for `-`. */
  write: (body: AsyncIterable<Uint8Array>, to: string) => Promise<void>
  /** What the command says: to stderr when the .tar goes to stdout. */
  out: (line: string) => void
}

/** Runs the command; returns the exit code. */
export async function runExport(argv: string[], deps: ExportDeps): Promise<number> {
  let values
  try {
    ({ values } = parseArgs({ args: argv, options: { content: { type: 'boolean' }, out: { type: 'string' } }, strict: true }))
  } catch {
    deps.out(USAGE)
    return 1
  }
  if (!values.content || !values.out) {
    deps.out(USAGE)
    return 1
  }
  const { leftOut } = await deps.plugins()
  if (leftOut.length) {
    deps.out(`Not exported: ${leftOut.join(', ')} could not be loaded or are switched on but not installed here, so their collections and settings would be missing. The log says why.`)
    return 1
  }
  try {
    const started = await deps.start()
    await deps.write(started.body, values.out)
    const { parts } = started
    deps.out(`Exported ${parts.entries} entries in ${parts.collections} collections, ${parts.media} media items${parts.missingMedia ? ` (${parts.missingMedia} without their original in storage)` : ''} and the settings of ${parts.plugins.length} plugins: ${(started.bytes / 1_048_576).toFixed(1)} MB${values.out === '-' ? '' : ` to ${resolve(values.out)}`}.`)
    return 0
  } catch (error) {
    if (!isShadeError(error)) throw error
    deps.out(`${error.code}: ${error.message}`)
    return 1
  }
}

async function main(argv: string[]): Promise<number> {
  loadEnvFiles()
  const toStdout = argv.includes('-')
  // The .tar may be on stdout: every line the command or SHADE's log writes goes to stderr.
  if (toStdout) configureLog({ write: line => process.stderr.write(`${line}\n`) })
  const config = loadConfig()
  const db = createDb(config.DATABASE_URL, { max: 2 })
  const ctx = consoleContext(db, 'export', undefined, { files: createFilesFor(config), apiUrl: config.apiUrl, adminUrl: config.adminUrl })
  try {
    return await runExport(argv, {
      plugins: () => loadConsoleModules(config, db),
      start: () => startContentExport(ctx),
      write: async (body, to) => {
        const target = to === '-' ? process.stdout : createWriteStream(resolve(to), { flags: 'wx', mode: 0o600 })
        await pipeline(Readable.from(body), target, { end: to !== '-' })
      },
      out: line => (toStdout ? console.error(line) : console.log(line))
    })
  } finally {
    await db.$client.end()
  }
}

// Run only when executed directly (the source or the bundled console/export.mjs), not when imported by tests.
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2)).then(code => process.exit(code), (error: unknown) => {
    console.error(error)
    process.exit(1)
  })
}
