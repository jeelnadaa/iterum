//! Everything that talks to Windows directly. All of it runs as the normal user.

use iterum_format::{Code, Error, Result};
use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::Security::WinTrust::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::RestartManager::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, GUID, HSTRING, PCWSTR, PWSTR, w};

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
fn from_wide(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}
fn err(e: windows::core::Error) -> Error {
    // An HRESULT made from a Win32 code holds that code in its lower half.
    let c = e.code().0 as u32;
    let io = if c >> 16 == 0x8007 { std::io::Error::from_raw_os_error((c & 0xFFFF) as i32) } else { std::io::Error::from_raw_os_error(c as i32) };
    Error::from(io)
}
fn last() -> Error {
    std::io::Error::last_os_error().into()
}

/// The `\\?\` form, which allows long paths and stops Windows from “fixing” names.
pub fn verbatim(p: &Path) -> PathBuf {
    let s = p.as_os_str().to_string_lossy();
    if s.starts_with(r"\\?\") || s.starts_with(r"\\.\") {
        return p.into();
    }
    if let Some(r) = s.strip_prefix(r"\\") {
        return format!(r"\\?\UNC\{r}").into();
    }
    if s.as_bytes().get(1) == Some(&b':') {
        let mut o = OsString::from(r"\\?\");
        // Forward slashes are not understood in this form.
        o.push(OsString::from_wide(&p.as_os_str().encode_wide().map(|c| if c == b'/' as u16 { b'\\' as u16 } else { c }).collect::<Vec<_>>()));
        return o.into();
    }
    p.into()
}

// ---- files -----------------------------------------------------------------------------

pub const HIDDEN: u32 = 0x2;
pub const SYSTEM: u32 = 0x4;
pub const REPARSE: u32 = 0x400;
pub const ENCRYPTED: u32 = 0x4000;
/// The attributes worth putting back.
pub const KEEP_ATTRIBUTES: u32 = 0x1 | HIDDEN | SYSTEM | 0x20 | 0x100 | 0x2000; // read-only, archive, temporary, not indexed

/// Opening it would make OneDrive or a similar service download it.
pub fn is_cloud_only(attributes: u32) -> bool {
    attributes & (0x1000 | 0x0004_0000 | 0x0040_0000) != 0
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FileFacts {
    pub id: u64,
    pub links: u32,
    pub size: u64,
    pub modified: u64,
}
pub fn facts(f: &std::fs::File) -> Result<FileFacts> {
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i) }.map_err(err)?;
    let two = |h: u32, l: u32| (h as u64) << 32 | l as u64;
    Ok(FileFacts {
        id: two(i.nFileIndexHigh, i.nFileIndexLow),
        links: i.nNumberOfLinks,
        size: two(i.nFileSizeHigh, i.nFileSizeLow),
        modified: two(i.ftLastWriteTime.dwHighDateTime, i.ftLastWriteTime.dwLowDateTime),
    })
}

/// Size and times as they are now. What comes with a folder's list can be old: Windows updates it only
/// when a file is closed, and never for changes made through another name of the same file.
pub fn true_metadata(e: &std::fs::DirEntry) -> std::io::Result<std::fs::Metadata> {
    std::fs::symlink_metadata(verbatim(&e.path())).or_else(|_| e.metadata())
}

/// Opens for reading while others may keep writing, and tells Windows it will be read in order.
pub fn open_shared(p: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().read(true).share_mode(7).custom_flags(FILE_FLAG_SEQUENTIAL_SCAN.0).open(verbatim(p))
}

/// Names and sizes of extra data streams, without the main one.
pub fn streams(p: &Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let (name, mut d) = (wide(verbatim(p)), WIN32_FIND_STREAM_DATA::default());
    unsafe {
        let Ok(h) = FindFirstStreamW(PCWSTR(name.as_ptr()), FindStreamInfoStandard, &mut d as *mut _ as _, None) else { return out };
        loop {
            let n = from_wide(&d.cStreamName); // ":Zone.Identifier:$DATA"
            if let Some(n) = n.strip_prefix(':').and_then(|n| n.strip_suffix(":$DATA")).filter(|n| !n.is_empty()) {
                out.push((n.to_string(), d.StreamSize as u64));
            }
            if FindNextStreamW(h, &mut d as *mut _ as _).is_err() {
                break;
            }
        }
        let _ = FindClose(h);
    }
    out
}

/// The permission list as text, only when somebody set it on this very file or folder.
pub fn own_security(p: &Path) -> Option<String> {
    let name = wide(verbatim(p));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        if GetNamedSecurityInfoW(PCWSTR(name.as_ptr()), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, None, None, &mut sd).is_err() {
            return None;
        }
        let mut text = PWSTR::null();
        let ok = ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &mut text, None);
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        ok.ok()?;
        let s = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.0 as _)));
        let s = s?;
        // Inherited entries carry ID in their second field; they come back by themselves.
        let protected = s.starts_with("D:P");
        let own = s.split('(').skip(1).any(|a| a.split(';').nth(1).is_some_and(|f| !f.as_bytes().chunks(2).any(|c| c == b"ID")));
        (protected || own).then_some(s)
    }
}

/// Puts a permission list back. Accounts are changed by the caller first.
pub fn set_security(p: &Path, sddl: &str) -> Result<()> {
    let (name, text) = (wide(verbatim(p)), wide(sddl));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(text.as_ptr()), SDDL_REVISION_1, &mut sd, None).map_err(err)?;
        let (mut present, mut dacl, mut def) = (BOOL(0), std::ptr::null_mut(), BOOL(0));
        let r = GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut def).map_err(err).and_then(|()| {
            let how = if sddl.starts_with("D:P") { PROTECTED_DACL_SECURITY_INFORMATION } else { UNPROTECTED_DACL_SECURITY_INFORMATION };
            SetNamedSecurityInfoW(PCWSTR(name.as_ptr()), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | how, None, None, present.as_bool().then_some(dacl as _), None)
                .ok()
                .map_err(err)
        });
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        r
    }
}

