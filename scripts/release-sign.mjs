// Release runner only. No package-manager install or child process in the signing step.
import { createHash, createPrivateKey, createPublicKey, sign, verify } from 'node:crypto'
import { lstatSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

function check(condition, message) {
  if (!condition) throw new Error(message)
}

function read(path, max) {
  const stat = lstatSync(path)
  check(stat.isFile() && stat.size > 0 && stat.size <= max, 'Invalid release file or size')
  return readFileSync(path)
}

function digest(bytes) {
  return createHash('sha256').update(bytes).digest('hex')
}

function decodeKey(secret) {
  check(secret, 'Missing EXILECHECKER_SIGNING_KEY in the release environment')
  const der = Buffer.from(secret, 'base64')
  try {
    check(der.toString('base64') === secret, 'Invalid key encoding')
    return createPrivateKey({ key: der, format: 'der', type: 'pkcs8' })
  } catch {
    throw new Error('Expected base64 Ed25519 PKCS#8 DER')
  } finally {
    der.fill(0)
  }
}

export function release(mode, version, dir, publicBytes, secret) {
  check(['sign', 'verify'].includes(mode), 'Expected sign or verify')
  const n = '(?:0|[1-9][0-9]*)'
  const part = '(?:' + n + '|[0-9]*[A-Za-z-][A-Za-z0-9-]*)'
  const valid = new RegExp('^' + n + '\\.' + n + '\\.' + n + '(?:-' + part + '(?:\\.' + part + ')*)?$')
  check(version && version.length <= 64 && valid.test(version), 'Invalid release version')
  const stem = 'ExileChecker-' + version
  const zip = stem + '-windows-x64.zip'
  const sums = join(dir, stem + '.sha256')
  const manifest = read(sums, 1024)
  const exeHash = digest(read(join(dir, 'ExileChecker.exe'), 15 * 1024 * 1024 - 1))
  const zipHash = digest(read(join(dir, zip), 32 * 1024 * 1024))
  const expected = exeHash + '  ExileChecker.exe\n' + zipHash + '  ' + zip + '\n'
  check(manifest.equals(Buffer.from(expected)), 'Checksum, version or manifest format mismatch')
  check(publicBytes.length === 32, 'Expected a raw 32-byte public key')
  const key = createPublicKey({ format: 'jwk', key: {
    kty: 'OKP', crv: 'Ed25519', x: publicBytes.toString('base64url')
  } })
  const file = sums + '.sig'
  if (mode === 'sign') {
    const privateKey = decodeKey(secret)
    check(privateKey.asymmetricKeyType === 'ed25519' && createPublicKey(privateKey).equals(key),
      'Signing key differs from the client public key')
    const signature = sign(null, manifest, privateKey)
    check(signature.length === 64 && verify(null, manifest, key, signature), 'Signature self-check failed')
    writeFileSync(file, signature, { flag: 'wx' })
  }
  const signature = read(file, 64)
  check(signature.length === 64 && verify(null, manifest, key, signature), 'Invalid release signature')
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    release(process.argv[2], process.argv[3], process.argv[4],
      read(new URL('../crates/app/release-ed25519.pub', import.meta.url), 32),
      process.env.EXILECHECKER_SIGNING_KEY)
    console.log('Verified both checksums and the Ed25519 signature.')
  } catch (error) {
    console.error(error.message)
    process.exitCode = 1
  }
}
