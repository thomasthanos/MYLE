use serde::Serialize;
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
