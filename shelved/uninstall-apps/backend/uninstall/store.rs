use super::inventory::{DisplayDetails, Identity, Record, installation_day};
use crate::apps::process;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const PACKAGES: &str = r"
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$presentation = $env:MYLE_UNINSTALL_PRESENTATION -eq '1'
$startApps = @{}
$packagesByName = @{}
$storeRoots = @()
if ($presentation) {
    try { $storeRoots = @(Get-AppxVolume | Where-Object { -not $_.IsOffline } | ForEach-Object PackageStorePath) } catch {}
    try {
        foreach ($app in (Get-StartApps | Sort-Object AppID)) {
            $family, $appId = $app.AppID -split '!', 2
            if ($family -and $appId -and $app.Name -and -not $startApps.ContainsKey($family)) {
                $startApps[$family] = $app
            }
        }
    } catch {}
    try {
        $manager = [Windows.Management.Deployment.PackageManager, Windows.Management.Deployment, ContentType=WindowsRuntime]::new()
        foreach ($package in $manager.FindPackagesForUser('')) {
            if (-not $package.IsFramework -and -not $package.IsResourcePackage -and -not $package.IsBundle) {
                $packagesByName[$package.Id.FullName] = $package
            }
        }
    } catch {
        # Start still supplies the localized application name.
    }
}
$packages = @(Get-AppxPackage -PackageTypeFilter Main | Where-Object {
    -not $_.IsFramework -and -not $_.IsResourcePackage -and -not $_.IsBundle
} | ForEach-Object {
    $app = $startApps[$_.PackageFamilyName]
    $metadata = $packagesByName[$_.PackageFullName]
    $publisherName = $null
    $installedOn = $null
    $storePackageRedirect = $false
    # A real $null: an empty `$(if …)` is no value at all, which PowerShell 5.1
    # writes as {} and the package list then fails to read.
    $installLocation = $null
    if ($presentation) { $installLocation = $_.InstallLocation }
    if ($presentation -and $_.SignatureKind -eq 'Store' -and -not $_.IsDevelopmentMode -and $_.InstallLocation) {
        $parent = [IO.Path]::GetDirectoryName($_.InstallLocation)
        $storePackageRedirect = $parent -and $storeRoots -contains $parent
    }
    # A package with external content gives a desktop app its identity (VS Code's
    # context menu, OneDrive Photos): name its programs so MYLE can tie it to that app.
    $externalContent = $false
    $executables = @()
    if ($presentation -and $_.InstallLocation) {
        try {
            $text = [IO.File]::ReadAllText((Join-Path $_.InstallLocation 'AppxManifest.xml'))
            if ($text -match '<(\w+:)?AllowExternalContent>\s*true\s*</') {
                $externalContent = $true
                $executables = @([regex]::Matches($text, '<Application\s[^>]*?\bExecutable=\x22([^\x22]+)\x22') | ForEach-Object { $_.Groups[1].Value })
            }
        } catch {}
    }
    if ($metadata) {
        try { $publisherName = $metadata.PublisherDisplayName } catch {}
        try {
            $installedOn = $metadata.InstalledDate.ToLocalTime().ToString('yyyy-MM-dd', [Globalization.CultureInfo]::InvariantCulture)
        } catch {}
    }
    [pscustomobject]@{ fullName=$_.PackageFullName; name=$_.Name; publisher=$_.Publisher;
        displayName=$app.Name; appId=$app.AppID; publisherName=$publisherName; installedOn=$installedOn;
        installLocation=$installLocation;
        storePackageRedirect=$storePackageRedirect; externalContent=$externalContent; executables=$executables;
        version=$_.Version.ToString(); protected=($_.IsFramework -or $_.IsResourcePackage -or
        $_.IsBundle -or $_.NonRemovable -ne $false -or $_.SignatureKind -eq 'System' -or
        $_.IsPartiallyStaged -or $_.Status.ToString() -ne 'Ok') }
})
ConvertTo-Json -InputObject $packages -Compress
";

