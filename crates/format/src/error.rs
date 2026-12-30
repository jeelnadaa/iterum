use serde::{Deserialize, Serialize};
use std::fmt;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why something could not finish. The names are stable: they are written into
/// journals and reports, and the interface translates them. See SPEC Appendix A.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Code {
    AuthRequired, AdminRequired, PolicyBlocked, HardwareBound, AppBound, SessionNotPortable,
    ExportUnavailable, FormatUnsupported, VersionUnavailable, SourceUntrusted, LicenseRequired,
    IncompatibleHardware, HardwareChanged, HardwareFeatureOff, DeviceProblem, VerifyFailed,
    WaitingOnItem, RepeatedFailure, IncompatibleWindows, DependencyFailed, DestinationAmbiguous,
    DestinationUnsupported, InsufficientSpace, FileInUse, AccessDenied, NetworkUnavailable,
    SecurityBlocked, RebootRequired, UninstallerMissing, UninstallerFailed, SharedComponent,
    PreexistingItem, ModifiedSince, IrreversibleChange, DeviceEncrypted, OriginUnknown,
    SourceRemoved, ToolUnrecognised, VolumeLocked, OtherUserData, ExcludedByUser, NeverSeen,
    DataCorrupt, UpdateUnverified, UpdateFailed, Unknown,
}

impl Code {
    /// Trying again unchanged has a fair chance of working.
    pub fn is_temporary(self) -> bool {
        matches!(self, Self::FileInUse | Self::NetworkUnavailable | Self::VolumeLocked)
    }
    /// The whole run has to stop, because every later item would hit the same wall.
    pub fn stops_everything(self) -> bool {
        matches!(self, Self::InsufficientSpace | Self::VolumeLocked)
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = serde_json::to_string(self).map_err(|_| fmt::Error)?;
        f.write_str(s.trim_matches('"'))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Error {
    pub code: Code,
    pub message: String,
}

impl Error {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
    pub fn corrupt(message: impl Into<String>) -> Self {
        Self::new(Code::DataCorrupt, message)
    }
    /// Says what was being worked on, without losing the reason.
    pub fn at(mut self, what: impl fmt::Display) -> Self {
        self.message = format!("{what}: {}", self.message);
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}
impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        // Windows error numbers say more than the portable kinds do.
        if let Some(n @ 358..=404) = e.raw_os_error().filter(|_| cfg!(windows)) {
            return Self::new(Code::NetworkUnavailable, format!("it is only online, and its cloud service did not hand it over. Start that program, sign in and try again (error {n})"));
        }
        let code = match (e.raw_os_error(), e.kind()) {
            (Some(32 | 33), _) => Code::FileInUse,           // sharing or lock violation
            (Some(39 | 112), _) | (_, K::StorageFull) => Code::InsufficientSpace,
            (Some(6000..=6023), _) => Code::DeviceEncrypted, // EFS
            (Some(21 | 1167 | -2_144_272_384), _) => Code::VolumeLocked, // last one: BitLocker
            (Some(53 | 59 | 64 | 67 | 121 | 1231), _) => Code::NetworkUnavailable,
            (Some(225 | 226), _) => Code::SecurityBlocked,   // blocked by antivirus
            (Some(23 | 1392), _) => Code::DataCorrupt,       // bad sector, damaged folder
            (Some(740), _) => Code::AdminRequired,
            (_, K::PermissionDenied) => Code::AccessDenied,
            (_, K::NotFound) => Code::NeverSeen,
            (_, K::UnexpectedEof | K::InvalidData) => Code::DataCorrupt,
            (_, K::ConnectionRefused | K::ConnectionReset | K::TimedOut | K::HostUnreachable) => Code::NetworkUnavailable,
            _ => Code::Unknown,
        };
        Self::new(code, e.to_string())
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::corrupt(format!("a record could not be read: {e}"))
    }
}
