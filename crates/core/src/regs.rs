//! Registry keys that a recipe names. Only below the person's own `Software`, never whole hives.

use crate::machine::{Hive, Machine};
use iterum_format::{Code, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use winreg::enums::{KEY_READ, KEY_WRITE, RegType};
use winreg::{RegKey, RegValue};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Value {
    pub kind: u32,
    /// Hexadecimal, exactly as Windows keeps it.
    pub data: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tree {
    pub values: BTreeMap<String, Value>,
    pub keys: BTreeMap<String, Tree>,
}
/// One value that is written: what stood there and what comes. `None` means nothing did.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Written {
    pub key: String,
    pub name: String,
    pub old: Option<Value>,
    pub new: Value,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    pub values: Vec<Written>,
    pub made: Vec<String>,
}

const KINDS: [RegType; 6] = [RegType::REG_SZ, RegType::REG_EXPAND_SZ, RegType::REG_BINARY, RegType::REG_DWORD, RegType::REG_MULTI_SZ, RegType::REG_QWORD];
const MOST: usize = 4 << 20;

fn bytes(s: &str) -> Vec<u8> {
    s.as_bytes().chunks(2).filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()
}
fn of(v: &RegValue) -> Value {
    Value { kind: v.vtype.clone() as u32, data: iterum_format::crypto::hex(&v.bytes) }
}
fn to(v: &Value) -> Option<RegValue<'static>> {
    let vtype = KINDS.iter().find(|k| (*k).clone() as u32 == v.kind)?.clone();
    Some(RegValue { bytes: bytes(&v.data).into(), vtype })
}

/// Places a key may be in, whatever a recipe or a backup says.
pub fn allowed(key: &str) -> bool {
    let k = key.to_lowercase().replace('/', "\\");
    let closed = ["software\\microsoft\\windows\\", "software\\microsoft\\windows nt\\", "software\\policies", "software\\classes", "software\\microsoft\\command processor"];
    k.starts_with("software\\") && k.len() > 9 && !k.contains("..") && !k.contains('\0') && k != "software\\microsoft" && !closed.iter().any(|c| k.starts_with(c) || format!("{k}\\") == *c)
}

pub fn read(m: &Machine, key: &str) -> Option<Tree> {
    fn go(k: &RegKey, left: &mut usize, depth: u8) -> Tree {
        let mut t = Tree::default();
        for (n, v) in k.enum_values().flatten() {
            if KINDS.contains(&v.vtype) && v.bytes.len() <= *left {
                *left -= v.bytes.len();
                t.values.insert(n, of(&v));
            }
        }
        if depth < 16 {
            t.keys = k.enum_keys().flatten().filter_map(|n| Some((n.clone(), go(&k.open_subkey(&n).ok()?, left, depth + 1)))).collect();
        }
        t
    }
    allowed(key).then(|| m.key(Hive::User, &key.replace('/', "\\"))).flatten().map(|k| go(&k, &mut MOST.clone(), 0))
}