pub fn set_attributes(p: &Path, a: u32) -> Result<()> {
    let n = wide(verbatim(p));
    let a = if a & KEEP_ATTRIBUTES == 0 { 0x80 } else { a & KEEP_ATTRIBUTES };
    unsafe { SetFileAttributesW(PCWSTR(n.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(a)) }.map_err(err)
}

/// Windows counts 100-nanosecond steps since 1601.
pub fn filetime(unix: i64) -> u64 {
    ((unix + 11_644_473_600) * 10_000_000) as u64
}
pub fn unix(filetime: u64) -> i64 {
    (filetime / 10_000_000) as i64 - 11_644_473_600
}

pub fn set_times(p: &Path, created: u64, modified: u64) -> Result<()> {
    let ft = |t: u64| FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let f = std::fs::OpenOptions::new().access_mode(FILE_WRITE_ATTRIBUTES.0).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0).open(verbatim(p))?;
    let (c, m) = (ft(created), ft(modified));
    unsafe { SetFileTime(HANDLE(f.as_raw_handle()), (created > 0).then_some(&c), None, (modified > 0).then_some(&m)) }.map_err(err)
}

/// Bytes free for this user on the drive that holds `p`, which need not exist yet.
pub fn free_space(p: &Path) -> Result<(u64, u64)> {
    let at = p.ancestors().find(|a| a.exists()).unwrap_or(p);
    let n = wide(at);
    let (mut free, mut total) = (0, 0);
    unsafe { GetDiskFreeSpaceExW(PCWSTR(n.as_ptr()), Some(&mut free), Some(&mut total), None) }.map_err(err)?;
    Ok((free, total))
}

/// Which programs hold a file open.
pub fn who_uses(p: &Path) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let (mut session, mut key) = (0, [0u16; CCH_RM_SESSION_KEY as usize + 1]);
        if RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())).is_err() {
            return out;
        }
        let n = wide(p);
        if RmRegisterResources(session, Some(&[PCWSTR(n.as_ptr())]), None, None).is_ok() {
            let (mut need, mut have, mut why) = (0, 16u32, 0);
            let mut info = vec![RM_PROCESS_INFO::default(); 16];
            if RmGetList(session, &mut need, &mut have, Some(info.as_mut_ptr()), &mut why).is_ok() {
                out = info[..have as usize].iter().map(|i| from_wide(&i.strAppName)).collect();
            }
        }
        let _ = RmEndSession(session);
    }
    out.sort();
    out.dedup();
    out
}

/// Tells Windows to remove something at the next start. Needs administrator rights.
pub fn delete_at_restart(p: &Path) -> Result<()> {
    let n = wide(verbatim(p));
    unsafe { MoveFileExW(PCWSTR(n.as_ptr()), None, MOVEFILE_DELAY_UNTIL_REBOOT) }.map_err(err)
}

// ---- drives ----------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Volume {
    /// `C:`
    pub letter: String,
    pub label: String,
    pub serial: String,
    /// `\\?\Volume{…}\`, which stays the same when the letter changes.
    pub guid: String,
    pub file_system: String,
    pub total: u64,
    pub free: u64,
    /// Physical disk numbers. More than one means a pool or mirror.
    pub disks: Vec<u32>,
    pub bus: String,
    /// `fixed`, `removable`, `network`, `optical`, `memory`.
    pub kind: String,
    /// `on`, `off`, `locked` or empty when unknown.
    pub bitlocker: String,
    pub is_windows: bool,
    pub model: String,
    pub ssd: Option<bool>,
}

impl Volume {
    /// The same drive, whatever its letter is now. Empty when it cannot be recognised.
    pub fn identity(&self) -> String {
        if self.serial.is_empty() || self.serial == "00000000" { String::new() } else { format!("vol:{}:{}", self.serial.to_lowercase(), self.total) }
    }
    pub fn root(&self) -> PathBuf {
        PathBuf::from(format!("{}\\", self.letter))
    }
}

pub fn volumes() -> Vec<Volume> {
    let mask = unsafe { GetLogicalDrives() };
    let windows = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| volume((b'A' + i) as char, &windows)).collect()
}

fn volume(l: char, windows: &str) -> Volume {
    let letter = format!("{l}:");
    let root = wide(format!("{letter}\\"));
    let r = PCWSTR(root.as_ptr());
    let kind = match unsafe { GetDriveTypeW(r) } {
        2 => "removable",
        3 => "fixed",
        4 => "network",
        5 => "optical",
        6 => "memory",
        _ => "unknown",
    };
    let mut v = Volume { is_windows: letter.eq_ignore_ascii_case(windows), letter, kind: kind.into(), ..Default::default() };
    unsafe {
        let (mut label, mut fs, mut serial) = ([0u16; 261], [0u16; 261], 0);
        if GetVolumeInformationW(r, Some(&mut label), Some(&mut serial), None, None, Some(&mut fs)).is_ok() {
            (v.label, v.file_system, v.serial) = (from_wide(&label), from_wide(&fs), format!("{serial:08x}"));
        }
        let _ = GetDiskFreeSpaceExW(r, None, Some(&mut v.total), Some(&mut v.free));
        let mut g = [0u16; 60];
        if GetVolumeNameForVolumeMountPointW(r, &mut g).is_ok() {
            v.guid = from_wide(&g);
        }
    }
    if kind == "fixed" || kind == "removable" {
        disk_facts(&mut v);
        v.bitlocker = bitlocker(&v.letter);
    }
    v
}

