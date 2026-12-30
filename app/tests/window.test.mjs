// The whole way, in the real window: a first backup, the check before a wipe, and everything back on
// another PC. Both PCs are made up, so nothing here touches the one it runs on.
import assert from 'node:assert/strict'
import { after, before, test } from 'node:test'
import { chmodSync, existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { createServer } from 'node:http'
import { join } from 'node:path'
import { look, madeUp, pages, start } from './page.mjs'

const word = 'correct horse battery staple', phrase = 'try this phrase now'
let pc, old, fresh, stick
const quiet = (app) => { assert.deepEqual(app.wrong, [], 'errors in the window'); }

before(async () => { pc = madeUp(); stick = join(pc.dir, 'stick'); mkdirSync(stick); old = await start(pc.dir, 'old') })
after(async () => { await old?.close(); await fresh?.close(); pc?.clear() })

test('the first run: hand, look, passphrase, key', async () => {
  const { page } = old
  await old.titled('Put your hand here.')
  const b = await page.locator('button.hold').boundingBox()
  await page.mouse.move(b.x + 20, b.y + 20); await page.mouse.down(); await old.titled('It remembers.'); await page.mouse.up()
  await old.press('Set it up'); await old.titled('Make it yours.')
  await page.getByText('Full 3D', { exact: true }).click()
  await old.press('Next'); await old.titled('One passphrase.')
  const [a, c] = await page.locator('.panel input[type=password]').all()
  await a.fill('short'); await c.fill('short')
  assert.equal(await page.locator('.panel button[type=submit]').getAttribute('aria-disabled'), 'true', 'a weak one is refused')
  await a.fill(word); await c.fill(word); await page.keyboard.press('Enter')
  await old.titled('Keep this somewhere else.')
  const key = await page.locator('.code').innerText()
  assert.match(key.replaceAll(/\s/g, ''), /^([0-9A-Z]{4}-){10,}[0-9A-Z]{4}$/)
  const go = page.getByRole('button', { name: 'Make the first backup' })
  assert.equal(await go.getAttribute('aria-disabled'), 'true', 'not before the key is safe')
  // The hint that says so must not lie on the box it is about.
  // On a PC in use a hint can close again, for example when another window comes to the front.
  const tip = page.locator('.tip:popover-open', { hasText: 'Tick the box' }), box = await page.locator('.panel input[type=checkbox]').boundingBox()
  let t = null
  for (let n = 0; n < 6 && !t; n++) { await page.mouse.move(5, 5); await go.hover(); await tip.waitFor({ timeout: 3000 }).catch(() => {}); await page.waitForTimeout(800); t = await tip.boundingBox({ timeout: 5000 }).catch(() => null) }
  await old.shot('hint'); assert.ok(t, 'the hint shows')
  assert.ok(t.x > box.x + box.width || t.x + t.width < box.x || t.y > box.y + box.height || t.y + t.height < box.y, 'the hint covers the box')
  await page.locator('.panel input[type=checkbox]').check()
  await go.click(); await old.titled('What’s about to happen?'); quiet(old)
})

test('a backup, from the question why to reading it back', async () => {
  const { page } = old
  // Nobody touches the keyboard here, which is when Iterum would practise a restore by itself.
  await old.ask('settings_change', { with: { backup: { drill_days: 0 } } })
  await old.press('Next'); await old.titled('Which drives go?')
  await old.press('That’s right'); await old.titled('May I look things up?')
  await old.press('No, stay offline'); await old.titled('Found all this.')
  await old.press('Review'); await old.titled('Does this look right?')
  // Everything that is easy to miss is offered, and what is off is told.
  await page.getByPlaceholder('Find in this list').fill('kdbx'); await page.getByText('passwords.kdbx').first().waitFor(); await page.getByPlaceholder('Find in this list').fill('')
  await page.getByRole('tab', { name: 'Not sure' }).click(); await page.getByText('xfer', { exact: true }).waitFor()
  await old.shot('review')
  await old.press('Next'); await old.titled('Did we miss anything?')
  await old.press('Skip'); await old.titled('What won’t come back.')
  await old.press(/I’m fine with/); await old.press('Next'); await old.titled('Where does it go?')
  await old.answer(stick); await old.press('Add a place'); await old.press('Choose', old.dialog); await old.press('Next', old.dialog)
  await old.dialog.getByLabel('Type it again').fill(phrase); await old.dialog.getByLabel('Passphrase', { exact: true }).fill(phrase)
  await page.keyboard.press('Enter')
  await page.locator('dialog[open]').waitFor({ state: 'detached' })
  const j = await old.work('backup', () => old.press('Start the backup'))
  assert.equal(j.state, 'done', JSON.stringify(j.error)); assert.equal(j.result.checked, true); assert.ok(j.result.stats.files > 50 && j.result.vault)
  // One Linux system can't be exported on a made-up PC. So it must not claim that everything is saved.
  await old.titled('Got it. Mostly.'); await old.shot('backup'); quiet(old)
})

test('it does not say ready while something would be lost', async () => {
  const { page } = old
  await old.press('Is it safe to wipe?'); await old.titled('Not ready to wipe.')
  await page.getByText('What you would lose if you wiped now').waitFor(); await old.shot('wipe')
  const v = await old.ask('wipe')
  assert.equal(v.result, 'not_ready'); quiet(old)
})

test('a secret goes into the vault and is only shown when asked', async () => {
  const { page } = old
  await old.ask('vault_lock'); await old.go('vault'); await page.getByLabel('Vault password').fill('something else'); await page.keyboard.press('Enter'); await page.getByText('That isn’t it.').first().waitFor()
  await page.getByLabel('Vault password').fill(word); await page.keyboard.press('Enter')
  await old.press('Write something down'); await old.shot('vault-new')
  await old.dialog.getByText('Login', { exact: true }).click()
  const box = old.dialog
  await box.getByLabel('Name', { exact: true }).fill('Door of the shed')
  await box.locator('input[type=password]').first().fill('swordfish-made-up')
  await old.press('Save', box); await page.locator('dialog[open]').waitFor({ state: 'detached' })
  await page.getByText('Door of the shed').first().waitFor()
  assert.ok(!(await page.locator('body').innerText()).includes('swordfish'), 'hidden until somebody looks')
  assert.ok(!(await page.content()).includes('swordfish'), 'and not hiding in the page either')
  const all = await old.ask('vault_list'); assert.ok(!JSON.stringify(all).includes('swordfish'))
  quiet(old)
})

test('keys are found by what is in them, and go into the vault only on a yes', async () => {
  const { page } = old, at = (n) => page.locator('.row', { hasText: n }).first()
  await old.go('vault/keys'); await old.titled('One of a kind.'); await old.shot('keys')
  await at('shop.key').getByText('For shop-api').waitFor(); await at('id_ed25519').getByText('For build-server').waitFor()
  await at('id_ed25519').locator('button.plain').click(); await at('id_ed25519').getByText('Hard to replace, has no password').waitFor()
  const before = (await old.ask('vault_list')).length
  await old.press(/^Put \d+ keys into the vault$/); await page.getByText('Your vault is only on this PC').waitFor()
  assert.ok((await old.ask('vault_list')).length > before)
  const k = await old.ask('keys'); assert.equal(k.here.find((x) => x.name === 'shop.key').state, 'vault'); assert.equal(k.here.find((x) => x.name === 'Sign-in for npm').state, 'nowhere', 'what is made again easily stays out')
  assert.ok(!(await page.content()).includes(readFileSync(join(pc.dir, 'old/C/Users/sam/.tauri/shop.key'), 'utf8').slice(0, 60)))
  await old.shot('keys-kept'); quiet(old)
})

// ---- everything else that can be pressed ----

const said = (app, what) => app.page.locator('.toast', { hasText: what }).first().waitFor()

test('variables and PATH: seen first, then changed, then undone', async () => {
  const { page } = old, bin = join(pc.dir, 'old/tools here')
  mkdirSync(bin)
  await old.go('pc/env'); await old.titled('Who runs first?')
  const path = async () => (await old.ask('environment')).environment.path.filter((p) => p.scope === 'user').map((p) => p.path)
  const was = await path()
  await old.press('Add a folder'); await old.dialog.getByLabel('Folder').fill(bin); await old.press('Add it', old.dialog); await said(old, 'Added at the end')
  assert.deepEqual(await path(), [...was, bin])
  await page.locator('.toast', { hasText: 'Added at the end' }).getByRole('button', { name: 'Undo' }).click(); await said(old, 'As it was before'); assert.deepEqual(await path(), was)
  await old.press('Add a variable'); await old.dialog.getByLabel('Name').fill('SHED'); await old.dialog.getByLabel('Value').fill('green'); await old.press('Save', old.dialog)
  await page.getByText('SHED', { exact: true }).waitFor()
  await old.press('Remove SHED'); assert.match(await old.dialog.innerText(), /SHED=green/); await old.press('Remove it', old.dialog); await page.locator('main b.mono', { hasText: 'SHED' }).waitFor({ state: 'detached' })
  const bad = (await old.ask('environment')).environment.path.filter((p) => p.scope === 'user' && ['missing', 'duplicate'].includes(p.state)).length
  assert.ok(bad); await old.press(/^Clean up/); await old.press(/^Remove \d/, old.dialog); await said(old, 'less'); assert.equal((await path()).length, was.length - bad)
  await page.getByLabel('Name of a command').fill('python'); await page.getByText('This one starts.').waitFor(); quiet(old)
})

test('looking into a backup, copying out of it, and comparing', async () => {
  const { page } = old, out = join(pc.dir, 'out')
  mkdirSync(out)
  await old.go('backups/inside'); await page.getByLabel('Search this backup').fill('thesis'); await page.getByText('thesis.docx').first().waitFor()
  await old.answer(out); const r = await old.work('out', () => page.getByRole('button', { name: /^Copy .*thesis.* out/ }).first().click())
  assert.equal(r.state, 'done', JSON.stringify(r.error)); await said(old, 'copied and compared')
  await page.getByRole('button', { name: /^Other versions of/ }).first().click(); await old.dialog.waitFor(); await old.shot('versions'); await page.keyboard.press('Escape'); await page.locator('dialog[open]').waitFor({ state: 'detached' })
  await old.go('backups/compare'); await page.getByText('Nothing changed that Iterum recorded.').waitFor(); quiet(old)
})

test('a second place, a second copy, one file, and what a clean-up may take', async () => {
  const { page } = old, second = join(pc.dir, 'second'); mkdirSync(second)
  await old.go('settings/storage'); await old.titled('One place is one accident.')
  await old.answer(second); await old.press('Add another place'); await old.press('Choose', old.dialog); await old.press('Next', old.dialog)
  await old.dialog.getByLabel('Type it again').fill(phrase); await old.dialog.getByLabel('Passphrase', { exact: true }).fill(phrase); await page.keyboard.press('Enter'); await page.locator('dialog[open]').waitFor({ state: 'detached' })
  const places = await old.ask('places'), from = places.find((x) => x.newest)
  assert.equal(new Set(places.map((x) => x.name)).size, 2, 'two places, two names')
  await page.locator('main .row', { hasText: '1 backup' }).locator('[aria-expanded=false]').click(); await page.locator('main button:not([aria-disabled=true])', { hasText: 'Read everything back' }).waitFor(); await old.shot('storage')
  let j = await old.work('verify', () => old.press('Read everything back')); assert.equal(j.state, 'done'); assert.ok(j.result.bytes > 1000); await said(old, 'Everything matched')
  j = await old.work('copy', async () => { await old.press('Copy to another place'); await old.press('Copy', old.dialog) }); assert.equal(j.state, 'done', JSON.stringify(j.error)); assert.equal(j.result.copied, 1)
  const file = join(pc.dir, 'all.iterum'); await old.answer(file)
  j = await old.work('archive', async () => { await old.press('Pack into one file'); await old.press('Choose where', old.dialog) }); assert.equal(j.state, 'done', JSON.stringify(j.error)); assert.ok(existsSync(file)); await said(old, 'in 1 file.')
  await old.press('Clean up'); await old.dialog.getByText('Nothing is older than what you want to keep').waitFor(); await old.press('Close', old.dialog); await page.locator('dialog[open]').waitFor({ state: 'detached' })
  await old.press('Change the passphrase'); const [a, b, c] = await old.dialog.locator('input[type=password]').all()
  await a.fill('wrong one entirely'); await b.fill(phrase + ' too'); await c.fill(phrase + ' too'); await old.press('Change it', old.dialog); await old.dialog.getByText('The old one isn’t right.').waitFor()
  await a.fill(phrase); await old.press('Change it', old.dialog); await said(old, 'It has a new passphrase'); quiet(old)
})

test('damage is found, said and repaired', async () => {
  const { page } = old, second = (await old.ask('places')).find((x) => JSON.stringify(x.at).includes('second')), dir = join(pc.dir, 'second')
  const packs = readdirSync(dir, { recursive: true, withFileTypes: true }).filter((f) => f.isFile() && /pack/.test(f.parentPath)).map((f) => join(f.parentPath, f.name)).sort((a, b) => statSync(b).size - statSync(a).size)
  assert.ok(packs.length); const bytes = readFileSync(packs[0]); bytes[bytes.length >> 1] ^= 0xff; chmodSync(packs[0], 0o666); writeFileSync(packs[0], bytes)
  const j = await old.work('verify', () => old.page.evaluate((place) => window.__TAURI_INTERNALS__.invoke('call', { cmd: 'verify', args: { place, how: 'full' } }), second.id))
  assert.ok(j.state === 'failed' || j.result.affected.length, JSON.stringify(j))
  await old.go('home'); await page.waitForTimeout(500); await old.shot('damage')
  const r = await old.work('repair', () => old.ask('place_repair', { place: second.id })).catch((e) => e); assert.ok(r.state === 'done' && r.result.pieces > 0, JSON.stringify(r)); quiet(old)
})

test('a schedule asks Windows to keep the key, and can be taken back', async () => {
  const { page } = old
  await old.go('backups/schedule'); await old.press('Back up by itself')
  await page.getByText('Next:').waitFor(); assert.equal((await old.ask('schedules')).length, 1); await old.shot('schedule')
  await page.getByLabel('When').selectOption('daily'); await page.waitForTimeout(500); assert.equal((await old.ask('schedules'))[0].schedule.when, 'daily')
  await old.press('Remove'); await said(old, 'It won’t run any more'); assert.equal((await old.ask('schedules')).length, 0); quiet(old)
})

test('Watch mode finds where an unknown app keeps its settings', async () => {
  const { page } = old, roaming = join(pc.dir, 'old/C/Users/sam/AppData/Roaming')
  await old.go('pc/watch'); await old.titled('Where does it keep them?')
  await page.getByLabel('The app').fill('Tidy Notes')
  await old.work('habits_begin', () => old.press('Start watching')); await old.titled('Open it now.'); await old.shot('watch-on')
  mkdirSync(join(roaming, 'Tidy Notes/Cache'), { recursive: true }); writeFileSync(join(roaming, 'Tidy Notes/look.json'), '{}'); writeFileSync(join(roaming, 'Tidy Notes/Cache/x'), 'x')
  await old.work('habits_end', () => old.press('I closed it')); await old.titled('Was it these?')
  await page.getByText('Likely', { exact: true }).waitFor(); await old.shot('watch-found')
  await old.press(/^Keep/); await said(old, 'Iterum knows Tidy Notes now')
  const own = (await old.ask('recipes')).own; assert.equal(own.length, 1); assert.deepEqual(own[0].recipe.capture.map((c) => [c.path, c.exclude]), [['Tidy Notes', ['Cache']]]); quiet(old)
})

test('a place that only adds is never cleaned up', async () => {
  const p = (await old.ask('places')).find((x) => JSON.stringify(x.at).includes('stick'))
  await old.go('settings/storage'); const row = old.page.locator('main .row', { hasText: '\\stick' }).first(); await row.waitFor()
  if (await row.locator('[aria-expanded=false]').count()) await row.locator('[aria-expanded=false]').click()
  await old.page.getByRole('switch', { name: 'Only add, never delete' }).click(); await old.page.locator('main button[aria-disabled=true]', { hasText: 'Clean up' }).waitFor()
  await assert.rejects(old.ask('cleanup', { place: p.id, trash: [] }))
  assert.equal((await old.work('backup', () => old.ask('backup', { place: p.id }))).state, 'done')
  await old.page.getByRole('switch', { name: 'Only add, never delete' }).click(); await old.page.locator('main button:not([aria-disabled=true])', { hasText: 'Clean up' }).waitFor(); quiet(old)
})

test('a restore is practised, and says what came back', async () => {
  const { page } = old
  // There are several places by now. Some are locked, and one was damaged on purpose.
  const name = 'stick', at = (await old.ask('places')).find((x) => x.name === name), row = page.locator('.row .plain[aria-expanded]', { has: page.getByText(name, { exact: true }) })
  if (!at.open || !at.remembered) await old.ask('place_open', { id: at.id, passphrase: phrase + ' too', remember: true })
  await old.page.reload(); await page.locator('h1').first().waitFor()
  await old.go('settings/storage'); await row.waitFor(); if ((await row.getAttribute('aria-expanded')) === 'false') await row.click()
  const j = await old.work('drill', () => old.press('Practise a restore'))
  assert.equal(j.state, 'done', JSON.stringify(j.error)); assert.deepEqual(j.result.bad, []); assert.ok(j.result.files > 20)
  await page.getByText(/^Proven: \d+ files really came back/).waitFor(); await old.shot('drill'); quiet(old)
})

test('what changes is saved soon after, and every version can come back', async (t) => {
  const { page } = old, file = join(pc.dir, 'old/C/Users/sam/Documents/Uni/thesis.docx')
  const place = (await old.ask('places')).find((x) => x.name === 'stick').id, small = async () => (await old.ask('backups', { place })).backups.filter((b) => b.quick).length
  await old.ask('schedule_set', { schedule: { place, on: true, when: 'change', hour: 3, after_minutes: 0 } })
  // Whatever happens here, the tests after this one find the PC as it was.
  t.after(async () => { for (const x of await old.ask('schedules')) if (x.schedule.when === 'change') await old.ask('schedule_remove', { id: x.schedule.id }); writeFileSync(file, 'only copy') })
  await old.go('backups/schedule'); await old.titled('As you work.'); await old.shot('schedule-change')
  // The last one is as it was, because later tests bring it back.
  for (const text of ['version 0 of the thesis', 'version 1 of the thesis', 'only copy']) {
    // In one step. Otherwise a slow PC may save the empty file in between as well.
    const was = await small(), part = join(pc.dir, 'part.docx'); writeFileSync(part, text); renameSync(part, file)
    for (let i = 0; i < 400 && (await small()) === was; i++) await page.waitForTimeout(300)
    assert.ok((await small()) > was, 'nobody pressed anything')
  }
  await old.go('backups'); await page.getByText(/^\d+ small ones in between$/).waitFor().catch(async (e) => { throw new Error(`${e.message}\n${await page.locator('main').innerText()}`) }); await old.shot('small-ones')
  await old.go(`backups/versions?path=${encodeURIComponent(file)}`); await old.titled('It was all of these.'); await page.getByText('The one you have').waitFor(); await old.shot('one-file')
  assert.ok((await page.getByRole('button', { name: 'Put it beside mine' }).count()) >= 3)
  assert.equal((await old.work('out', () => page.getByRole('button', { name: 'Put it beside mine' }).first().click())).state, 'done')
  assert.equal(readFileSync(file.replace('.docx', ' (2).docx'), 'utf8'), 'version 1 of the thesis'); assert.equal(readFileSync(file, 'utf8'), 'only copy')
  rmSync(file.replace('.docx', ' (2).docx')); quiet(old)
})

test('a phone gets a test, and only a way that works is kept', async (t) => {
  const { page } = old, got = []
  const s = createServer((q, r) => { let b = ''; q.on('data', (x) => (b += x)); q.on('end', () => { got.push([q.url, b]); r.statusCode = q.url.includes('wrong') ? 404 : 200; r.end('{}') }) })
  // Left open, it would keep the whole run from ending.
  t.after(() => { s.closeAllConnections(); s.close() })
  await new Promise((r) => s.listen(0, '127.0.0.1', r)); const at = `http://127.0.0.1:${s.address().port}`
  await old.go('settings/phone'); await old.titled('Silence is the problem.'); await old.press('Tell my phone')
  const topic = old.dialog.getByLabel('Topic'); for (let i = 0; i < 100 && !(await topic.inputValue()); i++) await page.waitForTimeout(100)
  assert.match(await topic.inputValue(), /^iterum(-[a-z2-9]{5}){3}$/); await old.shot('phone-new')
  await old.dialog.getByLabel('Another server').fill(at); await old.press('Send a test and keep it', old.dialog); await page.locator('dialog[open]').waitFor({ state: 'detached' })
  assert.match(got[0][1], /this is a test/); await old.titled('It will call you.')
  await old.press('Another way'); await old.dialog.getByText('Watchdog', { exact: true }).click(); await old.dialog.getByLabel('Address to call').fill(at + '/wrong'); await old.press('Send a test and keep it', old.dialog)
  await old.dialog.getByText(/does not know this address/).waitFor(); assert.equal((await old.ask('alerts')).length, 1)
  await old.dialog.getByText('Telegram', { exact: true }).click(); await old.shot('phone-telegram'); assert.deepEqual(await look(page), [])
  await old.dialog.getByText('Email', { exact: true }).click(); await old.shot('phone-email'); assert.deepEqual(await look(page), []); await old.press('Cancel', old.dialog)
  await old.shot('phone'); quiet(old)
})

test('a template, and a setup for a friend with nothing personal in it', async () => {
  const { page } = old, file = join(pc.dir, 'mine.yaml')
  await old.go('places/templates'); await old.press(/^Developer PC/); await page.getByLabel('Its name').waitFor(); assert.equal((await old.ask('settings')).templates.length, 1)
  await old.go('places/share'); await page.getByLabel('Exactly what will be in the file').waitFor()
  for (let n = await page.getByRole('button', { name: 'It’s fine' }).count(); n; n--) await old.press('It’s fine')
  await old.answer(file); await old.press('Save the file'); await said(old, 'Nothing was uploaded')
  const text = readFileSync(file, 'utf8'); assert.match(text, /iterum_setup/); assert.doesNotMatch(text, /\bsam\b|swordfish|C:\\|iterum-window/i)
  await old.shot('share'); quiet(old)
})

test('health tries things and says what is broken', async () => {
  await old.go('activity/health'); const j = await old.work('health', () => old.press('Check this PC')); assert.equal(j.state, 'done', JSON.stringify(j.error))
  await old.titled(/loose end|Solid/); await old.shot('health')
  assert.ok((await old.ask('health')).checks.every((c) => c.got && c.name)); quiet(old)
})

test('a Reset USB says what is on it and what is not', async () => {
  const { page } = old
  await old.go('backups/usb'); await page.locator('input[name=stick]').first().check(); await page.getByText('Only Iterum', { exact: true }).click()
  const j = await old.work('usb', () => old.press(/^Copy to/)); await page.waitForTimeout(600); await old.shot('usb')
  if (j.state === 'failed') await page.locator('main .oops, main [role=alert]').first().waitFor()
  // Version 0.0.0 has no release to fetch the offline installer from. It has to say so.
  assert.ok(j.state === 'failed' ? j.error.message : j.result.left_out.length || j.result.notes.length, JSON.stringify(j)); quiet(old)
})

test('another PC opens the backup and sees the plan before anything happens', async () => {
  fresh = await start(pc.dir, 'new')
  const { page } = fresh
  await fresh.titled('Put your hand here.'); await fresh.press('Skip this'); await fresh.press('I already have a backup'); await fresh.titled('Bring it back.')
  await fresh.press('Open another backup')
  await fresh.dialog.getByLabel('Or another folder').fill(pc.dir); await page.keyboard.press('Enter'); await fresh.dialog.getByText('There is no backup of Iterum in it').waitFor()
  await fresh.dialog.getByLabel('Or another folder').fill(stick); await page.keyboard.press('Enter')
  const field = fresh.page.getByRole('dialog', { name: /^Open/ }).locator('input[type=password]')
  await field.fill('not the right one'); await page.keyboard.press('Enter'); await page.getByText('That isn’t the passphrase of this place.').waitFor()
  await field.fill(phrase + ' too'); await page.keyboard.press('Enter')
  await fresh.press(/^Restore from/); await fresh.titled('What do you want back?')
  await fresh.press('Yes, import previous settings'); await fresh.press('Yes, import previous settings', fresh.dialog)
  await page.getByText('Your previous settings are in use. Schedules').waitFor(); await fresh.shot('choose')
  await fresh.press('Next'); await fresh.titled('Where should it go?')
  await fresh.press('Next'); await page.getByText('How this was decided').waitFor()
  await fresh.press('Next'); await fresh.titled('Read it before you say yes.')
  await page.getByText('need your hand').waitFor(); await fresh.shot('plan')
  const home = JSON.parse(readFileSync(join(pc.dir, 'new.json'), 'utf8')).folders
  assert.ok(home && !existsSync(join(pc.dir, 'new/C/Users/samantha/Desktop/todo.txt')), 'nothing happened yet')
  quiet(fresh)
})

test('files come back, and what did not work is told one by one', async () => {
  const { page } = fresh
  await page.getByLabel('I’ve read the plan').check()
  const j = await fresh.work('restore', () => page.locator('.foot .btn.main').click())
  await fresh.titled(/attention$/); assert.equal(j.state, 'done')
  const at = (p) => join(pc.dir, 'new', p)
  assert.equal(readFileSync(at('C/Users/samantha/Desktop/todo.txt'), 'utf8'), 'milk')
  assert.equal(readFileSync(at('D/Projects/shop-api/new.js'), 'utf8'), 'work in progress')
  assert.equal(readFileSync(at('C/Users/samantha/Documents/Uni/thesis.docx'), 'utf8'), 'only copy')
  // No installer may run on a made-up PC. Each of these has to stay visible, with a way to go on.
  const rows = (await fresh.ask('restore_rows', { run: j.about })).rows
  assert.ok(rows.some((r) => r.state === 'failed'), 'an app that is not there is not called done')
  await page.getByText('Try it another way').first().waitFor()
  assert.equal(await page.getByText(/^Waiting for/).count(), 0, 'what only waits is told where it waits')
  await fresh.shot('results')
  await fresh.work('restore', () => page.getByRole('button', { name: /^Try again/ }).first().click()); await fresh.titled(/attention$/); quiet(fresh)
})

test('undo takes back what the restore made, and leaves what changed since', async () => {
  const { page } = fresh, note = join(pc.dir, 'new/C/Users/samantha/Desktop/todo.txt')
  writeFileSync(note, 'milk and bread')
  await fresh.press('Undo this restore'); await page.getByRole('button', { name: 'Take everything back' }).waitFor(); await page.waitForTimeout(900); await fresh.shot('undo'); assert.deepEqual(await look(page), [])
  await fresh.press('Take everything back')
  assert.match(await fresh.dialog.innerText(), /shop-api/, 'the list is shown once more')
  assert.equal((await fresh.work('undo', () => fresh.press('Take it back', fresh.dialog))).state, 'done')
  assert.equal(readFileSync(note, 'utf8'), 'milk and bread', 'changed since, so it stays')
  assert.ok(!existsSync(join(pc.dir, 'new/D/Projects/shop-api/new.js'))); quiet(fresh)
})

test('files that get encrypted raise an alarm, and the last good backup is kept', async () => {
  const { page } = old, dir = join(pc.dir, 'old/C/Users/sam/Documents/Holiday'), at = (n) => join(dir, `${n}.jpg`)
  const place = (await old.ask('places')).find((x) => x.newest && !x.add_only).id, look = () => old.work('scan', () => old.ask('scan')), save = () => old.work('backup', () => old.ask('backup', { place }))
  mkdirSync(dir)
  for (let n = 0; n < 30; n++) writeFileSync(at(n), Buffer.concat([Buffer.from([0xff, 0xd8, 0xff, 0xe0]), Buffer.alloc(300, n)]))
  await look(); const good = (await save()).result.snapshot
  for (let n = 0; n < 30; n++) { writeFileSync(at(n) + '.locked', Buffer.alloc(300, n ^ 0x5a)); rmSync(at(n)) }
  await look(); assert.equal((await save()).result.much_changed, true)
  await old.go('home'); await page.getByText('Something may be encrypting your files').first().waitFor()
  await old.go('backups'); await page.getByRole('alert').getByText('.locked', { exact: true }).waitFor(); await old.shot('alarm')
  assert.ok((await old.ask('backups')).backups.find((b) => b.id === good).pinned)
  await old.press('See what changed'); await page.getByText(/\.locked/).first().waitFor(); quiet(old)
})

for (const [name, w, h, set] of [
  ['full, by day', 1440, 920, { mode: 'full', theme: 'day', text: 100 }], ['full, by night, in a small window', 1000, 680, { mode: 'full', theme: 'night', text: 100 }],
  ['minimal, by day', 1366, 768, { mode: 'minimal', theme: 'day', text: 100 }], ['minimal, by night, with the largest text', 1280, 720, { mode: 'minimal', theme: 'night', text: 150 }], ['minimal, in the smallest window', 760, 560, { mode: 'minimal', theme: 'day', text: 100 }],
]) test(`every page: ${name}`, async () => {
  const bad = []
  await old.ask('settings_change', { with: { look: { ...set, calm: true } } })
  await old.page.reload(); await old.page.locator('h1').first().waitFor(); await old.size(w, h)
  for (const p of pages) {
    await old.go(p, set.mode === 'full' ? 900 : 450)
    if (await old.page.locator('.wait').count()) await old.page.locator('.wait').first().waitFor({ state: 'detached' })
    await old.shot(`${name.replaceAll(/[ ,]+/g, '-')}-${p.replaceAll('/', '_')}`)
    for (const x of await look(old.page)) bad.push(`${p}: ${x}`)
  }
  assert.deepEqual(bad, []); quiet(old)
})

test('an alarm ends when the person says so', async () => {
  await old.go('backups'); await old.press('That was me'); await old.shot('alarm-over'); await old.press('Yes, all is well', old.dialog)
  await old.page.getByRole('alert').waitFor({ state: 'detached' }); assert.equal(await old.ask('alarm'), null)
  // An online folder without encryption is refused before anything is sent.
  await old.go('settings/storage'); await old.press('Add another place'); await old.dialog.getByText('Online folder').click()
  await old.dialog.getByLabel('Address').fill('http://cloud.example.com/dav'); await old.dialog.getByLabel('Your name there').fill('sam'); await old.dialog.getByLabel('Password', { exact: true }).fill('made up')
  await old.press('Next', old.dialog); await old.dialog.getByText(/no encryption/).waitFor(); await old.shot('online-folder'); await old.press('Cancel', old.dialog); quiet(old)
})

test('the window breaks, comes back, and the work under it goes on', async () => {
  await old.ask('settings_change', { with: { look: { mode: 'minimal', theme: 'day', text: 100, calm: true } } })
  const was = (await old.ask('job'))?.id, on = (await old.ask('places')).find((x) => x.newest).id, end = old.breaker()
  await old.ask('backup', { place: on, check: 'new' }); end()
  await old.connect()
  await old.page.getByText('The window broke and was opened again.').first().waitFor(); await old.shot('redrawn')
  assert.equal(old.process.exitCode, null, 'Iterum itself never stopped')
  let j
  for (let i = 0; i < 600 && !(j && j.id !== was && j.ended); i++) { j = await old.ask('job'); await new Promise((r) => setTimeout(r, 200)) }
  assert.equal(j.state, 'done', JSON.stringify(j).slice(0, 600))

  // Only the page dies, not the whole browser part.
  const c = await old.page.context().newCDPSession(old.page); old.closing = true
  void c.send('Page.crash').catch(() => {})
  await new Promise((r) => setTimeout(r, 3000)); await old.browser.close().catch(() => {}); old.closing = false
  await old.connect(); await old.page.getByText('The window broke and was opened again.').first().waitFor()
})

test('closing the window ends Iterum, and nothing of it stays behind', async () => {
  // A test copy must never find the public version, or it would install that when it closes.
  assert.equal((await old.page.evaluate(() => window.__TAURI_INTERNALS__.invoke('update_check', { fetch: false }))).state, 'none')
  const p = old.process, gone = new Promise((r) => p.once('exit', r)); old.closing = true
  // Without /F this is the same as the cross in the corner.
  execFileSync('taskkill', ['/PID', String(p.pid)])
  assert.equal(await Promise.race([gone, new Promise((r) => setTimeout(r, 20000, 'still there'))]), 0)
})

test('Explorer opens the earlier versions of a file', async () => {
  const file = join(pc.dir, 'old/C/Users/sam/Documents/Uni/thesis.docx')
  old = await start(pc.dir, 'old', ['--versions', file])
  await old.titled(/It was all of these|No earlier one/); await old.page.getByText('thesis.docx', { exact: true }).first().waitFor(); quiet(old)
})
