// @vitest-environment node
import { spawnSync } from 'node:child_process'
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

const REPO_ROOT = resolve(__dirname, '../../..')

// Stand-in for node_modules/.bin/tauri: records its arguments, lays out what a
// real `tauri build` leaves behind, and exits with $FAKE_TAURI_EXIT.
const FAKE_TAURI = `#!/bin/sh
printf '%s\\n' "$*" > "$PWD/tauri-args.txt"
R="$PWD/src-tauri/target/release"
mkdir -p "$R/deps" "$R/build/foo" "$R/bundle/macos/Buddy.app/Contents" "$R/bundle/dmg" "$R/bundle/share/create-dmg/support" "$PWD/dist"
touch "$R/deps/libfoo.rlib" "$R/buddy" "$R/buddy.d" "$R/bundle/macos/Buddy.app/Contents/Info.plist"
touch "$R/bundle/dmg/Buddy_1.0.0_aarch64.dmg" "$R/bundle/dmg/bundle_dmg.sh" "$R/bundle/dmg/icon.icns"
touch "$R/bundle/macos/rw.1.Buddy_1.0.0_aarch64.dmg" "$PWD/dist/index.html"
exit "\${FAKE_TAURI_EXIT:-0}"
`

function touch(path: string, content = 'x'): void {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, content)
}

describe('scripts/build.sh', () => {
  let base: string
  let repo: string
  let release: string

  function build(args: string[] = [], env: Record<string, string> = {}): { code: number; out: string } {
    const r = spawnSync('/bin/bash', [join(repo, 'scripts/build.sh'), ...args], {
      cwd: repo,
      encoding: 'utf8',
      env: { ...process.env, ...env },
      stdio: ['ignore', 'pipe', 'pipe']
    })
    return { code: r.status ?? -1, out: `${r.stdout}${r.stderr}` }
  }

  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'buddy-build-'))
    repo = join(base, 'repo')
    release = join(repo, 'src-tauri/target/release')
    mkdirSync(join(repo, 'scripts'), { recursive: true })
    copyFileSync(join(REPO_ROOT, 'scripts/build.sh'), join(repo, 'scripts/build.sh'))
    copyFileSync(join(REPO_ROOT, 'scripts/clean.sh'), join(repo, 'scripts/clean.sh'))
    touch(join(repo, 'node_modules/.bin/tauri'), FAKE_TAURI)
    chmodSync(join(repo, 'node_modules/.bin/tauri'), 0o755)
    touch(join(repo, 'package.json'), '{}')
    touch(join(repo, 'src-tauri/Cargo.toml'))
    touch(join(repo, 'src-tauri/tauri.conf.json'), '{}')
    touch(join(repo, 'src-tauri/target/CACHEDIR.TAG'))
  })

  afterEach(() => {
    rmSync(base, { recursive: true, force: true })
  })

  it('keeps only the products after a successful build', () => {
    const { code } = build()
    expect(code).toBe(0)
    for (const kept of ['buddy', 'bundle/macos/Buddy.app/Contents/Info.plist', 'bundle/dmg/Buddy_1.0.0_aarch64.dmg']) {
      expect(existsSync(join(release, kept)), kept).toBe(true)
    }
    for (const gone of [
      'deps',
      'build',
      'buddy.d',
      'bundle/share',
      'bundle/dmg/bundle_dmg.sh',
      'bundle/dmg/icon.icns',
      'bundle/macos/rw.1.Buddy_1.0.0_aarch64.dmg'
    ]) {
      expect(existsSync(join(release, gone)), gone).toBe(false)
    }
    expect(existsSync(join(repo, 'dist'))).toBe(false)
  })

  it('forwards arguments to tauri build', () => {
    build(['--target', 'universal-apple-darwin'])
    expect(readFileSync(join(repo, 'tauri-args.txt'), 'utf8').trim()).toBe('build --target universal-apple-darwin')
  })

  it('keeps everything and propagates the exit code when the build fails', () => {
    const { code, out } = build([], { FAKE_TAURI_EXIT: '3' })
    expect(code).toBe(3)
    expect(out).toContain('build intermediates kept')
    expect(existsSync(join(release, 'deps/libfoo.rlib'))).toBe(true)
    expect(existsSync(join(release, 'bundle/macos/rw.1.Buddy_1.0.0_aarch64.dmg'))).toBe(true)
  })

  it('reports success with a warning when clean.sh refuses', () => {
    rmSync(join(repo, 'src-tauri/target/CACHEDIR.TAG'))
    const { code, out } = build()
    expect(code).toBe(0)
    expect(out).toContain('the build SUCCEEDED, but cleanup was refused')
    expect(existsSync(join(release, 'deps/libfoo.rlib'))).toBe(true)
  })

  it('skips cleanup with BUDDY_KEEP_BUILD_CACHE=1', () => {
    const { code } = build([], { BUDDY_KEEP_BUILD_CACHE: '1' })
    expect(code).toBe(0)
    expect(existsSync(join(release, 'deps/libfoo.rlib'))).toBe(true)
  })

  it('fails clearly when the tauri CLI is not installed', () => {
    rmSync(join(repo, 'node_modules'), { recursive: true })
    const { code, out } = build()
    expect(code).toBe(1)
    expect(out).toContain('pnpm install')
  })

  it('routes every packaging script through build.sh with the right target', () => {
    const { scripts } = JSON.parse(readFileSync(join(REPO_ROOT, 'package.json'), 'utf8')) as {
      scripts: Record<string, string>
    }
    expect(scripts['tauri:build']).toBe('bash scripts/build.sh')
    expect(scripts.dist).toBe('bash scripts/build.sh')
    expect(scripts['dist:arm64']).toBe('bash scripts/build.sh')
    expect(scripts['dist:intel']).toBe('bash scripts/build.sh --target x86_64-apple-darwin')
    expect(scripts['dist:universal']).toBe('bash scripts/build.sh --target universal-apple-darwin')
    expect(scripts['tauri:dev']).toBe('tauri dev')
  })
})