const REMOVE: &str = r"
$ErrorActionPreference = 'Stop'
$selected = @(Get-AppxPackage -PackageTypeFilter Main | Where-Object {
    $_.PackageFullName -ceq $env:MYLE_UNINSTALL_PACKAGE
})
if ($selected.Count -ne 1) { throw 'The selected package is no longer installed.' }
$p = $selected[0]
if ($p.IsFramework -or $p.IsResourcePackage -or $p.IsBundle -or $p.NonRemovable -ne $false -or
    $p.SignatureKind -eq 'System' -or $p.IsPartiallyStaged -or $p.Status.ToString() -ne 'Ok') {
    throw 'Windows protects this package.'
}
Remove-AppxPackage -Package $p.PackageFullName
";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Package {
    full_name: String,
    name: String,
    publisher: String,
    version: String,
    protected: bool,
    display_name: Option<String>,
    app_id: Option<String>,
    publisher_name: Option<String>,
    installed_on: Option<String>,
    install_location: Option<String>,
    #[serde(default)]
    store_package_redirect: bool,
    #[serde(default)]
    external_content: bool,
    #[serde(default)]
    executables: Vec<String>,
}

impl Package {
    fn record(self, presentation: bool) -> Record {
        let name = self.display_name.filter(|s| !s.trim().is_empty());
        let component = presentation && self.protected && name.is_none();
        let publisher = self
            .publisher_name
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                let d = self.publisher.split(", ");
                let person = d.clone().find_map(|part| part.strip_prefix("CN="));
                let organization = d.clone().find_map(|part| part.strip_prefix("O="));
                organization
                    .or(person)
                    .filter(|name| uuid::Uuid::parse_str(name).is_err())
                    .map(str::to_owned)
            });
        Record {
            identity: Identity::Store {
                package: self.full_name,
            },
            name: self.name,
            publisher: self.publisher,
            version: self.version,
            location: None,
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: self.protected,
            display: DisplayDetails {
                name,
                publisher: Some(publisher.unwrap_or_default()),
                component,
                icon: self.app_id.and_then(super::icons::Source::package),
                installed_on: self.installed_on.as_deref().and_then(installation_day),
                package_folder: self
                    .install_location
                    .as_deref()
                    .and_then(|path| super::inventory::local_path(Path::new(path))),
                store_package_redirect: self.store_package_redirect,
                external_executables: if self.external_content { self.executables } else { Vec::new() },
                ..DisplayDetails::default()
            },
        }
    }
}

pub(super) fn measurement_folder(record: &Record) -> Option<PathBuf> {
    use super::inventory::plain_path;

    let path = record.display.package_folder.as_ref()?;
    if plain_path(path).is_ok_and(|folder| folder.is_dir()) {
        return Some(path.clone());
    }
    let Identity::Store { package } = &record.identity else {
        return None;
    };
    // Gaming Services can redirect a registered Store package to its content
    // folder. Resolve only the package entry itself, for read-only sizing.
    if !record.display.store_package_redirect || path.file_name()?.to_str()? != package {
        return None;
    }
    // WindowsApps may allow traversal while denying a canonicalization handle on the root.
    super::inventory::unlinked_local_path(path.parent()?).ok()?;
    let target = fs::read_link(path).ok()?;
    let target = target.to_str()?;
    let target = Path::new(target.strip_prefix(r"\\?\").unwrap_or(target));
    plain_path(&target.join("AppxManifest.xml"))
        .ok()?
        .is_file()
        .then(|| target.to_owned())
}

fn command(script: &str) -> tokio::process::Command {
    let mut child = process::hidden(process::powershell());
    child.args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-EncodedCommand",
        &process::encode_command(script),
    ]);
    child
}

/// The per-user package repository: every package installed for this user,
/// by full name. Reading it takes milliseconds, where listing packages takes
/// PowerShell a second or more.
const REPOSITORY: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

/// Whether any version of the package `full_name` names (its name and
/// publisher) is installed for this user now.
pub fn registered_family(full_name: &str) -> Result<bool, String> {
    let parts: Vec<&str> = full_name.split('_').collect();
    let (Some(name), Some(publisher)) = (parts.first(), parts.last()) else {
        return Err("This is not a package name.".into());
    };
    if parts.len() < 5 {
        return Err("This is not a package name.".into());
    }
    let repository = match winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey_with_flags(REPOSITORY, winreg::enums::KEY_READ) {
        Ok(key) => key,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("Windows' package list could not be read: {error}")),
    };
    let (prefix, suffix) = (format!("{name}_").to_lowercase(), format!("_{publisher}").to_lowercase());
    Ok(crate::uninstall::readable_keys(&repository).any(|key| {
        let key = key.to_lowercase();
        key.starts_with(&prefix) && key.ends_with(&suffix) && key.matches('_').count() == parts.len() - 1
    }))
}

pub async fn list() -> Result<Vec<Record>, String> {
    packages(false).await
}

pub async fn installed() -> Result<Vec<Record>, String> {
    packages(true).await
}

