// The updater feed's platform URLs as the public downloads, not GitHub API asset URLs.
// tauri-action v1 (`uploadUpdaterJson` in .github/workflows/release.yml) writes each platform's `url` as
// https://api.github.com/repos/<owner>/<repo>/releases/assets/<id>, which draws on the anonymous API rate limit
// (60 requests an hour per IP) instead of the public download address. This script rewrites those URLs to the
// asset's `browser_download_url` — https://github.com/<owner>/<repo>/releases/download/<tag>/<file> — and changes
// nothing else in the feed: the platform keys, signatures, notes and date stay as tauri-action wrote them. The
// release workflow runs it in the `feed` job, after the builds, and uploads the result over the feed tauri-action
// made. Run by hand against a published release (read-only): GITHUB_TOKEN=<token> GITHUB_REPOSITORY=shadehq-dev/shade-desk
// node scripts/updater-feed-urls.mjs v0.1.19 /tmp/latest.json
import { writeFileSync } from 'node:fs'

const API = 'https://api.github.com'

/**
 * The feed with every platform's `url` in the public downloads form. `feed` is latest.json as parsed, `assets` the
 * release's asset listing (each with `id`, `name` and `browser_download_url`), `repo` as `<owner>/<name>`. A platform
 * already on a public URL is left as it is; anything else is refused loudly. Throws on a URL it cannot account for.
 */
export function publicFeedUrls(feed, assets, repo) {
  const byId = new Map(assets.map((asset) => [asset.id, asset]))
  const apiPrefix = `${API}/repos/${repo}/releases/assets/`
  const publicPrefix = `https://github.com/${repo}/releases/download/`
  const platforms = {}
  for (const [key, platform] of Object.entries(feed.platforms)) {
    let url = platform.url
    if (url.startsWith(apiPrefix)) {
      const id = Number(url.slice(apiPrefix.length))
      const asset = byId.get(id)
      if (!asset) throw new Error(`${key}: the feed names asset ${id}, which the release ${repo} does not have`)
      url = asset.browser_download_url
    }
    if (!url.startsWith(publicPrefix)) throw new Error(`${key}: cannot account for the url ${url}`)
    platforms[key] = { ...platform, url }
  }
  return { ...feed, platforms }
}

async function main() {
  const [tag, out] = process.argv.slice(2)
  if (!tag || !out) throw new Error('usage: node scripts/updater-feed-urls.mjs <tag> <out-file>')
  const repo = process.env.GITHUB_REPOSITORY
  if (!repo) throw new Error('GITHUB_REPOSITORY is not set (GitHub Actions sets it)')
  const token = process.env.GITHUB_TOKEN ?? process.env.GH_TOKEN
  if (!token) throw new Error('GITHUB_TOKEN (or GH_TOKEN) is not set')
  const headers = { Authorization: `Bearer ${token}`, 'User-Agent': 'shade-desk release' }

  // List, not get-by-tag: a manual run's release is a draft, which the by-tag route does not answer.
  const listed = await fetch(`${API}/repos/${repo}/releases?per_page=100`, { headers })
  if (!listed.ok) throw new Error(`listing the releases of ${repo}: ${listed.status}`)
  const release = (await listed.json()).find((each) => each.tag_name === tag)
  if (!release) throw new Error(`no release tagged ${tag} in ${repo}`)
  const feedAsset = release.assets.find((asset) => asset.name === 'latest.json')
  if (!feedAsset) throw new Error(`the release ${tag} has no latest.json asset`)

  const answer = await fetch(`${API}/repos/${repo}/releases/assets/${feedAsset.id}`, {
    headers: { ...headers, Accept: 'application/octet-stream' },
  })
  if (!answer.ok) throw new Error(`downloading the feed of ${tag}: ${answer.status}`)
  const fixed = publicFeedUrls(await answer.json(), release.assets, repo)
  writeFileSync(out, JSON.stringify(fixed, null, 2))
  for (const [key, platform] of Object.entries(fixed.platforms)) console.log(`${key}: ${platform.url}`)
}

if (import.meta.main) main()
