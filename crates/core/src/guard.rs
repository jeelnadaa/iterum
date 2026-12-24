//! What Iterum refuses to remove, whoever asks.

use crate::machine::{Machine, same_path, starts_with};
use iterum_format::{Code, Error, Result};
use std::os::windows::fs::MetadataExt;
use std::path::Path;

/// Folders that never go as a whole.
const WHOLE: [&str; 22] = [
    "windows", "program_files", "program_files_x86", "program_data", "profile", "roaming_app_data", "local_app_data", "local_low", "desktop", "documents",
    "downloads", "pictures", "music", "videos", "saved_games", "public", "start_menu", "common_start_menu", "startup", "onedrive", "favorites", "contacts",
];

pub fn may_remove(m: &Machine, p: &Path) -> Result<()> {
    let no = |why: &str| Err(Error::new(Code::PolicyBlocked, format!("{} {why}", p.display())));
    if !p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return no("is not a full path");
    }
    if p.parent().is_none() || m.volumes.iter().any(|v| same_path(p, &v.mount)) {
        return no("is a whole drive");
    }
    if let Some(w) = m.folder("windows")
        && starts_with(p, w)
    {
        return no("belongs to Windows");
    }
    if WHOLE.iter().filter_map(|n| m.folder(n)).any(|f| starts_with(f, p)) {
        return no("is a folder Windows needs");
    }
    if let Some(users) = m.folder("profile").and_then(Path::parent)
        && p.parent().is_some_and(|x| same_path(x, users))
    {
        return no("is a whole user folder");
    }
    Ok(())
}

/// No folder between `base` and `p` may be a link, or a write could end up somewhere else.
pub fn no_links_between(base: &Path, p: &Path) -> Result<()> {
    let mut at = p.to_path_buf();
    while at.components().count() > base.components().count() {
        if let Ok(m) = std::fs::symlink_metadata(crate::win::verbatim(&at))
            && m.file_attributes() & crate::win::REPARSE != 0
            && !crate::win::is_cloud_only(m.file_attributes())
            && std::fs::read_link(&at).is_ok()
        {
            return Err(Error::new(Code::DestinationAmbiguous, format!("{} is a link to somewhere else", at.display())));
        }
        if !at.pop() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_drives_and_system_folders_are_never_removed() {
        let d = tempfile::tempdir().unwrap();
        let m = Machine::made_up(d.path(), "sam");
        let c = d.path().join("C");
        for p in ["", "Windows", r"Windows\System32\x.dll", "Users", r"Users\sam", r"Users\someone", "Program Files", "ProgramData", r"Users\sam\Documents", r"Users\sam\AppData", r"USERS\SAM\DOCUMENTS"] {
            let p = if p.is_empty() { c.clone() } else { c.join(p) };
            assert_eq!(may_remove(&m, &p).unwrap_err().code, Code::PolicyBlocked, "{}", p.display());
        }
        assert!(may_remove(&m, Path::new(r"C:\")).is_err() && may_remove(&m, Path::new("a")).is_err() && may_remove(&m, &c.join(r"Users\sam\Documents\x\..\..")).is_err());
        for p in [r"Users\sam\Documents\a.txt", r"Program Files\Tool", r"Python310"] {
            assert!(may_remove(&m, &c.join(p)).is_ok(), "{p}");
        }
    }

    #[test]
    fn a_link_on_the_way_is_noticed() {
        let d = tempfile::tempdir().unwrap();
        let (real, base) = (d.path().join("real"), d.path().join("base"));
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(base.join("ok")).unwrap();
        junction::create(&real, base.join("j")).unwrap();
        assert!(no_links_between(&base, &base.join("ok/new.txt")).is_ok());
        assert!(no_links_between(&base, &base.join("j/new.txt")).is_err());
        assert!(no_links_between(&base.join("j"), &base.join("j/new.txt")).is_ok(), "the chosen folder itself may be a link");
    }
}