/// None of this needs administrator rights, because the drive is opened for questions only.
fn disk_facts(v: &mut Volume) {
    let open = |p: &str| std::fs::OpenOptions::new().access_mode(0).share_mode(7).open(p);
    let ask = |f: &std::fs::File, code: u32, input: &[u8], out: &mut [u8]| -> bool {
        let mut n = 0;
        unsafe { DeviceIoControl(HANDLE(f.as_raw_handle()), code, (!input.is_empty()).then_some(input.as_ptr() as _), input.len() as u32, Some(out.as_mut_ptr() as _), out.len() as u32, Some(&mut n), None) }.is_ok()
    };
    let Ok(f) = open(&format!(r"\\.\{}", v.letter)) else { return };
    let mut b = [0u8; 1024];
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().expect("4 bytes"));
    if ask(&f, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, &[], &mut b) {
        // Count, padding, then 24 bytes for each stretch, each starting with a disk number.
        v.disks = (0..(u32_at(&b, 0) as usize).min(40)).map(|i| u32_at(&b, 8 + i * 24)).collect();
        v.disks.sort();
        v.disks.dedup();
    }
    let Some(d) = v.disks.first().and_then(|d| open(&format!(r"\\.\PhysicalDrive{d}")).ok()) else { return };
    let query = |id: u32| [id.to_le_bytes(), 0u32.to_le_bytes(), [0; 4]].concat();
    b.fill(0);
    if ask(&d, IOCTL_STORAGE_QUERY_PROPERTY, &query(0), &mut b) {
        let text = |at: u32| -> String { b.get(at as usize..).filter(|_| at > 0).map(|s| s.iter().take_while(|c| **c != 0).map(|c| *c as char).collect::<String>()).unwrap_or_default() };
        v.model = format!("{} {}", text(u32_at(&b, 12)).trim(), text(u32_at(&b, 16)).trim()).trim().to_string();
        v.bus = match u32_at(&b, 28) {
            3 => "ATA",
            7 => "USB",
            8 => "RAID",
            10 => "SAS",
            11 => "SATA",
            12 => "SD card",
            13 => "MMC",
            14 => "virtual",
            15 => "virtual file",
            16 => "Storage Spaces",
            17 => "NVMe",
            _ => "",
        }
        .into();
    }
    b.fill(0);
    if ask(&d, IOCTL_STORAGE_QUERY_PROPERTY, &query(7), &mut b) && u32_at(&b, 4) >= 9 {
        v.ssd = Some(b[8] == 0); // StorageDeviceSeekPenaltyProperty
    }
}

/// What File Explorer shows, which needs no administrator rights.
fn bitlocker(letter: &str) -> String {
    com();
    let read = || -> windows::core::Result<i32> {
        unsafe {
            let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(format!("{letter}\\")), None)?;
            let mut key = PROPERTYKEY::default();
            PSGetPropertyKeyFromName(w!("System.Volume.BitLockerProtection"), &mut key)?;
            item.GetInt32(&key)
        }
    };
    match read() {
        Ok(1 | 3 | 5) => "on",
        Ok(2 | 4) => "off",
        Ok(6 | 7) => "locked",
        _ => "",
    }
    .into()
}

thread_local!(static COM: bool = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok());
pub fn com() {
    COM.with(|_| ());
}

// ---- known folders ---------------------------------------------------------------------

/// Folders Windows can place anywhere. The name is what backups use.
pub const KNOWN: &[(&str, &str, GUID)] = &[
    ("desktop", "Desktop", FOLDERID_Desktop),
    ("documents", "Documents", FOLDERID_Documents),
    ("downloads", "Downloads", FOLDERID_Downloads),
    ("pictures", "Pictures", FOLDERID_Pictures),
    ("music", "Music", FOLDERID_Music),
    ("videos", "Videos", FOLDERID_Videos),
    ("saved_games", "Saved Games", FOLDERID_SavedGames),
    ("favorites", "Favorites", FOLDERID_Favorites),
    ("contacts", "Contacts", FOLDERID_Contacts),
    ("profile", "Your user folder", FOLDERID_Profile),
    ("roaming_app_data", "App settings", FOLDERID_RoamingAppData),
    ("local_app_data", "Local app data", FOLDERID_LocalAppData),
    ("local_low", "Low-trust app data", FOLDERID_LocalAppDataLow),
    ("program_data", "Shared app data", FOLDERID_ProgramData),
    ("program_files", "Program Files", FOLDERID_ProgramFiles),
    ("program_files_x86", "Program Files (x86)", FOLDERID_ProgramFilesX86),
    ("windows", "Windows", FOLDERID_Windows),
    ("startup", "Startup", FOLDERID_Startup),
    ("start_menu", "Start menu", FOLDERID_Programs),
    ("common_start_menu", "Shared Start menu", FOLDERID_CommonPrograms),
    ("public", "Public", FOLDERID_Public),
    ("onedrive", "OneDrive", FOLDERID_SkyDrive),
];

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let s = OsString::from_wide(p.as_wide());
        CoTaskMemFree(Some(p.0 as _));
        Some(s.into())
    }
}

/// Points Windows at a new place for a folder such as Documents, for this user only.
pub fn set_known_folder(name: &str, to: &Path) -> Result<()> {
    let id = KNOWN.iter().find(|k| k.0 == name).ok_or_else(|| Error::new(Code::Unknown, "Windows has no such folder"))?.2;
    let p = wide(to);
    unsafe { SHSetKnownFolderPath(&id, 0, None, PCWSTR(p.as_ptr())) }.map_err(err)
}

// ---- the PC ----------------------------------------------------------------------------

