import assert from 'node:assert/strict'
import { test } from 'node:test'
import { publicFeedUrls } from '../../scripts/updater-feed-urls.mjs'

// The asset listing of the published v0.1.19 release, as the GitHub API returns it (ids and names read from the
// release on 22 December 2026), and the feed tauri-action v1 wrote for it: every platform's url an api.github.com
// asset URL.
const repo = 'shadehq-dev/shade-desk'
const tag = 'v0.1.19'
const download = (name) => `https://github.com/${repo}/releases/download/${tag}/${name}`
const assets = [
  { id: 913897801, name: 'Shade.Desk_0.1.19_amd64.AppImage' },
  { id: 913897526, name: 'Shade.Desk_0.1.19_amd64.deb' },
  { id: 913897655, name: 'Shade.Desk-0.1.19-1.x86_64.rpm' },
  { id: 913900977, name: 'Shade.Desk_0.1.19_x64.app.tar.gz' },
  { id: 913902289, name: 'Shade.Desk_0.1.19_x64-setup.exe' },
  { id: 913902124, name: 'Shade.Desk_0.1.19_x64_en-US.msi' },
  { id: 913908356, name: 'Shade.Desk_0.1.19_aarch64.app.tar.gz' },
  { id: 913908621, name: 'latest.json' },
].map((asset) => ({ ...asset, browser_download_url: download(asset.name) }))

const apiUrl = (id) => `https://api.github.com/repos/${repo}/releases/assets/${id}`
const feed = {
  version: '0.1.19',
  notes: 'Install the file for your system.',
  pub_date: '2026-12-21T04:03:49.157Z',
  platforms: {
    'linux-x86_64': { signature: 'sig-appimage', url: apiUrl(913897801) },
    'linux-x86_64-appimage': { signature: 'sig-appimage', url: apiUrl(913897801) },
    'linux-x86_64-deb': { signature: 'sig-deb', url: apiUrl(913897526) },
    'linux-x86_64-rpm': { signature: 'sig-rpm', url: apiUrl(913897655) },
    'darwin-x86_64': { signature: 'sig-x64-app', url: apiUrl(913900977) },
    'darwin-x86_64-app': { signature: 'sig-x64-app', url: apiUrl(913900977) },
    'windows-x86_64': { signature: 'sig-nsis', url: apiUrl(913902289) },
    'windows-x86_64-nsis': { signature: 'sig-nsis', url: apiUrl(913902289) },
    'windows-x86_64-msi': { signature: 'sig-msi', url: apiUrl(913902124) },
    'darwin-aarch64': { signature: 'sig-aarch64-app', url: apiUrl(913908356) },
    'darwin-aarch64-app': { signature: 'sig-aarch64-app', url: apiUrl(913908356) },
  },
}

test('every platform url becomes the public download of the asset the API url named', () => {
  const fixed = publicFeedUrls(feed, assets, repo)
  const expected = {
    'linux-x86_64': 'Shade.Desk_0.1.19_amd64.AppImage',
    'linux-x86_64-appimage': 'Shade.Desk_0.1.19_amd64.AppImage',
    'linux-x86_64-deb': 'Shade.Desk_0.1.19_amd64.deb',
    'linux-x86_64-rpm': 'Shade.Desk-0.1.19-1.x86_64.rpm',
    'darwin-x86_64': 'Shade.Desk_0.1.19_x64.app.tar.gz',
    'darwin-x86_64-app': 'Shade.Desk_0.1.19_x64.app.tar.gz',
    'windows-x86_64': 'Shade.Desk_0.1.19_x64-setup.exe',
    'windows-x86_64-nsis': 'Shade.Desk_0.1.19_x64-setup.exe',
    'windows-x86_64-msi': 'Shade.Desk_0.1.19_x64_en-US.msi',
    'darwin-aarch64': 'Shade.Desk_0.1.19_aarch64.app.tar.gz',
    'darwin-aarch64-app': 'Shade.Desk_0.1.19_aarch64.app.tar.gz',
  }
  for (const [key, name] of Object.entries(expected)) {
    assert.equal(fixed.platforms[key].url, download(name), key)
  }
})

test('nothing else in the feed changes: keys, signatures, notes, version, date', () => {
  const fixed = publicFeedUrls(feed, assets, repo)
  assert.equal(fixed.version, feed.version)
  assert.equal(fixed.notes, feed.notes)
  assert.equal(fixed.pub_date, feed.pub_date)
  assert.deepEqual(Object.keys(fixed.platforms), Object.keys(feed.platforms))
  for (const key of Object.keys(feed.platforms)) {
    assert.equal(fixed.platforms[key].signature, feed.platforms[key].signature, key)
  }
})

test('a feed already on public urls is left alone', () => {
  const once = publicFeedUrls(feed, assets, repo)
  assert.deepEqual(publicFeedUrls(once, assets, repo), once)
})

test('a url naming an asset the release does not have is refused', () => {
  const broken = { platforms: { 'linux-x86_64': { signature: 's', url: apiUrl(1) } } }
  assert.throws(() => publicFeedUrls(broken, assets, repo), /asset 1/)
})

test('a url that is neither this repo’s API asset url nor a public download is refused', () => {
  const foreign = { platforms: { 'linux-x86_64': { signature: 's', url: 'https://api.github.com/repos/other/repo/releases/assets/913897526' } } }
  assert.throws(() => publicFeedUrls(foreign, assets, repo), /cannot account for/)
  const elsewhere = { platforms: { 'linux-x86_64': { signature: 's', url: 'https://example.com/x.deb' } } }
  assert.throws(() => publicFeedUrls(elsewhere, assets, repo), /cannot account for/)
})
