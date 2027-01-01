// Run on the signed app before notarization, or pipe in the release zip to
// verify and hash the exact archive passed on to the cask publisher.
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { createWriteStream, existsSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pipeline } from 'node:stream/promises'

function run(command, args) {
  const result = spawnSync(command, args, { encoding: 'utf8' })
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(command + ' failed: ' + result.stderr)
  return result.stderr
}

function verify(app) {
  run('codesign', ['--verify', '--deep', '--strict', app])
  let team
  for (const name of ['hushpen', 'hushpen-asr', 'hushpen-llm', 'hushpen-tts', 'hushpen_nano']) {
    const file = join(app, 'Contents/MacOS', name)
    if (!existsSync(file)) throw new Error('Missing release executable ' + name)
    run('codesign', ['--verify', '--strict', file])
    const info = run('codesign', ['-dvvv', file])
    const id = info.match(/^TeamIdentifier=([A-Z0-9]+)$/m)?.[1]
    team ??= id
    if (!id || id !== team || !/^Authority=Developer ID Application: /m.test(info)
        || !/^CodeDirectory .*flags=.*\([^)]*\bruntime\b/m.test(info) || !/^Timestamp=.+/m.test(info)) {
      throw new Error(name + ' needs the app’s Developer ID team, hardened runtime and a timestamp')
    }
  }
}

if (process.argv[2]) {
  verify(process.argv[2])
} else {
  const work = mkdtempSync(join(tmpdir(), 'hushpen_release_'))
  try {
    const zip = join(work, 'release.zip')
    const hash = createHash('sha256')
    await pipeline(process.stdin, async function* (chunks) {
      for await (const chunk of chunks) {
        hash.update(chunk)
        yield chunk
      }
    }, createWriteStream(zip))
    run('ditto', ['-x', '-k', zip, work])
    verify(join(work, 'Hushpen.app'))
    console.log(hash.digest('hex'))
  } finally {
    rmSync(work, { recursive: true, force: true })
  }
}
