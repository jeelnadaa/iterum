//! Emergency access: a recovery key split so that, for example, any 2 of 3 parts bring it back.

use crate::crypto::{b64, random};
use crate::keys::{CROCKFORD, RecoveryKey, in_groups};
use crate::{Code, Error, Result};
use blahaj::{Share, Sharks};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub set: [u8; 4],
    pub needed: u8,
    #[serde(with = "b64")]
    data: Vec<u8>,
}

pub fn split(rk: &RecoveryKey, needed: u8, of: u8) -> Result<Vec<Part>> {
    if needed < 2 || of < needed || of > 16 {
        return Err(Error::new(Code::Unknown, "choose at least 2 needed parts, and no more than 16 in total"));
    }
    let set = random();
    Ok(Sharks(needed).dealer(rk.bytes()).take(of as usize).map(|s| Part { set, needed, data: Vec::from(&s) }).collect())
}

pub fn join(parts: &[Part]) -> Result<RecoveryKey> {
    let bad = |m: String| Error::new(Code::AuthRequired, m);
    let first = parts.first().ok_or_else(|| bad("add the first part".into()))?;
    if parts.iter().any(|p| p.set != first.set || p.needed != first.needed) {
        return Err(bad("these parts come from different sets".into()));
    }
    let mut unique: Vec<&Part> = Vec::new();
    for p in parts {
        if !unique.contains(&p) {
            unique.push(p);
        }
    }
    if unique.len() < first.needed as usize {
        return Err(bad(format!("{} of {} needed parts so far", unique.len(), first.needed)));
    }
    let shares = unique.iter().map(|p| Share::try_from(p.data.as_slice())).collect::<Result<Vec<_>, _>>().map_err(|_| bad("one of the parts is damaged".into()))?;
    let k = Sharks(first.needed).recover(&shares).map_err(|_| bad("the parts do not fit together".into()))?;
    Ok(RecoveryKey::from_bytes(k.as_slice().try_into().map_err(|_| bad("the parts do not fit together".into()))?))
}

impl Part {
    /// Version, set, number needed, the part itself, then a check over all of it.
    pub fn text(&self) -> String {
        let mut b = vec![1];
        b.extend(self.set);
        b.push(self.needed);
        b.extend(&self.data);
        let c = blake3::derive_key("pcbk 1 part check", &b);
        b.extend(&c[..4]);
        in_groups(&CROCKFORD.encode(&b), 4)
    }
    pub fn parse(s: &str) -> Result<Self> {
        let bad = |m| Error::new(Code::AuthRequired, m);
        let raw = s.trim().as_bytes();
        let b = CROCKFORD.decode(raw).map_err(|_| bad("that is not a complete part"))?;
        if b.len() != 1 + 4 + 1 + 33 + 4 || b[0] != 1 {
            return Err(bad("that is not a complete part"));
        }
        let (body, check) = b.split_at(b.len() - 4);
        if blake3::derive_key("pcbk 1 part check", body)[..4] != *check {
            return Err(bad("that part has a typing mistake in it"));
        }
        Ok(Self { set: body[1..5].try_into().expect("4 bytes"), needed: body[5], data: body[6..].to_vec() })
    }
    /// Shown on the sheet so two parts can be told apart.
    pub fn number(&self) -> u8 {
        self.data[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_two_of_three_work_and_one_does_not() {
        let rk = RecoveryKey::random();
        let p: Vec<Part> = split(&rk, 2, 3).unwrap().iter().map(|p| Part::parse(&p.text()).unwrap()).collect();
        for pair in [[0, 1], [0, 2], [1, 2], [2, 0]] {
            assert_eq!(join(&[p[pair[0]].clone(), p[pair[1]].clone()]).unwrap().bytes(), rk.bytes());
        }
        assert_eq!(join(&p).unwrap().bytes(), rk.bytes());
        assert!(join(&p[..1]).unwrap_err().message.contains("1 of 2"));
        assert!(join(&[p[0].clone(), p[0].clone()]).is_err(), "the same part twice is still one part");
        assert!(join(&[]).is_err());
    }

    #[test]
    fn replaced_and_damaged_parts_are_named_as_such() {
        let rk = RecoveryKey::random();
        let (a, b) = (split(&rk, 2, 3).unwrap(), split(&rk, 2, 3).unwrap());
        assert!(join(&[a[0].clone(), b[1].clone()]).unwrap_err().message.contains("different sets"));
        let mut t = a[0].text().into_bytes();
        t[12] = if t[12] == b'7' { b'8' } else { b'7' };
        assert!(Part::parse(std::str::from_utf8(&t).unwrap()).is_err());
        assert!(split(&rk, 1, 3).is_err() && split(&rk, 4, 3).is_err());
    }
}