pub fn total_memory() -> u64 {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.map(|()| m.ullTotalPhys).unwrap_or(4 << 30)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Power {
    pub on_battery: bool,
    pub saver: bool,
}
pub fn power() -> Power {
    let mut p = SYSTEM_POWER_STATUS::default();
    let ok = unsafe { GetSystemPowerStatus(&mut p) }.is_ok();
    Power { on_battery: ok && p.ACLineStatus == 0, saver: ok && p.SystemStatusFlag == 1 }
}

/// Seconds since the person last touched the mouse or keyboard.
pub fn idle_seconds() -> u64 {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { if GetLastInputInfo(&mut i).as_bool() { (GetTickCount().wrapping_sub(i.dwTime) / 1000) as u64 } else { 0 } }
}

/// Seconds that this PC's clock is ahead of UTC.
pub fn ahead_of_utc() -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut t = TIME_ZONE_INFORMATION::default();
    let summer = unsafe { GetTimeZoneInformation(&mut t) } == 2;
    -60 * (t.Bias + if summer { t.DaylightBias } else { t.StandardBias }) as i64
}
/// Windows treats the connection as one with a data limit. Unknown counts as unlimited.
pub fn is_metered() -> bool {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    com();
    let cost = || NetworkInformation::GetInternetConnectionProfile()?.GetConnectionCost()?.NetworkCostType();
    cost().is_ok_and(|c| c == NetworkCostType::Fixed || c == NetworkCostType::Variable)
}

/// Keeps the PC from falling asleep during a run. Undone when dropped.
pub struct Awake(());
impl Awake {
    pub fn new() -> Self {
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Self(())
    }
}
impl Default for Awake {
    fn default() -> Self {
        Self::new()
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// Turns on a right that this process has but does not use by itself.
pub fn enable_privilege(name: &str) -> Result<()> {
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES, &mut t).map_err(|e| Error::new(Code::Unknown, e.message()))?;
        let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let n = wide(name);
        let r = LookupPrivilegeValueW(None, PCWSTR(n.as_ptr()), &mut p.Privileges[0].Luid).and_then(|_| AdjustTokenPrivileges(t, false, Some(&p), 0, None, None));
        // It also says yes when it changed nothing.
        let missing = GetLastError() == ERROR_NOT_ALL_ASSIGNED;
        let _ = CloseHandle(t);
        r.map_err(|e| Error::new(Code::AdminRequired, e.message()))?;
        if missing { Err(Error::new(Code::AdminRequired, "Windows does not give this account the right to read everything")) } else { Ok(()) }
    }
}

/// The text form of the current account's identity.
pub fn my_sid() -> Option<String> {
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).ok()?;
        let mut b = vec![0u64; 64];
        let mut n = 0;
        let r = GetTokenInformation(t, TokenUser, Some(b.as_mut_ptr() as _), 512, &mut n);
        let _ = CloseHandle(t);
        r.ok()?;
        let u = &*(b.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(u.User.Sid, &mut s).ok()?;
        let out = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0 as _)));
        out
    }
}

/// Tells open programs that environment variables changed.
pub fn announce_environment() {
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("Environment").0 as isize), SMTO_ABORTIFHUNG, 2000, None);
    }
}

// ---- secrets kept by Windows -----------------------------------------------------------

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as _ }
}
/// Only this Windows account on this PC can undo it. Never the only copy of anything.
pub fn protect(data: &[u8]) -> Result<Vec<u8>> {
    dpapi(data, true)
}
pub fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
    dpapi(data, false)
}
fn dpapi(data: &[u8], lock: bool) -> Result<Vec<u8>> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let r = if lock {
            CryptProtectData(&blob(data), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&blob(data), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        r.map_err(|_| Error::new(Code::HardwareBound, "Windows could not open this key. It belongs to another account or PC"))?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        Ok(v)
    }
}

/// Puts a secret on the clipboard, out of clipboard history and cloud sync.
pub fn copy_secret(text: &str) -> Result<()> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        let mut open = false;
        for _ in 0..20 {
            open = OpenClipboard(None).is_ok();
            if open {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if !open {
            return Err(Error::new(Code::FileInUse, "another program is using the clipboard. Try again"));
        }
        let put = |format: u32, bytes: &[u8]| -> windows::core::Result<()> {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let p = GlobalLock(h);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p as _, bytes.len());
            let _ = GlobalUnlock(h);
            SetClipboardData(format, Some(HANDLE(h.0))).map(|_| ())
        };
        let r = EmptyClipboard().and_then(|()| {
            for name in ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
                put(RegisterClipboardFormatW(&HSTRING::from(name)), &0u32.to_le_bytes())?;
            }
            put(13, &wide(text).iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<_>>()) // CF_UNICODETEXT
        });
        let _ = CloseClipboard();
        r.map_err(err)
    }
}
/// A number that changes whenever anything is copied.
pub fn clipboard_turn() -> u32 {
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}
pub fn clear_clipboard_if(turn: u32) {
    use windows::Win32::System::DataExchange::*;
    unsafe {
        if GetClipboardSequenceNumber() == turn && OpenClipboard(None).is_ok() {
            let _ = EmptyClipboard();
            let _ = CloseClipboard();
        }
    }
}

/// Tells running programs about fonts that came or went.
pub fn announce_fonts(files: &[PathBuf], here: bool) {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        for f in files {
            let n = HSTRING::from(f.as_os_str());
            if here {
                AddFontResourceExW(&n, FONT_RESOURCE_CHARACTERISTICS(0), None);
            } else {
                let _ = RemoveFontResourceExW(&n, 0, None);
            }
        }
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_FONTCHANGE, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
    }
}

// ---- programs --------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Ran {
    pub code: i32,
    pub out: String,
    pub err: String,
    pub timed_out: bool,
}
impl Ran {
    pub fn ok(&self) -> bool {
        self.code == 0 && !self.timed_out
    }
    pub fn both(&self) -> String {
        format!("{}\n{}", self.out, self.err)
    }
}

