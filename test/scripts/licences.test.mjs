import assert from 'node:assert/strict'
import { test } from 'node:test'
import { allowed, licenceOf, shippedCrates, shippedPackages } from '../../scripts/licences.mjs'

test('one allowed side of an OR is enough, every side of an AND is needed', () => {
  assert.equal(allowed('MIT'), true)
  assert.equal(allowed('GPL-3.0-only'), false)
  assert.equal(allowed('MIT OR Apache-2.0 OR LGPL-2.1-or-later'), true)
  assert.equal(allowed('(BSD-3-Clause OR GPL-2.0)'), true)
  assert.equal(allowed('(MIT OR Apache-2.0) AND Unicode-3.0'), true)
  assert.equal(allowed('MIT AND GPL-2.0'), false)
  assert.equal(allowed('GPL-2.0 OR MIT AND LGPL-3.0'), false)
})

test("cargo's old slash reads as OR, and an exception goes with its licence", () => {
  assert.equal(allowed('MIT/Apache-2.0'), true)
  assert.equal(allowed('Apache-2.0 / MIT'), true)
  assert.equal(allowed('Apache-2.0 WITH LLVM-exception'), true)
  assert.equal(allowed('GPL-2.0 WITH Classpath-exception-2.0'), false)
})

test('an expression it cannot read is refused loudly', () => {
  assert.throws(() => allowed('(MIT'), /unbalanced/)
  assert.throws(() => allowed('MIT OR'), /unreadable/)
  assert.throws(() => allowed('SEE LICENSE IN LICENSE.md'), /unreadable/)
})

test("a package.json's licence in its current and older forms", () => {
  assert.equal(licenceOf({ license: 'ISC' }), 'ISC')
  assert.equal(licenceOf({ license: { type: 'MIT' } }), 'MIT')
  assert.equal(licenceOf({ licenses: [{ type: 'MIT' }, { type: 'Apache-2.0' }] }), 'MIT OR Apache-2.0')
  assert.equal(licenceOf({}), undefined)
})

test('the crates shipped are the normal dependencies of the roots, not dev or build ones', () => {
  /** @param {string} name @param {...[string, string | null]} deps */
  const node = (name, ...deps) => ({ id: name, deps: deps.map(([pkg, kind]) => ({ pkg, dep_kinds: [{ kind }] })) })
  const crate = (/** @type {string} */ name) => ({ id: name, name, version: '1.0.0', license: 'MIT' })
  const metadata = {
    packages: ['app', 'core', 'serde', 'tester', 'cc', 'unused'].map(crate),
    resolve: {
      nodes: [
        node('app', ['core', null], ['tester', 'dev'], ['cc', 'build']),
        node('core', ['serde', null]),
        node('serde'),
        node('tester'),
        node('cc'),
        node('unused'),
      ],
    },
  }
  assert.deepEqual(shippedCrates(metadata, ['app']).map((c) => c.name).sort(), ['app', 'core', 'serde'])
})

test("the npm packages shipped are the root's dependencies and theirs, without the peers' suffix", () => {
  const lockfile = `---
lockfileVersion: '9.0'

importers:

  .:
    packageManagerDependencies:
      pnpm:
        specifier: 12.18.0
        version: 12.18.0

snapshots:

  pnpm@12.18.0: {}

---
lockfileVersion: '9.0'

importers:

  .:
    dependencies:
      vue:
        specifier: 3.5.45
        version: 3.5.45(typescript@6.0.3)
    devDependencies:
      vue-tsc:
        specifier: 3.3.14
        version: 3.3.14(typescript@6.0.3)

packages:

  vue@3.5.45:
    resolution: {integrity: sha512-x}

snapshots:

  '@vue/shared@3.5.45': {}

  string-width-cjs@4.2.3: {}

  vue@3.5.45(typescript@6.0.3):
    dependencies:
      '@vue/shared': 3.5.45
      wrap: string-width-cjs@4.2.3
    optionalDependencies:
      fsevents: 2.3.3

  fsevents@2.3.3: {}

  vue-tsc@3.3.14(typescript@6.0.3):
    dependencies:
      typescript: 6.0.3
`
  assert.deepEqual(
    [...shippedPackages(lockfile)].sort(),
    [
      ['@vue/shared@3.5.45', { optional: false }],
      ['fsevents@2.3.3', { optional: true }],
      ['string-width-cjs@4.2.3', { optional: false }],
      ['vue@3.5.45', { optional: false }],
    ],
  )
})