/// Works out what [`write`] would do, so it can be written down first. Text goes through `moved` for old paths.
pub fn before(m: &Machine, key: &str, t: &Tree, moved: &dyn Fn(&str) -> String) -> Result<Before> {
    if !allowed(key) {
        return Err(Error::new(Code::PolicyBlocked, format!("Iterum does not write to {key}")));
    }
    fn go(m: &Machine, key: &str, t: &Tree, moved: &dyn Fn(&str) -> String, b: &mut Before) {
        let k = m.key(Hive::User, key);
        if k.is_none() {
            b.made.push(key.into());
        }
        for (n, v) in &t.values {
            let Some(mut r) = to(v) else { continue };
            if matches!(r.vtype, RegType::REG_SZ | RegType::REG_EXPAND_SZ) {
                let s = String::from_utf16_lossy(&r.bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
                r.bytes = moved(s.trim_end_matches('\0')).encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>().into();
            }
            let old = k.as_ref().and_then(|k| k.get_raw_value(n).ok()).map(|v| of(&v));
            // Something Iterum could not put back is not written over.
            if old.as_ref().is_some_and(|o| to(o).is_none()) {
                continue;
            }
            b.values.push(Written { key: key.into(), name: n.clone(), old, new: of(&r) });
        }
        for (n, s) in &t.keys {
            go(m, &format!(r"{key}\{n}"), s, moved, b);
        }
    }
    let mut b = Before::default();
    go(m, &key.replace('/', "\\"), t, moved, &mut b);
    Ok(b)
}
/// Writes the new values. Others in the same key stay.
pub fn write(m: &Machine, b: &Before) -> Result<()> {
    let open = |key: &str| {
        if !allowed(key) {
            return Err(Error::new(Code::PolicyBlocked, format!("Iterum does not write to {key}")));
        }
        m.key_with(Hive::User, key, KEY_READ | KEY_WRITE).or_else(|e| create(m, key).ok_or(e)).map_err(Error::from)
    };
    for key in &b.made {
        open(key)?;
    }
    for w in &b.values {
        if let Some(v) = to(&w.new) {
            open(&w.key)?.set_raw_value(&w.name, &v)?;
        }
    }
    Ok(())
}
/// Unlike the machine's own function, this makes the key when it is missing.
fn create(m: &Machine, key: &str) -> Option<RegKey> {
    let mut at = key.rsplit_once('\\')?;
    let mut rest = vec![at.1];
    let base = loop {
        if let Ok(k) = m.key_with(Hive::User, at.0, KEY_READ | KEY_WRITE) {
            break k;
        }
        at = at.0.rsplit_once('\\')?;
        rest.push(at.1);
    };
    rest.reverse();
    base.create_subkey(rest.join("\\")).ok().map(|k| k.0)
}

/// Takes back [`write`], newest first. Values that somebody changed since stay and are named.
/// Keys that Iterum made go when they are empty.
pub fn put_back(m: &Machine, b: &Before) -> Result<Vec<String>> {
    let mut left = vec![];
    for w in b.values.iter().rev() {
        if !allowed(&w.key) {
            continue;
        }
        let Ok(k) = m.key_with(Hive::User, &w.key, KEY_READ | KEY_WRITE) else { continue };
        let now = k.get_raw_value(&w.name).ok().map(|v| of(&v));
        if now == w.old {
            continue;
        }
        if now.as_ref() != Some(&w.new) {
            left.push(format!(r"{}\{}", w.key, w.name));
            continue;
        }
        match w.old.as_ref().and_then(to) {
            Some(v) => k.set_raw_value(&w.name, &v)?,
            None => k.delete_value(&w.name)?,
        }
    }
    for key in b.made.iter().rev() {
        let empty = m.key(Hive::User, key).is_some_and(|k| k.enum_values().next().is_none() && k.enum_keys().next().is_none());
        if let (true, Some((up, n))) = (empty && allowed(key), key.rsplit_once('\\'))
            && let Ok(k) = m.key_with(Hive::User, up, KEY_READ | KEY_WRITE)
        {
            let _ = k.delete_subkey(n);
        }
    }
    Ok(left)
}

#[cfg(test)]
mod tests {
    use super::*;
    use winreg::enums::HKEY_CURRENT_USER;

    #[test]
    fn keys_come_back_and_go_away_again() {
        let d = tempfile::tempdir().unwrap();
        let mut m = Machine::made_up(d.path(), "sam");
        let root = format!(r"Software\IterumTest\regs-{}", std::process::id());
        m.registry = Some(root.clone());
        let k = m.key_with(Hive::User, r"Software\Acme\Editor\Fonts", KEY_READ | KEY_WRITE).unwrap();
        k.set_value("Path", &r"C:\Users\sam\Fonts").unwrap();
        k.set_value("Size", &12u32).unwrap();
        let t = read(&m, "Software/Acme/Editor").unwrap();
        assert_eq!(t.keys["Fonts"].values.len(), 2);
        RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&root).unwrap();
        m.key_with(Hive::User, r"Software\Acme\Editor", KEY_READ | KEY_WRITE).unwrap().set_value("Mine", &"stays").unwrap();
        let b = before(&m, "Software/Acme/Editor", &t, &|s| s.replace("sam", "samira")).unwrap();
        assert!(m.key(Hive::User, r"Software\Acme\Editor\Fonts").is_none(), "looking changes nothing");
        write(&m, &b).unwrap();
        assert_eq!(m.key(Hive::User, r"Software\Acme\Editor\Fonts").unwrap().get_value::<String, _>("Path").unwrap(), r"C:\Users\samira\Fonts");
        assert!(put_back(&m, &b).unwrap().is_empty());
        assert!(m.key(Hive::User, r"Software\Acme\Editor\Fonts").is_none());
        assert_eq!(m.key(Hive::User, r"Software\Acme\Editor").unwrap().get_value::<String, _>("Mine").unwrap(), "stays");
        for bad in ["Software", r"Software\Microsoft\Windows\CurrentVersion\Run", r"Software\Policies\x", r"Software\Classes\exefile", r"System\x", r"Software\..\x"] {
            assert!(!allowed(bad), "{bad}");
            assert!(before(&m, bad, &t, &|s| s.into()).is_err());
        }
        RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&root).unwrap();
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(r"Software\IterumTest");
    }
}
