//! The cache folders of known programs, from `cache-rules.json`.
//!
//! The file is part of MYLE: nothing is downloaded, and a rule can only name
//! folders, never a command. Each rule is checked before it is used
//! (`folder_of`): its root is inside the user's own application data, and the
//! folder it empties is itself called a cache. Cookies, sign-ins, history and
//! settings sit beside those folders, so no rule can reach them.
use super::targets::{Category, Kind, Target};
use serde::Deserialize;
use std::collections::HashMap;

const RULES: &str = include_str!("cache-rules.json");
const SCHEMA: u32 = 1;
/// Where a rule's root may start. Shared and system folders are not among them.
const ROOTS: &[&str] = &["%LOCALAPPDATA%", "%APPDATA%", r"%USERPROFILE%\AppData\LocalLow", r"%USERPROFILE%\.cargo"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    schema: u32,
    groups: Vec<Group>,
    /// Folder lists that many programs share.
    layouts: HashMap<String, Vec<String>>,
    rules: Vec<Rule>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Group {
    id: String,
    title: String,
    description: String,
    icon: String,
    /// Costs a slower start or a download: never ticked by itself.
    #[serde(default)]
    opt_in: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    program: String,
    group: String,
    /// While one of these runs, its cache is left alone.
    #[serde(default)]
    running: Vec<String>,
    root: String,
    #[serde(default)]
    layout: Option<String>,
    #[serde(default)]
    folders: Vec<String>,
}

/// The categories the rules make. The text is kept for as long as MYLE runs.
pub(super) fn categories() -> Vec<Category> {
    parse(RULES).unwrap_or_else(|error| {
        eprintln!("MYLE's cache rules were not used: {error}");
        Vec::new()
    })
}

fn parse(text: &str) -> Result<Vec<Category>, String> {
    let file: File = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if file.schema != SCHEMA {
        return Err(format!("unknown schema {}", file.schema));
    }
    if let Some(rule) = file.rules.iter().find(|rule| !file.groups.iter().any(|group| group.id == rule.group)) {
        return Err(format!("{} names an unknown group", rule.program));
    }
    file.groups
        .into_iter()
        .map(|group| {
            let mut targets = Vec::new();
            for rule in file.rules.iter().filter(|rule| rule.group == group.id) {
                let shared = match &rule.layout {
                    Some(layout) => file.layouts.get(layout).ok_or_else(|| format!("{} names an unknown layout", rule.program))?.as_slice(),
                    None => &[],
                };
                let running: &'static [&'static str] = rule.running.iter().map(|name| keep(name)).collect::<Vec<_>>().leak();
                for folder in shared.iter().chain(&rule.folders) {
                    targets.push(Target {
                        dir: folder_of(&rule.root, folder).map_err(|error| format!("{}: {error}", rule.program))?.leak(),
                        patterns: &[],
                        admin: false,
                        program: keep(&rule.program),
                        running,
                        fresh_stays: false,
                    });
                }
            }
            Ok(Category {
                id: group.id.leak(),
                title: group.title.leak(),
                description: group.description.leak(),
                hint: "",
                icon: group.icon.leak(),
                opt_in: group.opt_in,
                kind: Kind::Folders(targets.leak()),
            })
        })
        .collect()
}

fn keep(text: &str) -> &'static str {
    text.to_owned().leak()
}

