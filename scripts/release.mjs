// The steps of a release. GitHub runs them in this order: version, build, describe.
// `build` also works on your own PC, and signs when the key is in the environment.
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { appendFileSync, copyFileSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const root = resolve(import.meta.dirname, '..'), out = join(root, 'target/publish'), project = 'https://github.com/jeelnadaa/iterum'
const run = (exe, args, env = {}) => execFileSync(exe, args, { cwd: root, stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, ...env }, maxBuffer: 1 << 28 }).toString().trim()
const show = (exe, args, env = {}, cwd = root) => execFileSync(exe, args, { cwd, stdio: 'inherit', env: { ...process.env, ...env } })
const say = (k, v) => { console.log(`${k}=${v}`); if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `${k}=${v}\n`) }
const cargoToml = join(root, 'Cargo.toml'), versionLine = /^version = "([^"]+)".*$/m
const current = () => readFileSync(cargoToml, 'utf8').match(versionLine)[1]

/** Releases have plain tags such as v0.3.1. Only a published release has one. */
const lastTag = () => run('git', ['tag', '-l', 'v*', '--sort=-v:refname']).split(/\s+/).find((t) => /^v\d+\.\d+\.\d+$/.test(t))
const since = (tag, format) => run('git', ['log', `--format=${format}`, '--no-merges', ...(tag ? [`${tag}..HEAD`] : [])])

export function next(tag, messages) {
  if (!tag) return '0.1.0'
  const [a, b, c] = tag.slice(1).split('.').map(Number)
  return /\[major\]/i.test(messages) ? `${a + 1}.0.0` : /\[minor\]/i.test(messages) ? `${a}.${b + 1}.0` : `${a}.${b}.${c + 1}`
}

function version() {
  const tag = lastTag()
  if (tag && !since(tag, '%H')) { say('version', ''); return }
  const v = next(tag, since(tag, '%B'))
  writeFileSync(cargoToml, readFileSync(cargoToml, 'utf8').replace(versionLine, `version = "${v}"`))
  // Only the project's own packages change in the list of versions.
  show('cargo', ['update', '--workspace'])
  say('version', v); say('previous', tag ?? '')
}

function build() {
  const triple = 'x86_64-pc-windows-msvc', from = join(root, 'app'), built = join(root, 'target/release'), beside = join(root, 'app/src-tauri/binaries'), v = current()
  const side = (n) => copyFileSync(join(built, `${n}.exe`), join(beside, `${n}-${triple}.exe`))
  rmSync(beside, { recursive: true, force: true }); mkdirSync(beside, { recursive: true })
  rmSync(out, { recursive: true, force: true }); mkdirSync(out, { recursive: true })
  // The helper first: everything that starts it carries its hash, and starts no other.
  show('cargo', ['build', '--release', '--locked', '-p', 'iterum-helper']); side('iterum-helper')
  const hash = { ITERUM_HELPER_HASH: run('cargo', ['run', '-q', '--release', '--locked', '-p', 'iterum-core', '--example', 'hash', '--', join(beside, `iterum-helper-${triple}.exe`)]) }
  show('cargo', ['build', '--release', '--locked', '-p', 'iterum-cli', '-p', 'iterum-recover'], hash); side('iterum-cli'); side('iterum-recover')

  const tauri = (args) => show(process.execPath, [join(root, 'node_modules/@tauri-apps/cli/tauri.js'), ...args], hash, from)
  const nsis = join(built, 'bundle/nsis'), config = ['--config', join(from, 'src-tauri/tauri.release.conf.json')]
  rmSync(nsis, { recursive: true, force: true })
  tauri(['build', '--ci', '--bundles', 'nsis', ...config, '--', '--locked'])
  const made = `Iterum_${v}_x64-setup.exe`
  renameSync(join(nsis, made), join(out, 'Iterum-setup.exe'))
  const signed = process.env.TAURI_SIGNING_PRIVATE_KEY
  if (signed) renameSync(join(nsis, made + '.sig'), join(out, 'Iterum-setup.exe.sig'))
  // The same program, with the browser part of Windows packed in.
  tauri(['bundle', '--ci', '--bundles', 'nsis', ...config, '--config', JSON.stringify({ bundle: { createUpdaterArtifacts: false, windows: { webviewInstallMode: { type: 'offlineInstaller' } } } })])
  renameSync(join(nsis, made), join(out, 'Iterum-offline-setup.exe'))
  copyFileSync(join(built, 'iterum-recover.exe'), join(out, 'iterum-recover.exe'))
  console.log(`\nBuilt ${v}${signed ? '' : ', not signed'}: ${readdirSync(out).join(', ')}`)
}

function describe() {
  const v = current(), tag = lastTag(), changes = since(tag, '%s').split('\n').filter((s) => s && !/^(Update (the )?(readme|progress|docs)|Merge )/i.test(s))
  const what = tag ? changes.map((c) => `- ${c}`).join('\n') : 'The first release. It backs up a PC, checks whether it is safe to wipe, and puts everything back.'
  writeFileSync(join(out, 'latest.json'), JSON.stringify({
    version: v, notes: what, pub_date: new Date().toISOString().replace(/\.\d+Z$/, 'Z'),
    platforms: { 'windows-x86_64': { signature: readFileSync(join(out, 'Iterum-setup.exe.sig'), 'utf8').trim(), url: `${project}/releases/download/v${v}/Iterum-setup.exe` } },
  }, null, 2))
  rmSync(join(out, 'Iterum-setup.exe.sig'))
  const files = readdirSync(out).filter((f) => f.endsWith('.exe'))
  const sums = files.map((f) => `${createHash('sha256').update(readFileSync(join(out, f))).digest('hex')}  ${f}`).join('\n')
  writeFileSync(join(out, 'SHA256SUMS.txt'), sums + '\n')
  writeFileSync(join(root, 'target/notes.md'), `${what}

| File | For |
| --- | --- |
| **Iterum-setup.exe** | Installing Iterum. Installed copies update themselves with it. |
| Iterum-offline-setup.exe | A PC without internet, such as one that was just reset. |
| iterum-recover.exe | Opening a backup without installing anything. |

Windows may say “unknown publisher”, because the installer has no paid certificate. You can check that a file came from this repository:

\`\`\`
gh attestation verify Iterum-setup.exe --repo jeelnadaa/iterum
\`\`\`

Iterum is experimental, and nobody independent has reviewed its security. Keep a second copy of anything that matters. [What works, and how well it was tested](${project}/blob/main/PROGRESS.md)

<details><summary>SHA-256</summary>

\`\`\`
${sums}
\`\`\`

</details>
`)
  console.log(readFileSync(join(root, 'target/notes.md'), 'utf8'))
}

const steps = { version, build, describe }, step = process.argv[2]
if (process.argv[1] === import.meta.filename) { if (!steps[step]) { console.error(`One of: ${Object.keys(steps).join(', ')}`); process.exit(2) } steps[step]() }
