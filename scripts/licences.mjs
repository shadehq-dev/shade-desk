// Checks the licence of every Rust crate and npm package the app ships: the crates the app and the shade-desk program
// are built from (`cargo metadata`, normal dependencies, every platform) and the npm packages of the window's
// production dependencies (pnpm-lock.yaml, with each package's licence read from its package.json in node_modules).
// Exits 1 and names each package whose licence is not one of ALLOWED, or names none. `pnpm licence-check`.
import { execFileSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

// Licences that let Desk be shipped under Apache-2.0 with a notice. MPL-2.0 asks only that changed files of its own
// stay MPL; CC-BY-4.0 is caniuse-lite's data, which Nuxt's build reads; CDLA-Permissive-2.0 is Mozilla's root
// certificates as data (webpki-root-certs), which the updater's HTTPS uses.
export const ALLOWED = new Set([
  '0BSD',
  'Apache-2.0',
  'Apache-2.0 WITH LLVM-exception',
  'BlueOak-1.0.0',
  'BSD-2-Clause',
  'BSD-3-Clause',
  'CC-BY-4.0',
  'CC0-1.0',
  'CDLA-Permissive-2.0',
  'ISC',
  'MIT',
  'MIT-0',
  'MPL-2.0',
  'Unicode-3.0',
  'Unlicense',
  'Zlib',
])

// Packages whose package.json names no licence, with the licence their repository's LICENSE file gives. Only for the
// exact version looked at; a new version is checked again.
export const STATED = new Map([
  // Nuxt UI's drawer; github.com/unovue/vaul-vue/blob/main/LICENSE, looked at on 26 November 2026.
  ['vaul-vue@0.4.1', 'MIT'],
])

/**
 * Whether an SPDX licence expression allows shipping: one allowed side of each OR, every side of each AND. The old
 * `MIT/Apache-2.0` some crates still write reads as OR.
 * @param {string} expression
 * @returns {boolean}
 */
export function allowed(expression) {
  const tokens = expression
    .replaceAll('/', ' OR ')
    .replaceAll('(', ' ( ')
    .replaceAll(')', ' ) ')
    .split(/\s+/)
    .filter(Boolean)
  let at = 0
  const next = () => tokens[at++]
  const peek = () => tokens[at]
  /** @returns {boolean} */
  const either = () => {
    let ok = both()
    while (peek() === 'OR') {
      next()
      ok = both() || ok
    }
    return ok
  }
  /** @returns {boolean} */
  const both = () => {
    let ok = one()
    while (peek() === 'AND') {
      next()
      ok = one() && ok
    }
    return ok
  }
  /** @returns {boolean} */
  const one = () => {
    const token = next()
    if (token === '(') {
      const ok = either()
      if (next() !== ')') throw new Error(`unbalanced licence expression: ${expression}`)
      return ok
    }
    if (token === undefined || ['AND', 'OR', 'WITH', ')'].includes(token)) {
      throw new Error(`unreadable licence expression: ${expression}`)
    }
    if (peek() === 'WITH') {
      next()
      return ALLOWED.has(`${token} WITH ${next()}`)
    }
    return ALLOWED.has(token)
  }
  const ok = either()
  if (at !== tokens.length) throw new Error(`unreadable licence expression: ${expression}`)
  return ok
}

/** @typedef {{id: string, name: string, version: string, license: string | null}} CargoPackage */
/** @typedef {{id: string, deps: {pkg: string, dep_kinds: {kind: string | null}[]}[]}} CargoNode */

/**
 * The crates the given workspace members are built from, with their licences.
 * @param {{packages: CargoPackage[], resolve: {nodes: CargoNode[]}}} metadata `cargo metadata`'s output
 * @param {string[]} roots names of workspace members
 */
export function shippedCrates(metadata, roots) {
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]))
  const packages = new Map(metadata.packages.map((p) => [p.id, p]))
  const seen = new Set(metadata.packages.filter((p) => roots.includes(p.name)).map((p) => p.id))
  const queue = [...seen]
  while (queue.length > 0) {
    const node = nodes.get(queue.pop() ?? '')
    for (const dep of node?.deps ?? []) {
      if (seen.has(dep.pkg) || !dep.dep_kinds.some((kind) => kind.kind === null)) continue
      seen.add(dep.pkg)
      queue.push(dep.pkg)
    }
  }
  return [...seen].map((id) => {
    const p = packages.get(id)
    if (!p) throw new Error(`cargo metadata resolves ${id} but lists no such package`)
    return { name: p.name, version: p.version, license: p.license }
  })
}