async fn packages(presentation: bool) -> Result<Vec<Record>, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(22),
        command(PACKAGES)
            .env(
                "MYLE_UNINSTALL_PRESENTATION",
                if presentation { "1" } else { "0" },
            )
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "Store packages did not respond in time.")?
    .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("Windows could not list Store packages.".into());
    }
    let packages: Vec<Package> = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Windows returned an unreadable Store package list.")?;
    Ok(packages
        .into_iter()
        .map(|p| p.record(presentation))
        .collect())
}

pub async fn remove(package: &str) -> Result<i32, String> {
    let out = command(REMOVE)
        .env("MYLE_UNINSTALL_PACKAGE", package)
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(0)
    } else {
        let message = String::from_utf8_lossy(&out.stderr);
        let detail: String = message
            .lines()
            .find(|s| !s.trim().is_empty())
            .unwrap_or("Windows could not remove the selected package.")
            .chars()
            .take(300)
            .collect();
        Err(detail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn store_filters_system_and_dependency_packages_on_both_paths() {
        for script in [PACKAGES, REMOVE] {
            for flag in [
                "IsFramework",
                "IsResourcePackage",
                "NonRemovable",
                "IsBundle",
                "SignatureKind",
            ] {
                assert!(script.contains(flag));
            }
        }
        assert!(PACKAGES.contains("Get-AppxPackage -PackageTypeFilter Main | Where-Object"));
        assert!(PACKAGES.contains("$startApps[$_.PackageFamilyName]"));
        assert!(REMOVE.contains("PackageFullName -ceq"));
        assert!(!REMOVE.contains("AllUsers"));
    }

    #[test]
    fn windows_label_does_not_replace_the_package_identity() {
        let payload = r#"{
            "fullName": "Example.Message_2.0.0.0_x64__example",
            "name": "Example.Message",
            "publisher": "CN=37687d14-393f-4f83-b8ab-995cb1b67548",
            "version": "2.0.0.0", "protected": false,
            "displayName": "Messages", "appId": "Example.Message_example!App",
            "publisherName": "Example Inc.", "installedOn": "2026-11-21"
        }"#;
        let package: Package = serde_json::from_str(payload).unwrap();
        let record = package.record(true);
        let row = record.summary();
        assert_eq!(row.name, "Messages");
        assert_eq!(row.publisher, "Example Inc.");
        assert!(!row.component);
        assert!(row.has_icon);
        assert_eq!(row.installed_on.as_deref(), Some("2026-11-21"));
        assert_eq!(row.registration, "Example.Message_2.0.0.0_x64__example");

        let mut no_start_entry: Package = serde_json::from_str(payload).unwrap();
        no_start_entry.display_name = None;
        no_start_entry.app_id = None;
        let no_start_entry = no_start_entry.record(true);
        assert!(record.same_registration(&no_start_entry));
        let row = super::super::row(&no_start_entry);
        assert_eq!(row.name, "Example.Message");
        assert!(!row.component);
        assert!(row.can_uninstall);

        let mut protected_package: Package = serde_json::from_str(payload).unwrap();
        protected_package.display_name = None;
        protected_package.app_id = None;
        protected_package.protected = true;
        let row = super::super::row(&protected_package.record(true));
        assert!(row.component);
        assert!(!row.can_uninstall);
    }

    /// The listing the uninstall and leftover checks use (no presentation):
    /// it once wrote an empty install location as `{}` and never parsed.
    #[tokio::test]
    async fn the_verification_listing_of_store_packages_parses() {
        let packages = list().await.expect("the package list parses");
        assert!(packages.iter().all(|record| record.display.package_folder.is_none()));
    }

    #[tokio::test]
    #[ignore = "reads installed apps on the current Windows profile"]
    async fn windows_store_rows_have_one_main_package_and_local_icons() {
        let records = installed().await.unwrap();
        let start_apps: Vec<_> = records
            .iter()
            .filter(|record| record.display.icon.is_some())
            .collect();
        assert!(!start_apps.is_empty());
        assert!(start_apps.iter().all(|row| row.display.name.is_some()));
        let known = start_apps
            .iter()
            .find(|record| record.name == "Microsoft.WindowsCalculator");
        let candidate = known.copied().unwrap_or(start_apps[0]);
        assert!(
            candidate
                .display
                .icon
                .as_ref()
                .and_then(|icon| icon.read())
                .is_some_and(|url| url.starts_with("data:image/png;base64,iVBOR"))
        );
    }
}
