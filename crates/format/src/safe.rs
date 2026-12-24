//! Names from a backup are untrusted. They must not leave the chosen folder or turn into a device.

use crate::{Error, Result};

const DEVICES: [&str; 7] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"];

fn is_device(name: &str) -> bool {
    let stem = name.split(['.', ':']).next().unwrap_or("").trim_end().to_uppercase();
    DEVICES.contains(&stem.as_str())
        || ["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p).is_some_and(|d| {
                let mut c = d.chars();
                matches!((c.next(), c.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
            })
        })
}

/// Fine as one file or folder name on Windows.
pub fn check_name(name: &str) -> Result<()> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.encode_utf16().count() > 255
        || name.ends_with(['.', ' '])
        || name.chars().any(|c| (c as u32) < 32 || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        || is_device(name);
    if bad { Err(Error::corrupt(format!("“{}” is not a safe Windows name", name.escape_debug()))) } else { Ok(()) }
}

/// The closest safe name, for showing or restoring something that had an unsafe one.
pub fn safe_name(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if (c as u32) < 32 || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    while s.encode_utf16().count() > 240 {
        s.pop();
    }
    while s.ends_with(['.', ' ']) {
        s.pop();
        s.push('_');
    }
    if s.is_empty() || is_device(&s) {
        s.insert(0, '_');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn dangerous_names_are_refused() {
        for n in ["", ".", "..", "a/b", "a\\b", "c:", "x:stream", "nul", "NUL.txt", "com1", "Lpt9.log", "COM¹", "a.", "a ", "a\0", "con .txt", "conin$"] {
            assert!(check_name(n).is_err(), "{n:?}");
            assert!(check_name(&safe_name(n)).is_ok(), "{n:?} became {:?}", safe_name(n));
        }
        for n in ["a", ".gitignore", "com", "com10", "console", "NULL", "ü 文件.txt", "a..b"] {
            assert!(check_name(n).is_ok(), "{n:?}");
        }
    }
    proptest! {
        #[test]
        fn a_safe_name_is_always_safe(s in "\\PC*") { prop_assert!(check_name(&safe_name(&s)).is_ok()); }
    }
}
