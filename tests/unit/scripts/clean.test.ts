// @vitest-environment node
import { execFileSync, spawn } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

const SCRIPT = resolve(__dirname, '../../../scripts/clean.sh')

function touch(path: string, content = 'x'): void {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, content)
}

function run(repo: string, ...args: string[]): { code: number; out: string } {
  return runIn(repo, repo, ...args)
}

function runIn(cwd: string, repo: string, ...args: string[]): { code: number; out: string } {
  try {
    const out = execFileSync('/bin/bash', [join(repo, 'scripts/clean.sh'), ...args], {
      cwd,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe']
    })
    return { code: 0, out }
  } catch (err) {
    const e = err as { status: number; stdout: string; stderr: string }
    return { code: e.status, out: `${e.stdout}${e.stderr}` }
  }
}

describe('scripts/clean.sh', () => {
  let base: string
  let repo: string
  let target: string
  let outside: string

  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'buddy-clean-'))
    repo = join(base, 'repo')
    outside = join(base, 'outside')
    target = join(repo, 'src-tauri/target')
    mkdirSync(join(repo, 'scripts'), { recursive: true })
    copyFileSync(SCRIPT, join(repo, 'scripts/clean.sh'))
    touch(join(repo, 'package.json'), '{}')
    touch(join(repo, 'src-tauri/Cargo.toml'))
    touch(join(repo, 'src-tauri/tauri.conf.json'), '{}')
    touch(join(repo, 'src-tauri/src/main.rs'))
    touch(join(repo, 'node_modules/pkg/index.js'))
    touch(join(repo, 'dist/index.html'))
    touch(join(target, 'CACHEDIR.TAG'))
    touch(join(target, 'debug/deps/libfoo.rlib'))
    touch(join(target, 'release/deps/libfoo.rlib'))
    touch(join(target, 'release/build/foo/out'))
    touch(join(target, 'release/incremental/foo'))
    touch(join(target, 'release/.fingerprint/foo'))
    touch(join(target, 'release/buddy'))
    touch(join(target, 'release/buddy.d'))
    touch(join(target, 'release/bundle/macos/Buddy.app/Contents/Info.plist'))
    touch(join(target, 'release/bundle/macos/rw.123.Buddy_1.0.0_aarch64.dmg'))
    touch(join(target, 'release/bundle/dmg/Buddy_1.0.0_aarch64.dmg'))
    touch(join(target, 'x86_64-apple-darwin/release/deps/libbar.rlib'))
    touch(join(target, 'x86_64-apple-darwin/release/bundle/dmg/Buddy_1.0.0_x64.dmg'))
    touch(join(outside, 'precious.txt'))
  })

  afterEach(() => {
    rmSync(base, { recursive: true, force: true })
  })

  it('dry run lists candidates without deleting anything', () => {
    const { code, out } = run(repo)
    expect(code).toBe(0)
    expect(out).toContain('src-tauri/target/debug')
    expect(out).toContain('dry run')
    expect(existsSync(join(target, 'debug'))).toBe(true)
    expect(existsSync(join(repo, 'dist'))).toBe(true)
  })

  it('--yes removes intermediates and keeps release binaries and bundles', () => {
    const { code } = run(repo, '--yes')
    expect(code).toBe(0)
    for (const gone of [
      'debug',
      'release/deps',
      'release/build',
      'release/incremental',
      'release/.fingerprint',
      'release/buddy.d',
      'release/bundle/macos/rw.123.Buddy_1.0.0_aarch64.dmg',
      'x86_64-apple-darwin/release/deps'
    ]) {
      expect(existsSync(join(target, gone)), gone).toBe(false)
    }
    for (const kept of [
      'CACHEDIR.TAG',
      'release/buddy',
      'release/bundle/macos/Buddy.app/Contents/Info.plist',
      'release/bundle/dmg/Buddy_1.0.0_aarch64.dmg',
      'x86_64-apple-darwin/release/bundle/dmg/Buddy_1.0.0_x64.dmg'
    ]) {
      expect(existsSync(join(target, kept)), kept).toBe(true)
    }
    expect(existsSync(join(repo, 'dist'))).toBe(false)
    expect(existsSync(join(repo, 'node_modules/pkg/index.js'))).toBe(true)
    expect(existsSync(join(repo, 'src-tauri/src/main.rs'))).toBe(true)
  })

  it('keeps the bundle of a `tauri build --debug` and drops DMG tooling', () => {
    touch(join(target, 'debug/bundle/macos/Buddy.app/Contents/Info.plist'))
    touch(join(target, 'debug/buddy'))
    touch(join(target, 'release/bundle/dmg/bundle_dmg.sh'))
    touch(join(target, 'release/bundle/share/create-dmg/support/template.applescript'))
    const { code } = run(repo, '--yes')
    expect(code).toBe(0)
    expect(existsSync(join(target, 'debug/bundle/macos/Buddy.app/Contents/Info.plist'))).toBe(true)
    expect(existsSync(join(target, 'debug/buddy'))).toBe(true)
    expect(existsSync(join(target, 'debug/deps'))).toBe(false)
    expect(existsSync(join(target, 'release/bundle/dmg/bundle_dmg.sh'))).toBe(false)
    expect(existsSync(join(target, 'release/bundle/share'))).toBe(false)
    expect(existsSync(join(target, 'release/bundle/dmg/Buddy_1.0.0_aarch64.dmg'))).toBe(true)
  })

  it('--all --yes removes the whole target dir only', () => {
    const { code } = run(repo, '--all', '--yes')
    expect(code).toBe(0)
    expect(existsSync(target)).toBe(false)
    expect(existsSync(join(repo, 'src-tauri/Cargo.toml'))).toBe(true)
    expect(existsSync(join(repo, 'node_modules/pkg/index.js'))).toBe(true)
  })

  it('removes a symlinked intermediate without touching what it points to', () => {
    rmSync(join(target, 'release/deps'), { recursive: true })
    symlinkSync(outside, join(target, 'release/deps'))
    const { code } = run(repo, '--yes')
    expect(code).toBe(0)
    expect(existsSync(join(outside, 'precious.txt'))).toBe(true)
  })

  it('refuses a symlinked target dir', () => {
    rmSync(target, { recursive: true })
    touch(join(outside, 'CACHEDIR.TAG'))
    symlinkSync(outside, target)
    const { code, out } = run(repo, '--all', '--yes')
    expect(code).toBe(1)
    expect(out).toContain('symlink')
    expect(existsSync(join(outside, 'precious.txt'))).toBe(true)
  })

  it('refuses a target dir without CACHEDIR.TAG', () => {
    rmSync(join(target, 'CACHEDIR.TAG'))
    const { code } = run(repo, '--yes')
    expect(code).toBe(1)
    expect(existsSync(join(target, 'debug'))).toBe(true)
  })

  it('refuses to run outside a buddy-tauri checkout', () => {
    rmSync(join(repo, 'src-tauri/tauri.conf.json'))
    const { code } = run(repo, '--yes')
    expect(code).toBe(1)
    expect(existsSync(join(target, 'debug'))).toBe(true)
  })

  it('refuses while a process runs from the target dir', () => {
    const child = spawn('tail', ['-f', join(target, 'CACHEDIR.TAG')], { stdio: 'ignore' })
    try {
      execFileSync('/bin/sleep', ['0.3'])
      const { code, out } = run(repo, '--yes')
      expect(code).toBe(1)
      expect(out).toContain('still running')
      expect(existsSync(join(target, 'debug'))).toBe(true)
    } finally {
      child.kill()
    }
  })

  it('refuses while an executable from target runs via a relative path', (ctx) => {
    const src = join(base, 'spin.c')
    const bin = join(target, 'debug/spin')
    writeFileSync(src, 'int main(void){for(;;){}}\n')
    try {
      execFileSync('/usr/bin/cc', ['-o', bin, src], { stdio: 'ignore' })
    } catch {
      ctx.skip()
    }
    const child = spawn('./spin', [], { cwd: join(target, 'debug'), stdio: 'ignore' })
    try {
      execFileSync('/bin/sleep', ['0.5'])
      const { code, out } = run(repo, '--yes')
      expect(code).toBe(1)
      expect(out).toContain('still running')
      expect(existsSync(bin)).toBe(true)
      expect(child.exitCode).toBeNull()
      expect(child.signalCode).toBeNull()
    } finally {
      child.kill('SIGKILL')
    }
  }, 30_000)

  it('refuses while a process has its working directory inside target', () => {
    const child = spawn('/bin/sleep', ['30'], { cwd: join(target, 'release'), stdio: 'ignore' })
    try {
      execFileSync('/bin/sleep', ['0.3'])
      const { code, out } = run(repo, '--yes')
      expect(code).toBe(1)
      expect(out).toContain(`pid ${child.pid}`)
      expect(existsSync(join(target, 'release/deps'))).toBe(true)
    } finally {
      child.kill()
    }
  })

  it('refuses when invoked from inside target', () => {
    const { code, out } = runIn(join(target, 'debug'), repo, '--yes')
    expect(code).toBe(1)
    expect(out).toContain('cd elsewhere')
    expect(existsSync(join(target, 'debug'))).toBe(true)
  })

  it('rejects unknown options', () => {
    expect(run(repo, '--force').code).toBe(2)
  })
})