/// The folder a rule empties, or why it may not.
fn folder_of(root: &str, folder: &str) -> Result<String, String> {
    let path = format!(r"{root}\{folder}");
    let below = ROOTS
        .iter()
        .find_map(|start| path.strip_prefix(start)?.strip_prefix('\\'))
        .ok_or("its root is not the user's application data")?;
    let parts: Vec<&str> = below.split('\\').collect();
    let plain = |part: &&str| !matches!(*part, "" | "." | "..") && !part.contains(['/', ':', '%', '?', '"', '<', '>', '|']);
    if !parts.iter().all(plain) {
        return Err(format!("{folder} is not a plain folder"));
    }
    // `*` stands for one whole folder (a browser profile), inside the program's own.
    let whole_star = |part: &&str| *part == "*" || !part.contains('*');
    if root.contains('*') || !parts.iter().all(whole_star) || parts.windows(2).any(|pair| pair == ["*", "*"]) {
        return Err(format!("{folder} uses * for something other than one folder"));
    }
    if !parts.last().is_some_and(|name| name.to_lowercase().contains("cache")) {
        return Err(format!("{folder} is not called a cache"));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_of_the_file_is_accepted() {
        let categories = parse(RULES).unwrap();
        let ids: Vec<&str> = categories.iter().map(|category| category.id).collect();
        assert_eq!(ids, ["browser-cache", "app-cache", "shader-cache", "developer-cache"]);
        for category in &categories {
            assert!(!category.targets().is_empty(), "{}", category.id);
            assert!(!category.title.is_empty() && !category.description.is_empty() && !category.icon.is_empty());
            for target in category.targets() {
                assert!(!target.admin && target.patterns.is_empty() && !target.program.is_empty(), "{}", target.dir);
            }
        }
        // A slower start or a new download is the user's choice.
        assert_eq!(categories.iter().map(|category| category.opt_in).collect::<Vec<_>>(), [false, false, true, true]);
        // A browser's or a chat app's cache is left alone while it runs.
        for target in categories[..2].iter().flat_map(Category::targets) {
            assert!(!target.running.is_empty(), "{}", target.dir);
        }
    }

    #[test]
    fn a_rule_can_only_name_a_cache_in_the_users_application_data() {
        let local = r"%LOCALAPPDATA%\App";
        assert_eq!(folder_of(local, "Cache").as_deref(), Ok(r"%LOCALAPPDATA%\App\Cache"));
        assert!(folder_of(local, r"*\Code Cache").is_ok());
        for (root, folder) in [
            // Not a cache: what sits beside one.
            (local, "Cookies"),
            (local, r"Default\Login Data"),
            (local, "Local Storage"),
            (local, r"Cache\.."),
            (local, r"..\..\Documents\Cache"),
            (local, r"*\*\Cache"),
            (local, r"Pro*\Cache"),
            (local, "*"),
            (local, r"C:\Cache"),
            // Outside the user's application data.
            (r"%USERPROFILE%\Documents", "Cache"),
            (r"%SystemRoot%", "Cache"),
            (r"C:\Windows", "Cache"),
            (r"%LOCALAPPDATA%X", "Cache"),
            (r"%LOCALAPPDATA%\%TEMP%", "Cache"),
            (r"%LOCALAPPDATA%\*", "Cache"),
        ] {
            assert!(folder_of(root, folder).is_err(), "{root} {folder}");
        }
    }

    #[test]
    fn a_file_with_anything_unknown_in_it_is_not_used() {
        let with = |rule: &str| {
            format!(r#"{{"schema":1,"groups":[{{"id":"g","title":"t","description":"d","icon":"i"}}],"layouts":{{}},"rules":[{rule}]}}"#)
        };
        assert!(parse(&with(r#"{"program":"P","group":"g","root":"%APPDATA%\\P","folders":["Cache"]}"#)).is_ok());
        for rule in [
            r#"{"program":"P","group":"other","root":"%APPDATA%\\P","folders":["Cache"]}"#,
            r#"{"program":"P","group":"g","root":"%APPDATA%\\P","layout":"none"}"#,
            r#"{"program":"P","group":"g","root":"%APPDATA%\\P","folders":["Cache"],"command":"del"}"#,
            r#"{"program":"P","group":"g","root":"%APPDATA%\\P","folders":["User Data"]}"#,
        ] {
            assert!(parse(&with(rule)).is_err(), "{rule}");
        }
        assert!(parse(&with("").replace(r#""schema":1"#, r#""schema":2"#)).is_err());
    }

    #[test]
    #[ignore = "measures this PC's caches; reads only"]
    fn this_pc() {
        for category in categories() {
            for target in category.targets() {
                let measured = super::super::targets::measure(target, &|| false);
                if measured.files > 0 {
                    eprintln!("{} | {} | {} | {} MB | {} files", category.id, target.program, target.dir, measured.bytes >> 20, measured.files);
                }
            }
        }
    }
}