/// The variables a program started from the desktop would get now, not the ones Iterum started with.
pub fn fresh_environment() -> Vec<(OsString, OsString)> {
    let mut out = Vec::new();
    unsafe {
        let mut token = HANDLE::default();
        let _ = OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE, &mut token);
        let mut p = std::ptr::null_mut();
        if CreateEnvironmentBlock(&mut p, Some(token), false).is_ok() && !p.is_null() {
            let mut at = p as *const u16;
            while *at != 0 {
                let n = (0..).take_while(|i| *at.add(*i) != 0).count();
                let line = std::slice::from_raw_parts(at, n);
                if let Some(eq) = line.iter().skip(1).position(|c| *c == b'=' as u16) {
                    out.push((OsString::from_wide(&line[..eq + 1]), OsString::from_wide(&line[eq + 2..])));
                }
                at = at.add(n + 1);
            }
            let _ = DestroyEnvironmentBlock(p);
        }
        let _ = CloseHandle(token);
    }
    out
}

/// Holds a program and everything it starts, so nothing is lost track of or left behind.
struct Job(HANDLE);
impl Job {
    fn new(kill: bool) -> Option<Self> {
        unsafe {
            let j = Self(CreateJobObjectW(None, None).ok()?);
            if kill {
                let mut i = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(j.0, JobObjectExtendedLimitInformation, &i as *const _ as _, size_of_val(&i) as u32).ok()?;
            }
            Some(j)
        }
    }
    fn active(&self) -> u32 {
        let mut i = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        unsafe { QueryInformationJobObject(Some(self.0), JobObjectBasicAccountingInformation, &mut i as *mut _ as _, size_of_val(&i) as u32, None) }.map(|()| i.ActiveProcesses).unwrap_or(0)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn text(b: Vec<u8>) -> String {
    // `wsl.exe` and a few others write UTF-16.
    if b.len() > 3 && b[1] == 0 && b[3] == 0 {
        return String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
    }
    String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Runs a program without a window and waits for it. Arguments are passed one by one, never through a shell.
pub fn run<S: AsRef<OsStr>>(exe: impl AsRef<OsStr>, args: &[S], limit: Duration) -> Result<Ran> {
    run_in(exe, args, None, limit)
}
pub fn run_in<S: AsRef<OsStr>>(exe: impl AsRef<OsStr>, args: &[S], dir: Option<&Path>, limit: Duration) -> Result<Ran> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let exe = exe.as_ref();
    let mut c = Command::new(find_program(exe).unwrap_or_else(|| exe.into()));
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
    c.env_clear().envs(fresh_environment());
    if let Some(d) = dir {
        c.current_dir(d);
    }
    let mut p = c.spawn().map_err(|e| Error::from(e).at(exe.to_string_lossy()))?;
    let job = Job::new(true);
    if let Some(j) = &job {
        let _ = unsafe { AssignProcessToJobObject(j.0, HANDLE(p.as_raw_handle())) };
    }
    let (o, e) = (p.stdout.take().expect("piped"), p.stderr.take().expect("piped"));
    let read = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = (&mut r).take(64 << 20).read_to_end(&mut b);
            b
        })
    };
    let (o, e) = (read(Box::new(o)), read(Box::new(e)));
    let start = Instant::now();
    let mut r = Ran::default();
    loop {
        if let Some(s) = p.try_wait()? {
            r.code = s.code().unwrap_or(-1);
            break;
        }
        if start.elapsed() > limit {
            r.timed_out = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    drop(job); // Closes everything it started, which also ends the two readers.
    let _ = p.kill();
    r.out = text(o.join().unwrap_or_default());
    r.err = text(e.join().unwrap_or_default());
    Ok(r)
}

/// Runs a program without a window. Unlike [`run`], what it started keeps running afterwards, which
/// matters for package managers whose installers open the new app.
pub fn run_plain<S: AsRef<OsStr>>(exe: impl AsRef<OsStr>, args: &[S], dir: Option<&Path>, limit: Duration) -> Result<Ran> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};
    let exe = exe.as_ref();
    let mut c = Command::new(find_program(exe).ok_or_else(|| Error::new(Code::NeverSeen, format!("{} is not on this PC", exe.to_string_lossy())))?);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
    c.env_clear().envs(fresh_environment());
    if let Some(d) = dir {
        c.current_dir(d);
    }
    let mut p = c.spawn().map_err(|e| Error::from(e).at(exe.to_string_lossy()))?;
    let read = |mut r: Box<dyn Read + Send>| {
        let all = Arc::new(Mutex::new(Vec::new()));
        let to = all.clone();
        let t = std::thread::spawn(move || {
            let mut b = [0; 8192];
            while let Ok(n @ 1..) = r.read(&mut b) {
                let mut a = to.lock().unwrap();
                if a.len() < 64 << 20 {
                    a.extend_from_slice(&b[..n]);
                }
            }
        });
        (all, t)
    };
    let (o, e) = (read(Box::new(p.stdout.take().expect("piped"))), read(Box::new(p.stderr.take().expect("piped"))));
    let start = Instant::now();
    let mut r = Ran::default();
    loop {
        if let Some(s) = p.try_wait()? {
            r.code = s.code().unwrap_or(-1);
            break;
        }
        if start.elapsed() > limit {
            (r.timed_out, r.code) = (true, -1);
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    // An app that was opened can hold on to the pipes for ever, so only the rest is awaited.
    let end = Instant::now();
    while !(o.1.is_finished() && e.1.is_finished()) && end.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(10));
    }
    (r.out, r.err) = (text(o.0.lock().unwrap().clone()), text(e.0.lock().unwrap().clone()));
    Ok(r)
}

