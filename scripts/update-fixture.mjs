// Make two disposable releases from a local package. Never load a production secret.
import { generateKeyPairSync } from 'node:crypto'
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { release } from './release-sign.mjs'

const [root, version] = process.argv.slice(2)
const { publicKey, privateKey } = generateKeyPairSync('ed25519')
const raw = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url')
const secret = privateKey.export({ format: 'der', type: 'pkcs8' }).toString('base64')
const stem = 'ExileChecker-' + version
const sums = readFileSync(join('release', stem + '.sha256'), 'utf8')
for (const v of [version, '9999.0.0']) {
  const dir = join(root, v)
  mkdirSync(dir)
  const name = 'ExileChecker-' + v
  copyFileSync(join('release', stem + '-windows-x64.zip'), join(dir, name + '-windows-x64.zip'))
  copyFileSync(join(root, 'original', 'ExileChecker.exe'), join(dir, 'ExileChecker.exe'))
  writeFileSync(join(dir, name + '.sha256'), sums.replace(stem, name), { flag: 'wx' })
  release('sign', v, dir, raw, secret)
}
writeFileSync(join(root, 'source/crates/app/release-ed25519.pub'), raw, { flag: 'wx' })
