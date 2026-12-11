use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowsOptimizationSnapshot {
    pub auto_logon: AutoLogonSnapshot,
    pub firmware_restart: FirmwareRestartSnapshot,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FirmwareType {
    Uefi,
    LegacyBios,
    Unknown,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirmwareRestartSnapshot {
    pub firmware_type: FirmwareType,
    pub available: bool,
    pub blocked_reason: Option<String>,
    pub active: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FirmwareRestartResult {
    Scheduled,
    Cancelled,
    NeedsAdmin,
    Unsupported,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirmwareRestartOutcome {
    pub result: FirmwareRestartResult,
    pub note: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoLogonStatus {
    Enabled,
    Disabled,
    Conflict,
    Unavailable,
    Working,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoLogonAccountType {
    Local,
    Microsoft,
    Domain,
    Entra,
    Unknown,
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoLogonOperation {
    Enable,
    Disable,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoLogonPasswordCheck {
    #[default]
    Now,
    // Kept to reject deferred verification requests from older versions.
    AtStartup,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoLogonSnapshot {
    pub status: AutoLogonStatus,
    pub display_name: String,
    pub account_name: String,
    pub account_type: AutoLogonAccountType,
    pub hello_only: Option<bool>,
    pub configured_user: Option<String>,
    pub blocked_reason: Option<String>,
    pub owned_by_app: bool,
    pub active_operation: Option<AutoLogonOperation>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoLogonSetResult {
    Enabled,
    Disabled,
    Cancelled,
    NeedsAdmin,
    Conflict,
    Unsupported,
    Failed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[repr(u8)]
#[serde(rename_all = "camelCase")]
pub enum AutoLogonStage {
    InspectAccount,
    PrepareRequest,
    AdministratorApproval,
    AdministratorApproved,
    HelperLock,
    ReadRequest,
    VerifyCaller,
    CheckConfiguration,
    PasswordDialog,
    VerifyPassword,
    VerifyAccount,
    RecheckConfiguration,
    OpenSignInSettings,
    SaveConfiguration,
}
impl AutoLogonStage {
    pub(super) fn from_exit_code(value: u8) -> Option<Self> {
        [
            Self::InspectAccount,
            Self::PrepareRequest,
            Self::AdministratorApproval,
            Self::AdministratorApproved,
            Self::HelperLock,
            Self::ReadRequest,
            Self::VerifyCaller,
            Self::CheckConfiguration,
            Self::PasswordDialog,
            Self::VerifyPassword,
            Self::VerifyAccount,
            Self::RecheckConfiguration,
            Self::OpenSignInSettings,
            Self::SaveConfiguration,
        ]
        .get(usize::from(value))
        .copied()
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoLogonCheckpoint {
    pub stage: AutoLogonStage,
    pub elapsed_ms: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoLogonDiagnostics {
    pub account_type: Option<AutoLogonAccountType>,
    pub initial_status: Option<AutoLogonStatus>,
    pub credential_format: Option<&'static str>,
    pub password_check: Option<AutoLogonPasswordCheck>,
    pub hello_only: Option<bool>,
    pub checkpoints: Vec<AutoLogonCheckpoint>,
    pub helper_exit_code: Option<u32>,
    pub win32_error: Option<u32>,
    pub elapsed_ms: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoLogonOutcome {
    pub result: AutoLogonSetResult,
    pub note: String,
    pub diagnostics: AutoLogonDiagnostics,
}
