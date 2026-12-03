import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFileSync, readdirSync } from 'node:fs'
import { basename, join, relative, isAbsolute } from 'node:path'
import type { BuildReport, CorpusLocation } from '../src/bindings'
import { expectReader } from './corpus.lifecycle'

declare global {
  interface Window {
    arunaUpgrade?: { report: BuildReport } | { error: string }
  }
}

function tree(root: string) {
  const files = new Map<string, string>()
  function visit(path: string) {
    for (const entry of readdirSync(path, { withFileTypes: true })) {
      const child = join(path, entry.name)
      if (entry.isDirectory()) visit(child)
      else if (entry.isFile())
        files.set(
          relative(root, child),
          createHash('sha256').update(readFileSync(child)).digest('hex'),
        )
      else throw new Error('Unexpected non-file in the library')
    }
  }
  visit(root)
  return files
}

// Opt in with a real, previously published Beta 0.3 package. The runner copies
// it to an isolated home. This test exercises the live collection, including
// editions published after Beta 0.4; its expected counts come from the new package.
export function editionUpgrade(): void {
  describe('updating an installed edition', () => {
    it('reads Beta 0.3 first, then updates on request and preserves its files', async () => {
      const old = process.env.ARUNA_E2E_PREVIOUS_LIBRARY
      const root = process.env.ARUNA_E2E_ROOT
      if (!old || !root)
        throw new Error('The upgrade scenario needs an isolated home and a Beta 0.3 package')
      await expectReader()
      const previous = (await browser.tauri.execute(({ core }) =>
        core.invoke('corpus_location'),
      )) as CorpusLocation
      assert.equal(previous.package, join(root, 'home', 'Downloads', 'TLHdig_Beta_0.3'))
      // Until the menu action exists, exercise the two explicit update commands
      // independently of startup. Avoid keeping a WebDriver request open for the PDF phase.
      await browser.tauri.execute(({ core }, path) => {
        void core
          .invoke('corpus_update', { path })
          .then((available) => {
            if (!available) throw new Error('Zenodo did not report a newer edition')
            return core.invoke('build_update', { path })
          })
          .then((report) => {
            window.arunaUpgrade = { report: report as BuildReport }
          })
          .catch((error: unknown) => {
            window.arunaUpgrade = {
              error: error instanceof Error ? error.message : JSON.stringify(error),
            }
          })
      }, previous.package)
      await browser.waitUntil(async () => browser.execute(() => !!window.arunaUpgrade), {
        timeout: 540_000,
        interval: 500,
        timeoutMsg: 'The requested library update did not finish',
      })
      const outcome = await browser.execute(() => window.arunaUpgrade)
      if (!outcome || 'error' in outcome) throw new Error(outcome?.error ?? 'Missing update result')
      await expectReader()
      await browser.refresh()
      // The driver acknowledges reload before WebKit replaces the old document.
      await browser.waitUntil(async () => browser.execute(() => !window.arunaUpgrade))
      await expectReader()
      const location = (await browser.tauri.execute(({ core }) =>
        core.invoke('corpus_location'),
      )) as CorpusLocation
      const within = relative(root, location.package)
      expect(within && !within.startsWith('..') && !isAbsolute(within)).toBe(true)
      const manifest = JSON.parse(readFileSync(join(location.package, 'manifest.json'), 'utf8'))
      expect(manifest.source.zenodo.index).toBeGreaterThan(1)
      expect(manifest.source.archive_md5).toBe(manifest.source.zenodo.md5)
      expect(manifest.pdfs.built + manifest.pdfs.refused).toBe(manifest.counts.documents)
      const inventory = readFileSync(location.inventory, 'utf8')
      expect(manifest.package).not.toBe('TLHdig')
      if (manifest.source.zenodo.record === 24373727)
        expect(manifest.package).toBe('TLHdig_Beta_0.4')
      expect(basename(location.package)).toBe(manifest.package)
      expect(basename(location.inventory)).toBe(manifest.package + '.html')
      expect(manifest.inventory).toBe(basename(location.inventory))
      expect(inventory).toContain(manifest.source.zenodo.date)
      expect(inventory).not.toContain('DOI 10.5281/zenodo.')
      expect(inventory).not.toContain('CC BY 4.0')
      expect(location.package).toBe(outcome.report.package)
      expect(location.inventory).toBe(outcome.report.inventory)
      expect(outcome.report.documents).toBe(manifest.counts.documents)
      expect(outcome.report.groups).toBe(manifest.groups.length)
      await browser.tauri.execute(
        ({ core }, path) => core.invoke('open_inventory', { path }),
        location.inventory,
      )
      const original = tree(old)
      const preserved = tree(join(location.downloads, 'TLHdig_Beta_0.3'))
      assert.equal(preserved.size, original.size, 'File count in the original library')
      for (const [path, hash] of original) assert.equal(preserved.get(path), hash, path)
      await $('.cth').click()
      await $('.frag').click()
      await $('.sheet').waitForDisplayed()
      console.info(
        'Published edition',
        manifest.source.zenodo.record,
        manifest.counts,
        manifest.pdfs,
        preserved.size,
        'legacy files verified',
      )
    }).timeout(600_000)
  })
}
