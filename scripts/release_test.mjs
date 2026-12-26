// Run with node --test scripts/release_test.mjs. Requires bash, zsh, jq and shasum.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'

// Use a disposable checkout and a recording publisher. Never invoke the real gh or backend.
function fixture(t) {
  const cwd = mkdtempSync(join(tmpdir(), 'release test '))
  t.after(() => rmSync(cwd, { recursive: true, force: true }))
  mkdirSync(join(cwd, 'hushpen/scripts'), { recursive: true })
  mkdirSync(join(cwd, 'samhq_backend/scripts'), { recursive: true })
  copyFileSync(new URL('after-release.zsh', import.meta.url), join(cwd, 'hushpen/scripts/after-release.zsh'))
  copyFileSync(new URL('../packaging/release/download-draft.sh', import.meta.url), join(cwd, 'download-draft.sh'))
  writeFileSync(join(cwd, 'samhq_backend/scripts/publish-release.zsh'), 'print -rl -- "$@" >published\n')
  writeFileSync(join(cwd, 'sleep'), '#!/bin/sh\nexit 42\n', { mode: 0o755 })
  writeFileSync(join(cwd, 'gh'), `#!/bin/bash
set -eu
case "$1 $2" in
  "api repos/test/repo/releases?"*) echo '7 true' ;;
  "api repos/test/repo/releases/7")
    if [[ $ASSETS == error ]]; then exit 22; fi
    printf '%s\\n' "$ASSETS" ;;
  "api -H"|"release download") printf abc ;;
  "run list") jq -r "\${!#}" <<<"$RUNS" ;;
  "release view")
    if [[ "$*" == *--jq* ]]; then jq -r "\${!#}" <<<"$RELEASE"; else echo "$RELEASE"; fi ;;
  *) echo "unexpected gh arguments: $*" >&2; exit 1 ;;
esac
`, { mode: 0o755 })
  function run(command, args, env) {
    const result = spawnSync(command, args, {
      cwd, timeout: 5000, encoding: 'utf8',
      env: { PATH: cwd + ':' + process.env.PATH, GITHUB_REPOSITORY: 'test/repo', ...env },
    })
    if (result.error) throw result.error
    return result
  }
  return {
    download: assets => run('bash', ['download-draft.sh', 'v1.2.3', 'draft files'], { ASSETS: assets }),
    publish: (runs, release) => run('zsh', ['-f', 'hushpen/scripts/after-release.zsh', '1.2.3', 'fix an update'], {
      RUNS: JSON.stringify(runs), RELEASE: JSON.stringify(release),
    }),
    cwd,
  }
}

test('an API error or empty list cannot be a successful draft download', t => {
  const { download } = fixture(t)
  assert.equal(download('error').status, 22)
  assert.equal(download('').status, 1)
})

test('draft assets keep their names and must match the listed size', t => {
  const { cwd, download } = fixture(t)
  assert.equal(download('12\tMac build.zip\t4').status, 1)
  const result = download('12\tMac build.zip\t3')
  assert.equal(result.status, 0, result.stderr)
  assert.equal(readFileSync(join(cwd, 'draft files/Mac build.zip'), 'utf8'), 'abc')
})

const success = { displayTitle: 'Release v1.2.3', status: 'completed', conclusion: 'success' }
const failed = { ...success, conclusion: 'failure' }
const stable = { tagName: 'v1.2.3', isDraft: false, isPrerelease: false }

test('only the newest run for this tag decides whether to publish', t => {
  const { cwd, publish } = fixture(t)
  const result = publish([{ ...failed, displayTitle: 'Release v1.2.30' }, success], stable)
  assert.equal(result.status, 0, result.stderr)
  assert.match(readFileSync(join(cwd, 'published'), 'utf8'), /^--hotfix\nfix an update\n--no-upload\n/)
})

test('a failed retry, a different tag, a draft or a prerelease cannot publish', t => {
  const { cwd, publish } = fixture(t)
  assert.equal(publish([failed, success], stable).status, 1)
  assert.equal(publish([{ ...success, displayTitle: 'Release v1.2.30' }], stable).status, 42)
  assert.equal(publish([success], { ...stable, isDraft: true }).status, 42)
  assert.equal(publish([success], { ...stable, isPrerelease: true }).status, 42)
  assert.equal(existsSync(join(cwd, 'published')), false)
})