/// Runs an installer in view and waits until it and everything it started has ended, because many
/// installers hand over to another process and exit early. `enough` ends the wait sooner once the
/// first process is gone, for installers that open their app at the end.
pub fn run_tree<S: AsRef<OsStr>>(exe: &Path, args: &[S], limit: Duration, enough: &dyn Fn() -> bool) -> Result<Ran> {
    let mut p = std::process::Command::new(exe).args(args).spawn().map_err(|e| Error::from(e).at(exe.display()))?;
    let job = Job::new(false);
    if let Some(j) = &job {
        let _ = unsafe { AssignProcessToJobObject(j.0, HANDLE(p.as_raw_handle())) };
    }
    let start = Instant::now();
    let mut r = Ran { code: -1, ..Default::default() };
    let mut turn = 0u32;
    loop {
        if let Some(s) = p.try_wait()? {
            r.code = s.code().unwrap_or(-1);
            turn += 1;
            if job.as_ref().is_none_or(|j| j.active() == 0) || (turn.is_multiple_of(20) && enough()) {
                return Ok(r);
            }
        }
        if start.elapsed() > limit {
            r.timed_out = true;
            return Ok(r); // It keeps running: ending an installer halfway does more harm.
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Splits arguments the way Windows programs do.
pub fn split_args(s: &str) -> Vec<String> {
    if s.trim().is_empty() {
        return vec![];
    }
    let line = HSTRING::from(format!("x {}", s.trim()));
    let mut n = 0;
    unsafe {
        let p = CommandLineToArgvW(&line, &mut n);
        if p.is_null() {
            return vec![];
        }
        let v = std::slice::from_raw_parts(p, n as usize).iter().skip(1).filter_map(|a| a.to_string().ok()).collect();
        let _ = LocalFree(Some(HLOCAL(p as _)));
        v
    }
}
pub fn system_folder() -> PathBuf {
    known_folder(&FOLDERID_System).unwrap_or_else(|| r"C:\Windows\System32".into())
}
/// Where Windows keeps an installed Store package, by its family name.
pub fn package_folder(family: &str) -> Option<PathBuf> {
    let pm = windows::Management::Deployment::PackageManager::new().ok()?;
    let v = pm.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family)).ok()?;
    let p = v.into_iter().next()?.InstalledPath().ok()?;
    Some(PathBuf::from(p.to_os_string()))
}

// ---- the channel to the helper ----------------------------------------------------------

/// A new pipe that only this account, Windows and administrators can open.
pub fn pipe_server(name: &str) -> Result<std::fs::File> {
    use std::os::windows::io::FromRawHandle;
    use windows::Win32::System::Pipes::*;
    let sid = my_sid().ok_or_else(|| Error::new(Code::Unknown, "Windows did not say who you are"))?;
    let sddl = HSTRING::from(format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)(A;;GA;;;BA)"));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None).map_err(err)?;
        let a = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let h = CreateNamedPipeW(&HSTRING::from(name), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 1 << 16, 1 << 16, 0, Some(&a));
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        if h.is_invalid() {
            return Err(last().at("the channel to the helper"));
        }
        Ok(std::fs::File::from_raw_handle(h.0))
    }
}
/// Waits until the other side is there.
pub fn pipe_wait(p: &std::fs::File, limit: Duration) -> Result<()> {
    use windows::Win32::System::Pipes::*;
    let h = HANDLE(p.as_raw_handle());
    let start = Instant::now();
    unsafe {
        loop {
            match ConnectNamedPipe(h, None) {
                Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => break,
                Err(e) if e.code() == ERROR_NO_DATA.to_hresult() => return Err(Error::new(Code::AdminRequired, "Iterum’s helper stopped right away")),
                _ if start.elapsed() > limit => return Err(Error::new(Code::AdminRequired, "Iterum’s helper did not answer")),
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        SetNamedPipeHandleState(h, Some(&PIPE_WAIT), None, None).map_err(err)
    }
}
/// The process at the other end.
pub fn pipe_peer(p: &std::fs::File, i_am_server: bool) -> Result<u32> {
    use windows::Win32::System::Pipes::*;
    let (h, mut id) = (HANDLE(p.as_raw_handle()), 0);
    unsafe { if i_am_server { GetNamedPipeClientProcessId(h, &mut id) } else { GetNamedPipeServerProcessId(h, &mut id) } }.map_err(err)?;
    Ok(id)
}
/// Whether a process was started from this very file.
pub fn same_program(process: u32, file: &Path) -> bool {
    let mut b = [0u16; 1024];
    let mut n = b.len() as u32;
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else { return false };
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        let at = PathBuf::from(OsString::from_wide(&b[..n as usize]));
        ok && matches!((at.canonicalize(), file.canonicalize()), (Ok(a), Ok(b)) if a == b)
    }
}

/// Where Windows would find a program, using the current PATH and not the one Iterum started with.
pub fn find_program(name: &OsStr) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return p.is_file().then(|| p.into());
    }
    let env = fresh_environment();
    let get = |k: &str| env.iter().find(|e| e.0.eq_ignore_ascii_case(k)).map(|e| e.1.clone());
    let path = get("PATH").or_else(|| std::env::var_os("PATH"))?;
    find_in(name, &std::env::split_paths(&path).collect::<Vec<_>>(), &get("PATHEXT").unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into()).to_string_lossy()).into_iter().next()
}
/// Every match in the order Windows would try them.
pub fn find_in(name: &OsStr, dirs: &[PathBuf], extensions: &str) -> Vec<PathBuf> {
    let has_ext = Path::new(name).extension().is_some_and(|e| extensions.to_lowercase().split(';').any(|x| x.trim_start_matches('.') == e.to_string_lossy().to_lowercase()));
    let mut out = Vec::new();
    for d in dirs.iter().filter(|d| d.is_absolute()) {
        if has_ext {
            out.push(d.join(name));
        } else {
            for e in extensions.split(';').filter(|e| !e.is_empty()) {
                let mut n = name.to_owned();
                n.push(e.to_lowercase());
                out.push(d.join(n));
            }
        }
    }
    // Store shortcuts have no size but do start; the Python placeholder is filtered by the caller.
    out.retain(|p| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()));
    out
}

