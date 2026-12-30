// Installs the built release on this PC and tries it: programs, helper, update, removal. It changes the
// PC, so it only starts on one that can be thrown away.
//   node scripts/check-release.mjs <folder with the release> [version] [folder with the previous release]
import assert from 'node:assert/strict'
import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

assert.equal(process.env.ITERUM_THROWAWAY_PC, 'yes', 'this changes the PC. Only run it on one that can be thrown away')
const [dir, version, before] = process.argv.slice(2), at = 'C:\\Program Files\\Iterum', temp = join(tmpdir(), 'iterum-check')
rmSync(temp, { recursive: true, force: true }); mkdirSync(temp, { recursive: true })
const say = (s) => console.log(`✔ ${s}`)
const until = async (what, seconds, f) => { for (let i = 0; i < seconds; i++) { if (await f()) return; await sleep(1000) } throw new Error(`${what}: not within ${seconds} seconds`) }
const install = (f) => { const r = spawnSync(resolve(f), ['/S'], { timeout: 600000 }); assert.equal(r.status, 0, `${f} ended with ${r.status}`) }
const about = () => { const f = join(temp, 'self.json'); rmSync(f, { force: true }); const r = spawnSync(join(at, 'iterum.exe'), ['--self-test', f], { timeout: 120000 }); const v = JSON.parse(readFileSync(f, 'utf8')); return { ...v, ended: r.status } }
const listed = () => spawnSync('reg', ['query', 'HKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Iterum', '/v', 'DisplayVersion']).stdout.toString().match(/REG_SZ\s+(\S+)/)?.[1]
async function remove() {
  // The uninstaller goes on from a copy of itself, so it is gone before the work is done.
  spawnSync(join(at, 'uninstall.exe'), ['/S'], { timeout: 120000 })
  await until('removing', 120, () => !existsSync(join(at, 'iterum.exe')) && !listed()).catch((e) => {
    // Without this, nobody can tell slow from stuck.
    console.log({ listed: listed(), left: existsSync(at) ? readdirSync(at) : [] })
    console.log(spawnSync('powershell', ['-NoProfile', '-Command', "Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'iterum|uninst|Un_' } | Format-List Name, CommandLine, CreationDate"]).stdout.toString()); throw e
  })
}
function works(v) {
  const a = about(); console.log(a)
  assert.equal(a.ended, 0); assert.equal(a.version, v); assert.equal(listed(), v)
  assert.equal(execFileSync(join(at, 'iterum-cli.exe'), ['version'], { timeout: 60000 }).toString().trim(), v)
}

for (const name of ['Iterum-offline-setup.exe', 'Iterum-setup.exe']) {
  install(join(dir, name)); works(version)
  const link = join(process.env.ProgramData, 'Microsoft/Windows/Start Menu/Programs/Iterum.lnk')
  assert.ok(existsSync(link), 'it is in the start menu')
  say(`${name} installs, and every part is there`)
  if (name === 'Iterum-setup.exe') break
  await remove(); say(`${name} removes itself`)
}

// The helper runs as administrator, so it answers nobody but Iterum.
const asker = process.env.ITERUM_CALL_HELPER
if (asker) {
  const helper = join(at, 'iterum-helper.exe'), own = join(at, 'iterum-cli.exe'), kept = join(temp, 'cli.exe')
  const stranger = execFileSync(asker, [helper], { timeout: 120000 }).toString().trim()
  assert.match(stranger, /^refused/, stranger); say(`a strange program is turned away (${stranger})`)
  copyFileSync(own, kept); copyFileSync(asker, own)
  assert.equal(execFileSync(own, [helper], { timeout: 120000 }).toString().trim(), 'answered'); copyFileSync(kept, own); say('Iterum’s own program is answered')
}

if (before) {
  // The published version finds this one, and becomes it. The server stands in for GitHub.
  await remove(); install(join(before, 'Iterum-setup.exe'))
  const old = about().version; assert.notEqual(old, version)
  const good = readFileSync(join(dir, 'Iterum-setup.exe')), bad = Buffer.from(good); bad[bad.length >> 1] ^= 1
  let give = bad, asked = 0
  const server = createServer((_, r) => { asked++; r.writeHead(200, { 'content-length': give.length }); r.end(give) }).listen(0, '127.0.0.1')
  await new Promise((r) => server.once('listening', r))
  const latest = JSON.parse(readFileSync(join(dir, 'latest.json'), 'utf8')), list = join(temp, 'latest.json')
  latest.platforms['windows-x86_64'].url = `http://127.0.0.1:${server.address().port}/Iterum-setup.exe`
  writeFileSync(list, JSON.stringify(latest))
  // The installer starts the new version afresh as the person who is signed in: it keeps the arguments, not the environment.
  const start = (data) => spawn(join(at, 'iterum.exe'), ['--hidden', '--data', join(temp, data)], { env: { ...process.env, ITERUM_UPDATES: list }, stdio: 'ignore' })

  const p = start('refuses')
  await until('downloading', 120, () => asked > 0); await sleep(45000)
  assert.equal(listed(), old); assert.ok(!existsSync(join(temp, 'refuses/updates', `${version}.exe`)), 'a changed update is never kept')
  p.kill(); await sleep(2000); say('an update with one changed byte is refused')

  give = good; const q = start('takes')
  await until('updating', 300, () => listed() === version && q.exitCode !== null)
  works(version)
  const running = () => spawnSync('tasklist', ['/fi', 'imagename eq iterum.exe', '/nh']).stdout.toString().match(/iterum\.exe\s+(\d+)/)?.[1]
  await until('starting again', 60, () => running()); await until('the first start', 90, () => !existsSync(join(temp, 'takes/updates/installing.json')))
    .catch((e) => { console.log(execFileSync('powershell', ['-NoProfile', '-Command', "Get-CimInstance Win32_Process -Filter \"Name='iterum.exe'\" | Format-List CommandLine, CreationDate"]).toString()); throw e })
  spawnSync('taskkill', ['/f', '/pid', running()]); server.close(); say(`${old} updates itself to ${version} and starts again`)
} else console.log('– there is no earlier release, so updating is not checked this time')
if (process.env.ITERUM_KEEP_INSTALLED !== 'yes') { await remove(); say('it removes itself') }
