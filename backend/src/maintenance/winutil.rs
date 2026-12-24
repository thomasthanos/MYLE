//! Chris Titus Tech's WinUtil: what `irm https://christitus.com/win | iex` runs, without its
//! console. That address leads to the latest GitHub release, so MYLE takes the script from there,
//! checks it against the SHA-256 GitHub publishes and runs that file, never text off the network.
use std::path::Path;
use tauri::AppHandle;
use crate::apps::custom::{InstallerGuard, lock_checked};
use crate::apps::resolver::{Resolver, resolve};
use crate::console::Line;
use crate::download;
const REPO: &str = "ChrisTitusTech/winutil";
const ASSET: &str = r"^winutil\.ps1$";
const USER_AGENT: &str = "MakeYourLifeEasier-Apps";
/// Downloads the latest script to `dest`, telling the console how far it is. The file cannot be
/// changed or replaced while the returned guard is held.
pub async fn fetch(
    app: &AppHandle,
    dest: &Path,
    on_line: &mut (dyn FnMut(Line) + Send),
    is_cancelled: impl Fn() -> bool,
) -> Result<InstallerGuard, String> {
    let mut say = |text: String, replace: bool| on_line(Line { text, replace });
    say("Looking for the latest WinUtil release…".into(), false);
    let release = resolve(app, "maintenance-winutil", &Resolver::Github { repo: REPO.into(), asset: ASSET.into() }).await?;
    let sha256 = release
        .digest
        .as_deref()
        .and_then(download::parse_sha256_digest)
        .ok_or("GitHub gives no SHA-256 for this WinUtil release, so it was not run.")?;
    let name = format!("WinUtil {}", release.version.as_deref().unwrap_or("(latest)"));
    say(format!("Downloading {name}: 0%"), false);
    let client = download::http_client(USER_AGENT)?;
    download::download_to(
        &client,
        &release.url,
        dest,
        release.size,
        |done, total| {
            if let Some(percent) = percent(done, total) {
                say(format!("Downloading {name}: {percent}%"), true);
            }
        },
        is_cancelled,
    )
    .await?;
    let guard = lock_checked(dest, &sha256).await?;
    say(format!("{name} matches the SHA-256 on GitHub. Waiting for administrator approval…"), false);
    Ok(guard)
}
fn percent(done: u64, total: Option<u64>) -> Option<u64> {
    total.filter(|&total| total > 0).map(|total| (done.min(total) * 100) / total)
}
/// PowerShell's arguments for the script. With a preset WinUtil builds no window of its own.
pub fn arguments(script: &Path, preset: Option<&str>) -> String {
    let mut arguments = format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", script.display());
    if let Some(preset) = preset {
        arguments.push_str(" -Preset ");
        arguments.push_str(preset);
    }
    arguments
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_preset_is_the_only_thing_added_to_the_script() {
        let script = Path::new(r"C:\Temp\my run\winutil.ps1");
        assert_eq!(arguments(script, None), r#"-NoProfile -ExecutionPolicy Bypass -File "C:\Temp\my run\winutil.ps1""#);
        assert!(arguments(script, Some("Minimal")).ends_with(r#"winutil.ps1" -Preset Minimal"#));
    }
    #[test]
    fn the_download_never_reports_more_than_all_of_it() {
        assert_eq!(percent(50, Some(200)), Some(25));
        assert_eq!(percent(300, Some(200)), Some(100));
        assert_eq!(percent(1, Some(0)), None);
        assert_eq!(percent(1, None), None);
    }
}