/// Opens a page, folder or settings screen the way a double click would.
pub fn open(what: &str) -> Result<()> {
    shell_execute("open", what, None)
}
pub fn show_in_folder(p: &Path) -> Result<()> {
    shell_execute("open", "explorer.exe", Some(&format!("/select,\"{}\"", p.display())))
}
fn shell_execute(verb: &str, what: &str, args: Option<&str>) -> Result<()> {
    com();
    let a = args.map(HSTRING::from);
    let r = unsafe { ShellExecuteW(None, &HSTRING::from(verb), &HSTRING::from(what), a.as_ref().map(|a| PCWSTR(a.as_ptr())).unwrap_or(PCWSTR::null()), None, SW_SHOWNORMAL) };
    if r.0 as isize > 32 { Ok(()) } else { Err(last().at(what)) }
}

/// A program that runs as administrator.
pub struct Elevated(HANDLE);
impl Drop for Elevated {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
/// Starts a program as administrator after Windows asked the person.
pub fn start_as_admin(exe: &Path, args: &str) -> Result<Elevated> {
    com();
    let (v, f, a) = (HSTRING::from("runas"), HSTRING::from(exe.as_os_str()), HSTRING::from(args));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(v.as_ptr()),
        lpFile: PCWSTR(f.as_ptr()),
        lpParameters: PCWSTR(a.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut i) }.map_err(|e| if e.code().0 as u32 & 0xFFFF == ERROR_CANCELLED.0 { Error::new(Code::AdminRequired, "the Windows approval was declined") } else { err(e) })?;
    Ok(Elevated(i.hProcess))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ExeInfo {
    pub product: String,
    pub company: String,
    pub description: String,
    pub version: String,
    /// `x64`, `x86`, `arm64` or empty.
    pub arch: String,
}

pub fn exe_info(p: &Path) -> ExeInfo {
    let mut out = ExeInfo { arch: arch_of(p).unwrap_or_default(), ..Default::default() };
    let n = wide(p);
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(n.as_ptr()), None);
        if size == 0 {
            return out;
        }
        let mut b = vec![0u8; size as usize];
        if GetFileVersionInfoW(PCWSTR(n.as_ptr()), None, size, b.as_mut_ptr() as _).is_err() {
            return out;
        }
        let query = |k: &str| -> Option<(*const u8, u32)> {
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            VerQueryValueW(b.as_ptr() as _, &HSTRING::from(k), &mut p, &mut n).as_bool().then_some((p as *const u8, n)).filter(|x| !x.0.is_null() && x.1 > 0)
        };
        let lang = query(r"\VarFileInfo\Translation").map(|(p, _)| {
            let l = std::slice::from_raw_parts(p as *const u16, 2);
            format!("{:04x}{:04x}", l[0], l[1])
        });
        for l in lang.into_iter().chain(["040904b0".into(), "040904e4".into()]) {
            let get = |k: &str| query(&format!(r"\StringFileInfo\{l}\{k}")).map(|(p, n)| from_wide(std::slice::from_raw_parts(p as *const u16, n as usize)).trim().to_string()).unwrap_or_default();
            out.product = get("ProductName");
            out.company = get("CompanyName");
            out.description = get("FileDescription");
            out.version = get("ProductVersion");
            if !(out.product.is_empty() && out.description.is_empty()) {
                break;
            }
        }
        if out.version.is_empty()
            && let Some((p, _)) = query(r"\")
        {
            let f = &*(p as *const VS_FIXEDFILEINFO);
            out.version = format!("{}.{}.{}", f.dwFileVersionMS >> 16, f.dwFileVersionMS & 0xFFFF, f.dwFileVersionLS >> 16);
        }
    }
    out
}

fn arch_of(p: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = [0u8; 64];
    f.read_exact(&mut h).ok()?;
    if &h[..2] != b"MZ" {
        return None;
    }
    f.seek(SeekFrom::Start(u32::from_le_bytes(h[60..64].try_into().ok()?) as u64)).ok()?;
    let mut s = [0u8; 6];
    f.read_exact(&mut s).ok()?;
    (&s[..4] == b"PE\0\0").then(|| match u16::from_le_bytes([s[4], s[5]]) {
        0x8664 => "x64",
        0x14c => "x86",
        0xAA64 => "arm64",
        _ => "",
    }.into())
}

/// Who signed a program, when Windows trusts the signature. `Ok(None)` means it is not signed.
pub fn signer(p: &Path) -> Result<Option<String>> {
    let n = wide(p);
    unsafe {
        let mut file = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(n.as_ptr()), ..Default::default() };
        let mut d = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
            dwStateAction: WTD_STATEACTION_VERIFY,
            ..Default::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let status = WinVerifyTrust(HWND(INVALID_HANDLE_VALUE.0), &mut action, &mut d as *mut _ as _);
        let mut name = None;
        if status == 0 {
            let prov = WTHelperProvDataFromStateData(d.hWVTStateData);
            let sgnr = if prov.is_null() { std::ptr::null_mut() } else { WTHelperGetProvSignerFromChain(prov, 0, false, 0) };
            let cert = if sgnr.is_null() { std::ptr::null_mut() } else { WTHelperGetProvCertFromChain(sgnr, 0) };
            if !cert.is_null() {
                let mut b = [0u16; 256];
                CertGetNameStringW((*cert).pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut b));
                name = Some(from_wide(&b));
            }
        }
        d.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND(INVALID_HANDLE_VALUE.0), &mut action, &mut d as *mut _ as _);
        match status as u32 {
            0 => Ok(Some(name.unwrap_or_else(|| "a trusted publisher".into()))),
            0x800B_0100 | 0x800B_0003 | 0x800B_0001 => Ok(None), // no signature, or a type that cannot carry one
            _ => Err(Error::new(Code::SourceUntrusted, "its signature is broken or not trusted by Windows")),
        }
    }
}

