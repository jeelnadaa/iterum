//! The vault, the recovery key and its parts, and passwords on their way between browsers.

use super::keep::long_enough;
use super::*;
use crate::keybox::{How, Keybox};
use crate::{hello, keys};
use crate::passwords::Desk;
use crate::vault::{self, Draft, Pasted};
use iterum_format::shares;
use iterum_format::vault::{Field, FieldKind, Secret};

impl Engine {
    pub(super) fn vault_state(&self) -> Result<Value> {
        out(json!({ "exists": self.vault.exists(), "open": self.vault.is_open(), "saved": self.vault.is_saved(&self.db), "proven": self.vault.is_proven(), "hello": self.db.get::<Value>("hello")?.is_some(), "recovery": self.db.get::<String>("recovery")?.is_some(), "shares": self.db.get::<(u8, u8)>("shares")? }))
    }
    fn opened(&self) -> Result<Value> {
        let v = self.vault_state()?;
        self.say("vault", &v);
        Ok(v)
    }
    fn proven(&self) -> Result<()> {
        if self.vault.is_proven() { Ok(()) } else { Err(Error::new(Code::AuthRequired, "type the vault password once more first")) }
    }

    pub(super) fn safe(self: &Arc<Self>, cmd: &str, a: &Args) -> Option<Result<Value>> {
        let r = (|| match cmd {
            "vault" => self.vault_state(),
            "vault_create" => {
                let rk = RecoveryKey::random();
                self.vault.create_with(&a.s("password")?, self.cost(), &rk)?;
                self.keep_recovery(&rk)?;
                self.opened()?;
                out(json!({ "recovery": rk.text().to_string() }))
            }
            "vault_unlock" => {
                self.vault.unlock(&a.s("password")?)?;
                self.opened()
            }
            "vault_unlock_recovery" => {
                let rk = self.typed_recovery(a)?;
                self.vault.unlock_with_recovery(&rk)?;
                self.keep_recovery(&rk)?;
                self.opened()
            }
            "vault_unlock_hello" => {
                let kept = self.db.get("hello")?.ok_or_else(|| Error::new(Code::NeverSeen, "turn on Windows Hello for the vault first"))?;
                self.vault.unlock_with_key(hello::answer(&kept)?)?;
                self.opened()
            }
            "vault_hello" => {
                if a.get("on")? {
                    self.proven()?;
                    if !hello::is_there() {
                        return Err(Error::new(Code::HardwareFeatureOff, "Windows Hello is not set up on this PC. Turn it on in Windows Settings, under Sign-in options"));
                    }
                    self.db.set("hello", &hello::turn_on(&self.vault.key()?)?)?;
                } else {
                    self.db.unset("hello")?;
                    hello::turn_off();
                }
                self.vault_state()
            }
            "vault_lock" => {
                self.vault.lock();
                self.opened()
            }
            "vault_prove" => {
                self.vault.prove(&a.s("password")?)?;
                self.vault_state()
            }
            "vault_password" => {
                let new = a.s("new")?;
                long_enough(&new)?;
                self.vault.prove(&a.s("old")?)?;
                self.vault.set_password(&new, self.cost())?;
                NOTHING
            }
            // ---- keys
            "keys" => self.keys(a),
            "keys_keep" => {
                let (ids, seen) = (a.get::<HashSet<String>>("ids")?, self.seen(a)?);
                let l: Vec<&Item> = seen.scan.items.iter().filter(|i| ids.contains(&i.id)).collect();
                let r = self.keybox(&seen.machine).keep(&l)?;
                let bad: Vec<Value> = r.iter().filter_map(|(id, e)| Some(json!({ "id": id, "name": l.iter().find(|i| i.id == *id)?.name, "error": e.as_ref()? }))).collect();
                out(json!({ "kept": r.len() - bad.len(), "failed": bad }))
            }
            "keys_back" => {
                let m = self.m();
                let b = self.keybox(&m).put_back(&a.s("entry")?, a.opt::<PathBuf>("to")?.as_deref(), a.or::<How>("how")?)?;
                // The task of a restore is done when nothing that matters is missing any more.
                if !self.keybox(&m).list()?.iter().any(|x| x.state != "here" && x.weight != keys::Weight::Easy) {
                    for t in tasks::open(&self.db)?.iter().filter(|t| t.kind == "key") {
                        tasks::set(&self.db, &t.id, "done", None)?;
                    }
                }
                out(b)
            }
            // ---- the sheet of paper
            "recovery_show" => {
                self.proven()?;
                let rk = self.kept_recovery()?.ok_or_else(|| Error::new(Code::NeverSeen, "this PC doesn’t know your recovery key. Make a new one, or type the one you have"))?;
                out(json!({ "recovery": rk.text().to_string() }))
            }
            "recovery_check" => {
                let rk = self.typed_recovery(a)?;
                self.vault.check_recovery(&rk)?;
                NOTHING
            }
            "recovery_new" => {
                self.proven()?;
                self.idle()?;
                let rk = RecoveryKey::random();
                self.vault.set_recovery(&rk)?;
                self.keep_recovery(&rk)?;
                self.db.unset("shares")?;
                let (mut done, mut left) = (vec![], vec![]);
                for p in storage::list(&self.db)? {
                    let file = matches!(p.at, storage::Where::File { .. });
                    match self.repo(&p.id).and_then(|r| if file { Err(Error::new(Code::DestinationUnsupported, "a file")) } else { r.set_recovery(&rk) }) {
                        Ok(()) => done.push(p.name),
                        Err(_) => left.push(p.name),
                    }
                }
                self.db.note("vault", "a new recovery key was made", false);
                out(json!({ "recovery": rk.text().to_string(), "changed": done, "left": left }))
            }
            "shares_make" => {
                self.proven()?;
                let (needed, of) = (a.get::<u8>("needed")?, a.get::<u8>("of")?);
                let rk = self.kept_recovery()?.ok_or_else(|| Error::new(Code::NeverSeen, "make a new recovery key first"))?;
                let parts = shares::split(&rk, needed, of)?;
                self.db.set("shares", &(needed, of))?;
                out(parts.iter().map(|p| json!({ "number": p.number(), "text": p.text() })).collect::<Vec<_>>())
            }
            "shares_join" => {
                let parts: Vec<shares::Part> = a.get::<Vec<String>>("parts")?.iter().filter(|p| !p.trim().is_empty()).map(|p| shares::Part::parse(p)).collect::<Result<_>>()?;
                out(json!({ "recovery": shares::join(&parts)?.text().to_string() }))
            }
            // ---- entries
            "vault_list" => out(self.vault.list(&self.db)?),
            "vault_save" => out(self.vault.save(&self.db, a.get::<Draft>("entry")?)?),
            "vault_field" => out(self.vault.field(&a.s("id")?, &a.s("name")?)?.to_string()),
            "vault_copy" => {
                let s = own::get(&self.db)?.vault.clear_seconds;
                self.vault.copy(&a.s("id")?, &a.s("name")?, Duration::from_secs(s))?;
                out(s)
            }
            "vault_delete" => {
                self.vault.delete(&self.db, &a.s("id")?)?;
                NOTHING
            }
            "vault_versions" => {
                let id = a.s("id")?;
                out(self.vault.read(|c| c.get(&id).map(|e| e.before.iter().map(|v| json!({ "rev": v.rev, "time": v.time, "title": v.title, "fields": v.fields.iter().map(|f| &f.name).collect::<Vec<_>>() })).collect::<Vec<_>>()))?)
            }
            "vault_revert" => {
                let (id, rev) = (a.s("id")?, a.s("rev")?);
                self.vault.change(&self.db, |c| c.revert(&id, &rev))?;
                NOTHING
            }
            "vault_templates" => out(self.vault.read(vault::templates)?),
            "vault_template_set" => {
                let (name, fields) = (a.s("name")?, a.or::<Vec<(String, FieldKind)>>("fields")?);
                self.vault.change(&self.db, |c| {
                    if fields.is_empty() {
                        c.templates.remove(&name);
                    } else {
                        c.templates.insert(name.clone(), fields.iter().map(|f| Field { name: f.0.clone(), kind: f.1, value: Secret::default() }).collect());
                    }
                    Ok(())
                })?;
                NOTHING
            }
            // Small files such as a recovery-code list or a key.
            "vault_file" => {
                use base64::Engine as _;
                let p: PathBuf = a.get("path")?;
                if std::fs::metadata(&p)?.len() > 2 << 20 {
                    return Err(Error::new(Code::FormatUnsupported, "the vault takes files up to 2 MB. Put larger ones into a folder of the backup, which is encrypted too"));
                }
                out(json!({ "name": p.file_name().unwrap_or_default().to_string_lossy(), "value": base64::engine::general_purpose::STANDARD.encode(std::fs::read(&p)?) }))
            }
            "vault_file_save" => {
                use base64::Engine as _;
                let v = self.vault.field(&a.s("id")?, &a.s("name")?)?;
                let b = base64::engine::general_purpose::STANDARD.decode(v.as_bytes()).map_err(|_| Error::corrupt("this file in the vault is not readable"))?;
                let to: PathBuf = a.get("to")?;
                let mut f = std::fs::File::create_new(&to)?;
                std::io::Write::write_all(&mut f, &b)?;
                NOTHING
            }
            // ---- many at once
            "vault_paste_look" => out(vault::pasted(&a.s("text")?)),
            "vault_paste" => {
                #[derive(Deserialize)]
                struct Row {
                    user: String,
                    password: String,
                    #[serde(default)]
                    more: Vec<String>,
                }
                let (service, columns) = (a.or::<String>("service")?, a.or::<Vec<String>>("columns")?);
                let rows = a.get::<Vec<Row>>("rows")?.into_iter().map(|r| vault::account(&service, &Pasted { user: r.user, password: r.password, more: r.more, sure: true, note: String::new() }, &columns)).collect();
                out(self.vault.add_all(&self.db, rows)?)
            }
            "vault_csv_look" => {
                let x = vault::read_csv(&zeroize::Zeroizing::new(std::fs::read(a.get::<PathBuf>("path")?)?))?;
                out(json!({ "from": x.from, "count": x.entries.len(), "skipped": x.skipped }))
            }
            "vault_csv" => {
                let p: PathBuf = a.get("path")?;
                let r = self.desk(&self.m()).import(&p, &a.or::<String>("folder")?, false)?;
                // Only this very file may be deleted afterwards, and only while it is unchanged.
                self.db.set("csv_taken", &(&p, print_of(&p)?))?;
                out(r)
            }
            "generate" => out(vault::generate(a.or::<usize>("length")?.max(8), a.or("symbols")?).to_string()),
            "smells" => out(vault::note_holds_secret(&a.s("text")?)),
            "copy_secret" => {
                vault::copy_for(&a.s("text")?, Duration::from_secs(own::get(&self.db)?.vault.clear_seconds))?;
                NOTHING
            }
            // ---- browsers
            "pass_list" => out(json!({ "works": passwords::list(&self.db)?, "left": passwords::left_behind(&self.db, &self.data)?, "done": self.db.get::<HashMap<String, i64>>("passwords_done")?.unwrap_or_default() })),
            "pass_take_begin" => out(self.desk(&self.m()).begin_take(&a.s("browser")?, &a.or::<String>("profile")?, &a.or::<String>("name")?)?),
            "pass_give_begin" => out(self.desk(&self.m()).begin_give(&a.s("browser")?, &a.or::<String>("profile")?, &a.or::<String>("name")?, a.opt::<HashSet<String>>("ids")?.as_ref())?),
            "pass_page" => {
                self.desk(&self.m()).show_page(&a.s("id")?)?;
                NOTHING
            }
            "pass_found" => out(self.desk(&self.m()).found(&a.s("id")?)?),
            "pass_take" => {
                let id = a.s("id")?;
                let w = passwords::list(&self.db)?.into_iter().find(|w| w.id == id);
                let t = self.desk(&self.m()).take(&id, &a.get::<PathBuf>("file")?)?;
                if let Some(w) = w {
                    let items: Vec<String> = self.seen.read().unwrap().iter().flat_map(|s| &s.scan.items).filter(|i| i.kind == Kind::Browser && i.fact("browser") == w.browser && (w.profile.is_empty() || i.fact("profile") == w.profile)).map(|i| i.id.clone()).collect();
                    self.dealt(&items, true)?;
                }
                out(t)
            }
            "pass_done" => {
                self.dealt(&[a.s("item")?], a.get("on")?)?;
                NOTHING
            }
            "pass_end" => {
                self.desk(&self.m()).end(&a.s("id")?)?;
                NOTHING
            }
            "pass_shred" => {
                let p: PathBuf = a.get("path")?;
                let taken = self.db.get::<(PathBuf, String)>("csv_taken")?.is_some_and(|t| t.0 == p && print_of(&p).is_ok_and(|h| h == t.1));
                if !taken && !passwords::left_behind(&self.db, &self.data)?.contains(&p) {
                    return Err(Error::new(Code::PolicyBlocked, "that is not a password file Iterum has taken in"));
                }
                passwords::shred(&p)?;
                self.db.unset("csv_taken")?;
                NOTHING
            }
            _ => Err(Error::new(Code::Unknown, "\0")),
        })();
        Some(r).filter(|r| !r.as_ref().is_err_and(|e| e.message == "\0"))
    }

