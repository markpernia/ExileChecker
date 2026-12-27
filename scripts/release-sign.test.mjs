import { test } from 'node:test'
import assert from 'node:assert/strict'
import { generateKeyPairSync, createHash } from 'node:crypto'
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { spawnSync } from 'node:child_process'
import { release } from './release-sign.mjs'

const version = '1.2.0-dev.15.5'
const stem = 'ExileChecker-' + version
const zip = stem + '-windows-x64.zip'
const exe = 'ExileChecker.exe'
const sums = stem + '.sha256'
const sig = sums + '.sig'

function keys() {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519')
  return {
    raw: Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url'),
    encoded: privateKey.export({ format: 'der', type: 'pkcs8' }).toString('base64')
  }
}

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), 'exilechecker-sign-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const file = name => join(dir, name)
  const manifest = [exe, zip].map(name => {
    writeFileSync(file(name), name)
    return createHash('sha256').update(name).digest('hex') + '  ' + name + '\n'
  }).join('')
  writeFileSync(file(sums), manifest)
  return { dir, file, manifest, ...keys() }
}

test('CLI signs once and independently verifies without the secret', t => {
  const { dir, file, raw, encoded } = fixture(t)
  mkdirSync(file('scripts'))
  mkdirSync(file('crates/app'), { recursive: true })
  copyFileSync(new URL('./release-sign.mjs', import.meta.url), file('scripts/release-sign.mjs'))
  writeFileSync(file('crates/app/release-ed25519.pub'), raw)
  function run(mode, secret) {
    return spawnSync(process.execPath, ['scripts/release-sign.mjs', mode, version, '.'], {
      cwd: dir, env: { ...process.env, EXILECHECKER_SIGNING_KEY: secret }, encoding: 'utf8'
    })
  }
  const signed = run('sign', encoded)
  assert.equal(signed.status, 0, signed.stderr)
  assert.equal(readFileSync(file(sig)).length, 64)
  assert.equal(run('verify').status, 0)
  assert.notEqual(run('sign', encoded).status, 0)
  writeFileSync(file(sig), Buffer.alloc(64))
  assert.notEqual(run('verify').status, 0)
})

test('missing, malformed and unrelated keys fail closed', t => {
  const { dir, raw, file } = fixture(t)
  for (const secret of [undefined, 'not-a-key', keys().encoded]) {
    assert.throws(() => release('sign', version, dir, raw, secret))
    assert.throws(() => readFileSync(file(sig)), { code: 'ENOENT' })
  }
})

test('manifest must have the exact version, filenames, hashes and LF endings', t => {
  const { dir, file, manifest, raw, encoded } = fixture(t)
  for (const change of [manifest.trim(), manifest.replaceAll('\n', '\r\n'),
    manifest + 'extra\n', manifest.replace(version, '9.9.9'), manifest.toUpperCase()]) {
    writeFileSync(file(sums), change)
    assert.throws(() => release('sign', version, dir, raw, encoded), /mismatch/)
  }
  for (const v of ['../test', '1.0.0+build', '01.2.3', '1.2.3-00']) {
    assert.throws(() => release('sign', v, dir, raw, encoded), /version/)
  }
})

for (const name of [exe, zip]) {
  test('rejects changed ' + name + ' at signing and verification', t => {
    const { dir, file, raw, encoded } = fixture(t)
    release('sign', version, dir, raw, encoded)
    writeFileSync(file(name), 'changed')
    assert.throws(() => release('sign', version, dir, raw, encoded), /mismatch/)
    assert.throws(() => release('verify', version, dir, raw), /mismatch/)
  })
}