/** @param {string} key */
const unquote = (key) => key.replace(/^'(.*)'$/, '$1')

/**
 * The packages the root importer's production dependencies bring, from a pnpm 9 lockfile: `name@version` (without
 * the peers' suffix), and whether every path to it is an optional dependency.
 * @param {string} lockfile
 * @returns {Map<string, {optional: boolean}>}
 */
export function shippedPackages(lockfile) {
  // pnpm 12 writes pnpm's own install first, as a document of its own; the project's is the one whose root importer
  // has dependencies.
  const doc = lockfile
    .split(/^---$/m)
    .find((part) => /^snapshots:/m.test(part) && /^ {2}\.:\r?\n {4}dependencies:/m.test(part))
  if (!doc) throw new Error("pnpm-lock.yaml has no document with the root's dependencies and their snapshots")
  /** @type {Map<string, {dependencies: string[], optional: string[]}>} */
  const snapshots = new Map()
  /** @type {string[]} */
  const roots = []
  let section = ''
  let importer = ''
  let field = ''
  /** @type {{dependencies: string[], optional: string[]} | undefined} */
  let snapshot
  let rootName = ''
  for (const line of doc.split(/\r?\n/)) {
    if (/^\S/.test(line)) {
      section = line.replace(/:.*$/, '')
      continue
    }
    const indent = line.length - line.trimStart().length
    const text = line.trim()
    if (text === '') continue
    if (section === 'importers') {
      if (indent === 2) importer = unquote(text.replace(/:$/, ''))
      else if (indent === 4) field = text.replace(/:$/, '')
      else if (importer === '.' && field === 'dependencies') {
        if (indent === 6) rootName = unquote(text.replace(/:$/, ''))
        else if (indent === 8 && text.startsWith('version: ')) {
          roots.push(depKey(rootName, text.slice('version: '.length)))
        }
      }
    } else if (section === 'snapshots') {
      if (indent === 2) {
        snapshot = { dependencies: [], optional: [] }
        snapshots.set(unquote(text.replace(/:( \{\})?$/, '')), snapshot)
      } else if (indent === 4) field = text.replace(/:$/, '')
      else if (indent === 6 && snapshot && (field === 'dependencies' || field === 'optionalDependencies')) {
        const [name, value] = text.split(/: (.*)/s)
        const key = depKey(unquote(name ?? ''), unquote(value ?? ''))
        if (key) (field === 'dependencies' ? snapshot.dependencies : snapshot.optional).push(key)
      }
    }
  }
  /** @type {Map<string, {optional: boolean}>} */
  const found = new Map()
  /** @type {[string, boolean][]} */
  const queue = roots.filter(Boolean).map((key) => [key, false])
  /** @type {Map<string, boolean>} */
  const visited = new Map()
  while (queue.length > 0) {
    const [key, optional] = /** @type {[string, boolean]} */ (queue.pop())
    if (visited.has(key) && (optional || visited.get(key) === false)) continue
    visited.set(key, optional)
    const plain = key.replace(/\(.*$/, '')
    const known = found.get(plain)
    found.set(plain, { optional: optional && (known?.optional ?? true) })
    const node = snapshots.get(key)
    for (const dep of node?.dependencies ?? []) queue.push([dep, optional])
    for (const dep of node?.optional ?? []) queue.push([dep, true])
  }
  return found
}

/**
 * A snapshot's key for a dependency: `name@version`, or the alias's own `name@version`; none for a linked folder.
 * @param {string} name
 * @param {string} value
 */
function depKey(name, value) {
  if (value.startsWith('link:') || value.startsWith('file:')) return ''
  return /^\d/.test(value) ? `${name}@${value}` : value
}

/**
 * The licence of every package installed in node_modules/.pnpm, by `name@version`.
 * @param {string} store
 * @returns {Map<string, string | undefined>}
 */
function installedLicences(store) {
  /** @type {Map<string, string | undefined>} */
  const licences = new Map()
  /** @param {string} folder */
  const read = (folder) => {
    const file = join(folder, 'package.json')
    if (!existsSync(file)) return
    const manifest = JSON.parse(readFileSync(file, 'utf8'))
    licences.set(`${manifest.name}@${manifest.version}`, licenceOf(manifest))
  }
  for (const entry of readdirSync(store)) {
    const modules = join(store, entry, 'node_modules')
    if (!existsSync(modules)) continue
    for (const name of readdirSync(modules)) {
      if (name.startsWith('@')) for (const scoped of readdirSync(join(modules, name))) read(join(modules, name, scoped))
      else read(join(modules, name))
    }
  }
  return licences
}

/**
 * A package.json's licence: `license`, or the older `{type}` and `licenses: [{type}]` forms (read as OR).
 * @param {{license?: unknown, licenses?: unknown}} manifest
 * @returns {string | undefined}
 */
export function licenceOf(manifest) {
  /** @param {unknown} value */
  const text = (value) => {
    if (typeof value === 'string') return value
    if (value && typeof value === 'object' && 'type' in value && typeof value.type === 'string') return value.type
    return undefined
  }
  const own = text(manifest.license)
  if (own) return own
  if (!Array.isArray(manifest.licenses)) return undefined
  const types = manifest.licenses.map(text).filter((type) => type !== undefined)
  return types.length > 0 ? types.join(' OR ') : undefined
}

/**
 * @param {string} licence
 */
function permits(licence) {
  try {
    return allowed(licence)
  } catch {
    return false
  }
}

function main() {
  const root = join(dirname(fileURLToPath(import.meta.url)), '..')
  /** @type {string[]} */
  const refused = []

  const cargo = ['metadata', '--format-version', '1', '--locked']
  const metadata = JSON.parse(execFileSync('cargo', cargo, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 }))
  const crates = shippedCrates(metadata, ['desk-app', 'shade-desk'])
  for (const krate of crates) {
    if (!krate.license) refused.push(`crate ${krate.name} ${krate.version}: names no licence`)
    else if (!permits(krate.license)) refused.push(`crate ${krate.name} ${krate.version}: ${krate.license}`)
  }

  const store = join(root, 'node_modules', '.pnpm')
  if (!existsSync(store)) throw new Error('node_modules/.pnpm is missing: run pnpm install first')
  const licences = installedLicences(store)
  const packages = shippedPackages(readFileSync(join(root, 'pnpm-lock.yaml'), 'utf8'))
  let elsewhere = 0
  for (const [key, { optional }] of packages) {
    if (!licences.has(key)) {
      // An optional package for another platform (a native build's binary) is not installed here.
      if (optional) elsewhere++
      else refused.push(`npm ${key}: in pnpm-lock.yaml but not installed`)
      continue
    }
    const licence = licences.get(key) ?? STATED.get(key)
    if (!licence) refused.push(`npm ${key}: names no licence`)
    else if (!permits(licence)) refused.push(`npm ${key}: ${licence}`)
  }

  const checked = `${crates.length} crates and ${packages.size - elsewhere} npm packages`
  const skipped =
    elsewhere > 0 ? ` (${elsewhere} optional npm packages for other platforms are not installed here)` : ''
  if (refused.length > 0) {
    console.error(`Licences not allowed, of ${checked}${skipped}:\n${refused.map((line) => `  ${line}`).join('\n')}`)
    process.exit(1)
  }
  console.log(`Every licence allowed: ${checked}${skipped}.`)
}

if (import.meta.main) main()