    fn keybox<'a>(&'a self, m: &'a Machine) -> Keybox<'a> {
        Keybox { m, db: &self.db, data: &self.data, vault: &self.vault }
    }
    /// Every key on this PC with where it is safe, and every key in the vault with where it belongs.
    fn keys(&self, a: &Args) -> Result<Value> {
        let seen = self.seen(a).ok();
        let states = match &seen {
            Some(s) => self.key_states(&s.scan, None)?,
            None => HashMap::new(),
        };
        let here: Vec<Value> = seen.iter().flat_map(|s| &s.scan.items).filter_map(|i| Some(json!({ "id": i.id, "name": i.name, "at": i.location, "bytes": i.bytes, "changed": i.last_used, "why": i.why, "key": keys::of(i)?, "state": states.get(&i.id)? }))).collect();
        let back = if self.vault.is_open() { Some(self.keybox(&self.m()).list()?) } else { None };
        out(json!({ "scanned": seen.map(|s| s.scan.time), "vault": self.vault_state()?, "here": here, "back": back }))
    }

    /// Typed as the code itself, or as enough of its parts.
    fn typed_recovery(&self, a: &Args) -> Result<RecoveryKey> {
        match a.opt::<String>("recovery")? {
            Some(t) => RecoveryKey::parse(&t),
            None => shares::join(&a.get::<Vec<String>>("parts")?.iter().map(|p| shares::Part::parse(p)).collect::<Result<Vec<_>>>()?),
        }
    }
    fn desk<'a>(&'a self, m: &'a Machine) -> Desk<'a> {
        Desk { m, db: &self.db, data: &self.data, vault: &self.vault, hands: &*self.hands }
    }
    fn dealt(&self, items: &[String], on: bool) -> Result<()> {
        let mut d: HashMap<String, i64> = self.db.get("passwords_done")?.unwrap_or_default();
        for i in items {
            if on { d.insert(i.clone(), now()) } else { d.remove(i) };
        }
        self.db.set("passwords_done", &d)
    }
}
fn print_of(p: &std::path::Path) -> Result<String> {
    Ok(crypto::hex(blake3::hash(&std::fs::read(p)?).as_bytes()))
}