/// Whether virtual machines can run: switched on in the PC's setup, or already in use by Windows.
pub fn virtualization() -> bool {
    // While Hyper-V runs, Windows itself is a guest and no longer sees the switch. The processor
    // then says that a hypervisor is there (CPUID leaf 1, ECX bit 31).
    #[cfg(target_arch = "x86_64")]
    let guest = std::arch::x86_64::__cpuid(1).ecx & (1 << 31) != 0;
    #[cfg(not(target_arch = "x86_64"))]
    let guest = false;
    guest || unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED).as_bool() }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shortcut {
    pub target: String,
    pub arguments: String,
    pub folder: String,
}
pub fn read_shortcut(p: &Path) -> Option<Shortcut> {
    com();
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let f: IPersistFile = windows::core::Interface::cast(&l).ok()?;
        f.Load(&HSTRING::from(p.as_os_str()), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        let mut s = Shortcut::default();
        l.GetPath(&mut b, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
        s.target = from_wide(&b);
        b.fill(0);
        let _ = l.GetArguments(&mut b);
        s.arguments = from_wide(&b);
        b.fill(0);
        let _ = l.GetWorkingDirectory(&mut b);
        s.folder = from_wide(&b);
        Some(s)
    }
}

/// Names of running programs, lower case, such as `chrome.exe`.
pub fn running() -> Vec<String> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut out = Vec::new();
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(h, &mut e).is_ok();
        while more {
            out.push(from_wide(&e.szExeFile).to_lowercase());
            more = Process32NextW(h, &mut e).is_ok();
        }
        let _ = CloseHandle(h);
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbatim_paths() {
        assert_eq!(verbatim(Path::new("C:/a/b.")), Path::new(r"\\?\C:\a\b."));
        assert_eq!(verbatim(Path::new(r"\\nas\share\x")), Path::new(r"\\?\UNC\nas\share\x"));
        assert_eq!(verbatim(Path::new(r"\\?\C:\x")), Path::new(r"\\?\C:\x"));
    }

    #[test]
    fn times_streams_and_attributes_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.txt");
        std::fs::write(&p, "x").unwrap();
        std::fs::write(d.path().join("a.txt:note"), "hello").unwrap();
        assert_eq!(streams(&p), [("note".to_string(), 5)]);
        set_times(&p, filetime(1_000_000_000), filetime(1_100_000_000)).unwrap();
        use std::os::windows::fs::MetadataExt;
        let m = std::fs::metadata(&p).unwrap();
        assert_eq!((unix(m.creation_time()), unix(m.last_write_time())), (1_000_000_000, 1_100_000_000));
        set_attributes(&p, HIDDEN).unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().file_attributes() & HIDDEN, HIDDEN);
        assert_eq!(facts(&open_shared(&p).unwrap()).unwrap().links, 1);
        assert!(own_security(&p).is_none(), "nothing was set on this file itself");
    }

    #[test]
    fn permissions_set_on_a_file_are_noticed_and_put_back() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::write(&a, "").unwrap();
        std::fs::write(&b, "").unwrap();
        let s = format!("D:P(A;;FA;;;{})", my_sid().unwrap());
        set_security(&a, &s).unwrap();
        let read = own_security(&a).unwrap();
        assert!(read.starts_with("D:P"));
        set_security(&b, &read).unwrap();
        assert_eq!(own_security(&b).unwrap(), read);
    }

    #[test]
    fn this_pc_has_a_windows_drive() {
        let v = volumes();
        let w = v.iter().find(|v| v.is_windows).unwrap();
        assert!(w.total > 0 && !w.file_system.is_empty() && !w.disks.is_empty(), "{w:?}");
        assert!(w.identity().starts_with("vol:"));
        assert!(known_folder(&FOLDERID_Documents).is_some());
        assert!(total_memory() > 1 << 30);
    }

    #[test]
    fn programs_run_without_a_shell_and_stop_in_time() {
        let r = run("cmd.exe", &["/c", "echo hi& exit 3"], Duration::from_secs(20)).unwrap();
        assert_eq!((r.code, r.out.trim()), (3, "hi"));
        let t = Instant::now();
        assert!(run("cmd.exe", &["/c", "ping -n 30 127.0.0.1 >nul"], Duration::from_millis(400)).unwrap().timed_out);
        assert!(t.elapsed() < Duration::from_secs(5), "everything it started ended too");
        assert_eq!(run("no-such-program-here", &[""; 0], Duration::from_secs(1)).unwrap_err().code, Code::NeverSeen);
    }

    #[test]
    fn windows_programs_are_signed_and_ours_are_not() {
        let e = std::env::var("SystemRoot").unwrap() + r"\explorer.exe";
        assert!(exe_info(Path::new(&e)).company.contains("Microsoft"));
        assert!(!exe_info(Path::new(&e)).arch.is_empty());
        assert_eq!(signer(&std::env::current_exe().unwrap()).unwrap(), None);
    }

    #[test]
    fn windows_can_keep_a_key() {
        let p = protect(b"key").unwrap();
        assert!(!p.windows(3).any(|w| w == b"key"));
        assert_eq!(unprotect(&p).unwrap(), b"key");
        assert!(unprotect(b"junk").is_err());
    }
}
