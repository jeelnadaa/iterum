//! A made-up PC with something planted in every place that is easy to miss.
#![allow(dead_code)]

pub mod shop;

use iterum_core::machine::Machine;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

pub struct Pc {
    pub m: Machine,
    pub root: PathBuf,
    key: String,
}
impl Drop for Pc {
    fn drop(&mut self) {
        let k = RegKey::predef(HKEY_CURRENT_USER);
        let _ = k.delete_subkey_all(&self.key);
        let _ = k.delete_subkey(r"Software\IterumTest");
    }
}

pub fn put(p: PathBuf, b: impl AsRef<[u8]>) -> PathBuf {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, b).unwrap();
    p
}
pub fn git(d: &Path, a: &[&str]) {
    let o = Command::new("git").args(["-c", "user.name=Sam", "-c", "user.email=sam@example.com", "-c", "init.defaultBranch=main", "-c", "core.autocrlf=false"]).args(a).current_dir(d).output().unwrap();
    assert!(o.status.success(), "{a:?}: {}", String::from_utf8_lossy(&o.stderr));
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let one = |c: &[u8]| {
        let n = (0..3).fold(0u32, |n, i| n << 8 | *c.get(i).unwrap_or(&0) as u32);
        (0..4).map(|i| if i <= c.len() { A[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }).collect::<String>()
    };
    b.chunks(3).map(one).collect()
}
/// Shaped like the real ones and worth nothing. Built here, so no file of the project looks like a key.
pub fn ssh_key() -> (String, String) {
    let part = |b: &[u8]| [&(b.len() as u32).to_be_bytes()[..], b].concat();
    let public = [part(b"ssh-ed25519"), part(&[7; 32])].concat();
    let body = [&b"openssh-key-v1\0"[..], &part(b"none"), &part(b"none"), &part(b""), &1u32.to_be_bytes(), &part(&public), &part(&[9; 40])].concat();
    let w = ["PRIVATE", "KEY"].join(" ");
    (format!("-----BEGIN OPENSSH {w}-----\n{}\n-----END OPENSSH {w}-----\n", base64(&body)), format!("ssh-ed25519 {}\n", base64(&public)))
}
pub fn update_key() -> (String, String) {
    let half = |note: &str, b: Vec<u8>| base64(format!("untrusted comment: {note}\n{}\n", base64(&b)).as_bytes());
    (half("rsign encrypted secret key", [&b"EdSc"[..], &[5; 154]].concat()), half("minisign public key", [&b"Ed"[..], &[3; 40]].concat()))
}

impl Pc {
    /// Nothing but a user, folders and an empty registry.
    pub fn empty(root: &Path, user: &str) -> Self {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let key = format!(r"Software\IterumTest\pc-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let mut m = Machine::made_up(root, user);
        m.registry = Some(key.clone());
        let pc = Self { m, root: root.into(), key };
        for p in [r"User\Environment", r"System\Control\Session Manager\Environment"] {
            pc.key(p);
        }
        pc
    }
    /// A PC another process already made.
    pub fn again(m: Machine, root: &Path) -> Self {
        Self { key: m.registry.clone().unwrap(), m, root: root.into() }
    }
    pub fn key(&self, p: &str) -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"{}\{p}", self.key)).unwrap().0
    }
    pub fn app(&self, hive: &str, id: &str, values: &[(&str, &str)]) {
        let base = if hive == "User" { r"User\Software" } else { "Software" };
        let k = self.key(&format!(r"{base}\Microsoft\Windows\CurrentVersion\Uninstall\{id}"));
        for (n, v) in values {
            k.set_value(n, v).unwrap();
        }
    }
    pub fn home(&self) -> PathBuf {
        self.m.profile()
    }
    pub fn c(&self) -> PathBuf {
        self.root.join("C")
    }
    pub fn d(&self) -> PathBuf {
        self.root.join("D")
    }

    pub fn seeded(root: &Path) -> Self {
        let pc = Self::empty(root, "sam");
        let (home, c, d) = (pc.home(), pc.c(), pc.d());
        let (roaming, local) = (pc.m.roaming(), pc.m.local());
        // Personal files, old and new.
        put(home.join("Documents/Uni/thesis.docx"), "only copy");
        put(home.join("Pictures/2024/cat.jpg"), vec![7; 3000]);
        put(home.join("Downloads/manual.pdf"), "pdf");
        put(home.join("Desktop/todo.txt"), "milk");
        put(home.join("loose note.txt"), "x");
        put(c.join("RAW/a.cr2"), vec![1; 5000]);
        put(c.join("xfer/unknown.dat"), vec![2; 5000]);
        put(d.join("Photos/b.jpg"), vec![3; 5000]);
        put(home.join("Documents/keys/passwords.kdbx"), "kdbx");
        // Projects: one that exists only here, one that is safe elsewhere, one without Git.
        let origin = root.join("elsewhere/shop.git");
        fs::create_dir_all(&origin).unwrap();
        git(&origin, &["init", "--bare", "."]);
        fs::create_dir_all(d.join("Projects")).unwrap();
        for n in ["shop-api", "site"] {
            let p = d.join("Projects").join(n);
            git(&d.join("Projects"), &["clone", origin.to_str().unwrap(), n]);
            put(p.join("package.json"), r#"{"engines":{"node":">=20"}}"#);
            put(p.join(".gitignore"), ".env\nnode_modules\n");
            git(&p, &["checkout", "-B", n]);
            git(&p, &["add", "."]);
            git(&p, &["commit", "-m", "start"]);
            git(&p, &["push", "origin", n]);
            // An address on the internet. The made-up shop knows which folder is behind it.
            let hex: String = origin.to_str().unwrap().bytes().map(|b| format!("{b:02x}")).collect();
            git(&p, &["remote", "set-url", "origin", &format!("https://example.com/{hex}/shop.git")]);
        }
        put(d.join("Projects/shop-api/new.js"), "work in progress");
        put(d.join("Projects/shop-api/.env"), "KEY=made-up");
        put(d.join("Projects/shop-api/node_modules/x/index.js"), vec![b'x'; 2 << 20]);
        put(home.join("Documents/old-scraper/requirements.txt"), "requests");
        put(home.join("Documents/old-scraper/.python-version"), "3.10");
        // Installed apps.
        put(c.join("Program Files/Microsoft VS Code/Code.exe"), "MZ");
        pc.app("Machine", "{EA457B21}", &[("DisplayName", "Microsoft Visual Studio Code"), ("DisplayVersion", "1.108.2"), ("Publisher", "Microsoft Corporation"), ("InstallLocation", c.join("Program Files/Microsoft VS Code").to_str().unwrap()), ("UninstallString", r#""C:\x\unins000.exe""#), ("QuietUninstallString", r#""C:\x\unins000.exe" /SILENT"#)]);
        pc.app("User", "Discord", &[("DisplayName", "Discord"), ("DisplayVersion", "1.0.9"), ("Publisher", "Discord Inc.")]);
        pc.app("User", "PhotoEd", &[("DisplayName", "Photo editor 3.1"), ("DisplayVersion", "3.1"), ("Publisher", "Example"), ("URLInfoAbout", "https://example.com")]);
        pc.app("User", "pixelsnap", &[("DisplayName", "pixel-snap"), ("DisplayVersion", "0.7.1"), ("URLInfoAbout", "https://github.com/example/pixel-snap")]);
        pc.app("Machine", "{VC}", &[("DisplayName", "Microsoft Visual C++ 2022 X64 Additional Runtime"), ("Publisher", "Microsoft Corporation")]);
        put(roaming.join("Code/User/settings.json"), "{}");
        put(roaming.join("Code/User/globalStorage/state.vscdb"), "tokens");
        put(home.join(".vscode/extensions/extensions.json"), r#"[{"identifier":{"id":"rust-lang.rust-analyzer"},"version":"0.4.1"}]"#);
        put(roaming.join("tiny-tool/config.ini"), "a=b");
        put(roaming.join("tiny-tool/Cache/x"), "cache");
        // Portable apps, one with its origin written down by the browser.
        put(c.join("Tools/label-printer.exe"), "MZ no source");
        let gh = put(home.join("Desktop/quick/quick.exe"), "MZ");
        fs::write(format!("{}:Zone.Identifier", gh.display()), "[ZoneTransfer]\nReferrerUrl=https://github.com/example/quick\nHostUrl=https://github.com/example/quick/releases/download/v2.0/quick.exe").unwrap();
        // Developer tools: three Pythons, Java, Node through a manager, Rust and Go.
        for (hive, v, full, at) in [("User", "3.12", "3.12.8", d.join("Languages/Python312")), ("User", "3.10", "3.10.11", c.join("Python310")), ("Machine", "3.9-32", "3.9.13", c.join("Python39-32"))] {
            put(at.join("python.exe"), "MZ");
            put(at.join("Lib/site-packages/requests-2.32.0.dist-info/REQUESTED"), "");
            let base = if hive == "User" { r"User\Software" } else { r"Software\WOW6432Node" };
            pc.key(&format!(r"{base}\Python\PythonCore\{v}")).set_value("Version", &full).unwrap();
            pc.key(&format!(r"{base}\Python\PythonCore\{v}\InstallPath")).set_value("", &at.to_str().unwrap()).unwrap();
        }
        put(c.join("Program Files/Eclipse Adoptium/jdk-21.0.5/release"), "IMPLEMENTOR=\"Eclipse Adoptium\"\nJAVA_VERSION=\"21.0.5\"\nOS_ARCH=\"x86_64\"");
        put(c.join("Program Files/Eclipse Adoptium/jdk-21.0.5/bin/javac.exe"), "MZ");
        put(roaming.join("fnm/node-versions/v24.4.0/installation/node.exe"), "MZ");
        put(home.join(".rustup/settings.toml"), "default_toolchain = \"stable-x86_64-pc-windows-msvc\"\n");
        put(home.join(".rustup/toolchains/stable-x86_64-pc-windows-msvc/lib/rustlib/components"), "rustc-x86_64-pc-windows-msvc\nrust-std-x86_64-pc-windows-msvc\nrust-std-wasm32-unknown-unknown\n");
        put(home.join(".cargo/.crates2.json"), r#"{"installs":{"cat-feeder 0.1.0 (git+https://github.com/example/cat-feeder#abc)":{"features":[]}}}"#);
        put(home.join(".cargo/bin/cargo.exe"), "MZ");
        put(c.join("Program Files/Go/VERSION"), "go1.24.3\ntime 2026");
        put(c.join("bin/zz.exe"), "MZ mystery");
        pc.key(r"User\Environment").set_value("Path", &format!(r"{};{};{}", d.join("Languages/Python312").display(), c.join("bin").display(), c.join("OldTools/bin").display())).unwrap();
        pc.key(r"User\Environment").set_value("SHOP_API_TOKEN", &"abcdef").unwrap();
        // Browsers.
        let chrome = local.join("Google/Chrome/User Data");
        put(chrome.join("Local State"), r#"{"profile":{"info_cache":{"Default":{"name":"Me"},"Profile 1":{"name":"Work"}}}}"#);
        for p in ["Default", "Profile 1"] {
            put(chrome.join(p).join("Preferences"), "{}");
            put(chrome.join(p).join("Bookmarks"), r#"{"roots":{}}"#);
            put(chrome.join(p).join("Login Data"), "secret");
        }
        put(chrome.join("Default/Extensions/abcdefghijklmnopabcdefghijklmnop/1.0/manifest.json"), r#"{"name":"Block things","version":"1.0","update_url":"https://x"}"#);
        put(roaming.join("Mozilla/Firefox/profiles.ini"), "[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\n");
        put(roaming.join("Mozilla/Firefox/Profiles/abc.default-release/prefs.js"), "// prefs");
        put(roaming.join("Mozilla/Firefox/Profiles/abc.default-release/logins.json"), "{}");
        // Things people forget.
        put(home.join("Saved Games/Tiny Farm/slot1.sav"), "save");
        put(home.join("AppData/LocalLow/Example Studio/Moon/saves/1.dat"), "save");
        let (key, public) = ssh_key();
        put(home.join(".ssh/id_ed25519"), key);
        put(home.join(".ssh/id_ed25519.pub"), public);
        put(home.join(".ssh/config"), "Host build-server\n  HostName 192.0.2.7\n  IdentityFile ~/.ssh/id_ed25519\n");
        put(home.join(".npmrc"), "//registry.npmjs.org/:_authToken=made-up");
        // Signs the updates of a project. The project names the public half.
        let (key, public) = update_key();
        put(d.join("Projects/shop-api/desktop/tauri.conf.json"), format!(r#"{{"plugins":{{"updater":{{"pubkey":"{public}"}}}}}}"#));
        put(home.join(".tauri/shop.key"), key);
        put(home.join(".tauri/shop.key.pub"), public);
        put(home.join(".ssh/known_hosts"), "host");
        put(local.join("Packages/Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe/LocalState/plum.sqlite"), "notes");
        put(local.join("Packages/Microsoft.WindowsNotepad_8wekyb3d8bbwe/LocalState/TabState/a1.bin"), b"NP\0\0rest of an unsaved tab");
        put(local.join("Microsoft/Windows/Fonts/Hand.ttf"), "font");
        put(home.join("Documents/Outlook Files/old.pst"), "mail");
        // Two tools without an entry in Windows: one from Chocolatey, one from Scoop.
        for (id, more) in [("hexyl", ""), ("hexyl.portable", ""), ("chocolatey", ""), ("KB2919355", "")] {
            put(c.join(format!("ProgramData/chocolatey/lib/{id}/{id}.nuspec")), format!("<package><metadata><id>{id}</id><title>{id}{more}</title><version>0.17.0</version></metadata></package>"));
        }
        put(c.join("ProgramData/chocolatey/bin/choco.exe"), "MZ");
        put(home.join("scoop/apps/bat/current/manifest.json"), r#"{"version":"0.26.1","homepage":"https://github.com/sharkdp/bat"}"#);
        put(home.join("scoop/apps/bat/current/install.json"), r#"{"bucket":"main","architecture":"64bit"}"#);
        put(home.join("scoop/apps/scoop/current/manifest.json"), "{}");
        // As newer versions of Scoop write it, and as PowerShell likes to.
        put(home.join("scoop/apps/fd/current/scoop-manifest.json"), "\u{feff}{\"version\":\"10.3.0\"}");
        put(home.join("scoop/apps/fd/current/scoop-install.json"), r#"{"bucket":"extras","architecture":"64bit"}"#);
        let wsl = pc.key(r"User\Software\Microsoft\Windows\CurrentVersion\Lxss\{1}");
        wsl.set_value("DistributionName", &"Ubuntu").unwrap();
        wsl.set_value("BasePath", &local.join("wsl/ubuntu").to_str().unwrap()).unwrap();
        put(local.join("wsl/ubuntu/ext4.vhdx"), vec![0; 4096]);
        pc.key(r"User\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced").set_value("HideFileExt", &0u32).unwrap();
        pc.key(r"User\Network\Z").set_value("RemotePath", &r"\\nas\media").unwrap();
        fs::create_dir_all(c.join("Users/robin")).unwrap();
        put(c.join("Users/robin/private.txt"), "not mine");
        pc
    }
}
