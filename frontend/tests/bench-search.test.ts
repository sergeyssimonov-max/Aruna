import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

describe('search benchmark', () => {
  it('preserves an existing file beside the inventory', () => {
    const dir = mkdtempSync(join(tmpdir(), 'aruna-search-'))
    try {
      writeFileSync(join(dir, 'manifest.json'), JSON.stringify({ inventory: 'fixture.html' }))
      writeFileSync(join(dir, 'fixture.html'), '<body></body>')
      const existing = join(dir, 'bench-search.html')
      writeFileSync(existing, 'existing file')
      const run = spawnSync(process.execPath, ['scripts/bench-search.ts', dir, 'chrome'], {
        env: { ...process.env, ARUNA_CHROME: process.execPath },
        encoding: 'utf8',
      })
      expect(run.status).toBe(1)
      expect(run.stderr).toContain('EEXIST')
      expect(readFileSync(existing, 'utf8')).toBe('existing file')
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  })
})
