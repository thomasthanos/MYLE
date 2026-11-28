// ! Turns Discord's quest JSON into the page's own model. ! ! `/quests/@me` has changed shape several times (`config_version` 1 and 2, ! `task_config` and `task_config_v2`, progress as a map of task to value), so ! this reads a loose tree and treats every field as optional: a quest with a ! field missing is still listed, rather than the whole list failing.
use serde_json::Value;
use super::models::*;
/// Every readable quest in the answer, in the order Discord sent them.
fn parse_quests(root: &Value, now: i64) -> Result<Vec<Quest>, &'static str> {
    let list = root
        .as_array()
        .or_else(|| root.get("quests").and_then(Value::as_array))
        .ok_or("Discord's response did not contain a readable quest list.")?;
    let quests: Vec<_> = list.iter().filter_map(|quest| parse_quest(quest, now)).collect();
    if !list.is_empty() && quests.is_empty() {
        return Err("MYLE could not read any entries in the quest list.");
    }
    Ok(quests)
}
/// The parsed quest list and any account restrictions in the same response.
pub fn parse_page(root: &Value, now: i64) -> Result<QuestPage, &'static str> {
    Ok(QuestPage { quests: parse_quests(root, now)?, access: parse_access(root) })
}
/// Discord's own limits on this account, from the same answer as the list.
pub fn parse_access(root: &Value) -> QuestAccess {
    QuestAccess {
        suspended_until: time_at(Some(root), &["quest_access_suspended_until"]),
        enrolment_blocked_until: time_at(Some(root), &["quest_enrollment_blocked_until"]),
        excluded: root
            .get("excluded_quests")
            .and_then(Value::as_array)
            .map(|items| items.len() as u32)
            .unwrap_or(0),
    }
}
/// One quest, or `None` when the node is not a quest at all.
pub fn parse_quest(node: &Value, now: i64) -> Option<Quest> {    let id = text_at(Some(node), &["id"])?;
    let config = node.get("config");
    let status = node.get("user_status");
    let application = config.and_then(|c| c.get("application"));
    let messages = config.and_then(|c| c.get("messages"));
    let (task_raw, target_seconds) = task(config);
    let quest_name = text_at(messages, &["quest_name"])
        .or_else(|| text_at(config, &["quest_name"]))
        .unwrap_or_default();
    let game_name = text_at(messages, &["game_title"])
        .or_else(|| text_at(application, &["name"]))
        .unwrap_or_else(|| if quest_name.is_empty() { "Discord Quest".into() } else { quest_name.clone() });
    let progress_seconds = progress(status);
    let enrolled_at = time_at(status, &["enrolled_at"]);
    let completed_at = time_at(status, &["completed_at"]);
    let claimed_at = time_at(status, &["claimed_at"]);
    let expires_at = time_at(config, &["expires_at"]).or_else(|| time_at(Some(node), &["expires_at"]));
    let completed = completed_at.is_some();
    let claimed = claimed_at.is_some();
    let enrolled = enrolled_at.is_some();
    let expired = expires_at.is_some_and(|expires| expires <= now);
    let status = if claimed {
        QuestStatus::Completed
    } else if completed {
        QuestStatus::ReadyToClaim
    } else if expired {
        QuestStatus::Expired
    } else if enrolled {
        QuestStatus::InProgress
    } else {
        QuestStatus::Available
    };
    Some(Quest {
        id,
        application_id: text_at(application, &["id"]).unwrap_or_default(),
        game_name,
        quest_name,
        task: QuestTask::from_raw(&task_raw),
        task_raw,
        target_seconds,
        progress_seconds,
        enrolled,
        completed,
        claimed,
        enrolled_at,
        expires_at,
        reward: reward(config),
        image_url: artwork(config),
        icon_url: None,
        executable: None,
        status,
        progress_ratio: ratio(progress_seconds, target_seconds),
    })
}
/// 0…1 for a bar, and 0 when there is no target to compare against.
pub fn ratio(progress: i64, target: i64) -> f64 {
    if target <= 0 {
        return 0.0;
    }
    (progress as f64 / target as f64).clamp(0.0, 1.0)
}
/// The task id and its target, from either config version, and from an unknown
/// task id too (named rather than dropped, so the page can say so).
fn task(config: Option<&Value>) -> (String, i64) {
    let tasks = config
        .and_then(|c| c.get("task_config_v2").or_else(|| c.get("task_config")))
        .and_then(|task_config| task_config.get("tasks"));
    let Some(tasks) = tasks.and_then(Value::as_object) else {
        return (String::new(), 0);
    };
    for known in TASKS {
        if let Some(entry) = tasks.get(known) {
            return (known.to_string(), number_at(entry, &["target"]).unwrap_or(0));
        }
    }
    // A task id newer than this build: keep its name so the page can say it is unknown.
    match tasks.iter().next() {
        Some((name, entry)) => (name.clone(), number_at(entry, &["target"]).unwrap_or(0)),
        None => (String::new(), 0),
    }
}
/// The furthest progress Discord reports, whichever task key it used.
fn progress(status: Option<&Value>) -> i64 {
    status
        .and_then(|status| status.get("progress"))
        .and_then(Value::as_object)
        .map(|progress| {
            progress
                .values()
                .filter_map(|entry| number_at(entry, &["value"]))
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0)
}
/// The first reward, whose name is the chip on the card.
fn reward(config: Option<&Value>) -> Reward {
    let first = config
        .and_then(|config| config.get("rewards_config"))
        .and_then(|rewards| rewards.get("rewards"))
        .and_then(Value::as_array)
        .and_then(|rewards| rewards.first());
    let Some(first) = first else {
        return Reward::default();
    };
    Reward {
        name: text_at(Some(first), &["messages", "name"])
            .or_else(|| text_at(Some(first), &["name"]))
            .unwrap_or_default(),
        kind: text_at(Some(first), &["type"]),
    }
}
/// The quest's banner, in the order the cards can use it: the wide hero, the
/// quest bar's own image, then the game tile. Discord sends these as paths
/// inside its CDN (`quests/<id>/hero.jpg`), not as absolute URLs.
fn artwork(config: Option<&Value>) -> Option<String> {
    for keys in [
        &["assets", "hero"][..],
        &["assets", "quest_bar_hero"],
        &["assets", "game_tile"],
        &["application", "assets", "hero"],
        &["application", "assets", "game_tile"],
        &["messages", "game_art"],
    ] {
        if let Some(url) = text_at(config, keys).as_deref().and_then(asset_url) {
            return Some(url);
        }
    }
    None
}
/// An asset path as a URL on Discord's CDN, at a size a card can afford.
/// `PLACEHOLDER` is what Discord writes when it has no artwork at all.
fn asset_url(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("placeholder") {
        return None;
    }
    if is_web_url(value) {
        return Some(value.to_string());
    }
    Some(format!(
        "https://cdn.discordapp.com/{}?format=webp&width=640&height=360",
        value.trim_start_matches('/')
    ))
}
fn is_web_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}
/// A string field somewhere down a path of keys.
fn text_at(node: Option<&Value>, keys: &[&str]) -> Option<String> {
    let value = value_at(node?, keys)?;
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_string()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}
/// A number field, whether Discord sent a number or a number in a string.
fn number_at(node: &Value, keys: &[&str]) -> Option<i64> {
    match value_at(node, keys)? {
        Value::Number(number) => number.as_i64().or_else(|| number.as_f64().map(|f| f as i64)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}
/// A timestamp field, as Unix seconds.
fn time_at(node: Option<&Value>, keys: &[&str]) -> Option<i64> {
    parse_time(value_at(node?, keys)?)
}
fn value_at<'a>(node: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let mut current = node.get(keys.first()?)?;
    for key in &keys[1..] {
        current = current.get(*key)?;
    }
    Some(current)
}
/// The time a JSON value names: Unix seconds already, Unix milliseconds, or an
/// ISO 8601 timestamp as Discord writes one.
pub fn parse_time(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => {
            let seconds = number.as_i64().or_else(|| number.as_f64().map(|f| f as i64))?;
            // Discord's older payloads carried milliseconds.
            Some(if seconds.abs() > 100_000_000_000 { seconds / 1000 } else { seconds })
        }
        Value::String(text) => parse_iso(text),
        _ => None,
    }
}
/// `2026-11-25T20:38:54.123456+00:00` and `...Z` alike, to Unix seconds.
pub fn parse_iso(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.len() < 19 {
        return None;
    }
    let year: i64 = text.get(0..4)?.parse().ok()?;
    let month: i64 = text.get(5..7)?.parse().ok()?;
    let day: i64 = text.get(8..10)?.parse().ok()?;
    let hour: i64 = text.get(11..13)?.parse().ok()?;
    let minute: i64 = text.get(14..16)?.parse().ok()?;
    let second: i64 = text.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut seconds = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    // What is left once the seconds are read: fractional digits, then an offset.
    let rest = text.get(19..).unwrap_or("");
    let rest = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit() || c == ' ');
    if let Some(sign) = rest.chars().next().filter(|c| *c == '+' || *c == '-') {
        let body = &rest[1..];
        let (hours, minutes) = body.split_once(':').unwrap_or((body, "0"));
        let hours: i64 = hours.trim().parse().ok()?;
        let minutes: i64 = minutes.get(0..2).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let offset = hours * 3_600 + minutes * 60;
        seconds += if sign == '+' { -offset } else { offset };
    }
    Some(seconds)
}
/// Days from 1970-01-01 to a date, in the proleptic Gregorian calendar
/// (Howard Hinnant's `days_from_civil`), so a leap year needs no table.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 2026-11-25T20:38:54Z, the day this was written: after every fixture's
    /// start, before every fixture's expiry.
    const NOW: i64 = 1_795_639_134;
    fn fixture() -> Value {
        serde_json::from_str(include_str!("fixtures/quests.json")).unwrap()
    }
    fn by_id(id: &str) -> Quest {
        parse_quests(&fixture(), NOW).unwrap().into_iter().find(|quest| quest.id == id).unwrap()
    }
    #[test]
    fn every_fixture_quest_is_read_including_the_console_one() {
        let quests = parse_quests(&fixture(), NOW).unwrap();
        assert_eq!(quests.len(), 6);
        assert_eq!(quests[0].game_name, "Hades II");
        assert_eq!(quests[0].quest_name, "Watch the Hades II trailer");
    }
    #[test]
    fn a_pc_video_quest_is_a_video_quest_with_its_progress() {
        let quest = by_id("1200000000000000001");
        assert_eq!(quest.task, QuestTask::WatchVideo);
        assert_eq!(quest.task_raw, "WATCH_VIDEO");
        assert_eq!(quest.task.method(), QuestMethod::PcVideo);
        assert_eq!((quest.target_seconds, quest.progress_seconds), (300, 120));
        assert_eq!(quest.progress_ratio, 0.4);
        assert_eq!(quest.status, QuestStatus::InProgress);
        assert_eq!(quest.reward.name, "In-game keepsake");
        assert_eq!(quest.reward.kind.as_deref(), Some("reward_code"));
        assert_eq!(quest.expires_at, Some(1_796_500_800));
        assert_eq!(quest.enrolled_at, Some(1_795_168_800));
        assert_eq!(
            quest.image_url.as_deref(),
            Some("https://cdn.discordapp.com/quests/1200000000000000001/hero.png")
        );
    }
    #[test]
    fn a_mobile_video_quest_is_told_apart_from_the_pc_one() {
        let quest = by_id("1200000000000000002");
        assert_eq!(quest.task, QuestTask::WatchVideoOnMobile);
        assert_eq!(quest.task.method(), QuestMethod::MobileVideo);
        assert_eq!(quest.task.method().badge(), "Mobile Video Heartbeat");
        assert_eq!((quest.target_seconds, quest.progress_seconds), (600, 0));
        assert_eq!(quest.status, QuestStatus::InProgress);
        assert_eq!(quest.reward.name, "Astrite ×160");
    }
    #[test]
    fn an_older_config_version_and_a_quest_that_was_never_accepted() {
        let quest = by_id("1200000000000000003");
        assert_eq!(quest.task, QuestTask::PlayOnDesktop);
        assert_eq!(quest.status, QuestStatus::Available);
        assert!(!quest.enrolled);
        assert_eq!(quest.enrolled_at, None);
        assert_eq!(quest.target_seconds, 900);
        assert_eq!(quest.image_url, None, "nothing to draw: the card draws its own");
    }
    #[test]
    fn a_finished_quest_is_ready_to_claim_and_the_claimed_one_is_done() {
        assert_eq!(by_id("1200000000000000004").status, QuestStatus::ReadyToClaim);
        assert_eq!(by_id("1200000000000000005").status, QuestStatus::Completed);
        assert_eq!(by_id("1200000000000000005").task, QuestTask::PlayActivity);
        assert_eq!(by_id("1200000000000000005").progress_ratio, 1.0);
    }
    #[test]
    fn the_xbox_quest_is_listed_but_not_offered() {
        let quest = by_id("1200000000000000006");
        assert_eq!(quest.task, QuestTask::PlayOnXbox);
        assert_eq!(quest.status, QuestStatus::InProgress);
        assert!(!quest.is_runnable(NOW), "a console is not a desktop process");
        assert_eq!(quest.task.method(), QuestMethod::Unsupported);
    }
    #[test]
    fn what_runs_tonight_is_the_video_and_game_quests_already_accepted() {
        let ids: Vec<String> = parse_quests(&fixture(), NOW)
            .unwrap()
            .into_iter()
            .filter(|quest| quest.is_runnable(NOW))
            .map(|quest| quest.id)
            .collect();
        assert_eq!(
            ids,
            vec![
                "1200000000000000001".to_string(),
                "1200000000000000002".to_string(),
            ]
        );
    }
    #[test]
    fn an_expired_quest_says_so_and_is_not_offered() {
        let quests = parse_quests(&fixture(), 1_800_000_000).unwrap();
        assert!(quests.iter().all(|quest| quest.status == QuestStatus::Expired || quest.claimed || quest.completed));
        assert!(!quests[0].is_runnable(1_800_000_000));
    }
    #[test]
    fn a_bare_array_is_read_like_the_wrapped_list() {
        let root = serde_json::json!([{ "id": "42", "config": { "task_config": { "tasks": { "WATCH_VIDEO": { "target": 60 } } } } }]);
        let quests = parse_quests(&root, NOW).unwrap();
        assert_eq!(quests.len(), 1);
        assert_eq!(quests[0].id, "42");
        assert_eq!(quests[0].task, QuestTask::WatchVideo);
        assert_eq!(quests[0].game_name, "Discord Quest", "nothing named it");
    }
    #[test]
    fn a_quest_with_nothing_but_an_id_is_still_listed() {
        let root = serde_json::json!({ "quests": [{ "id": "7" }, { "config": {} }, "nonsense"] });
        let quests = parse_quests(&root, NOW).unwrap();
        assert_eq!(quests.len(), 1);
        assert_eq!(quests[0].status, QuestStatus::Available);
        assert_eq!(quests[0].target_seconds, 0);
        assert_eq!(quests[0].progress_ratio, 0.0);
    }
    #[test]
    fn a_task_id_this_build_does_not_know_is_named_and_not_offered() {
        let root = serde_json::json!({
            "quests": [{
                "id": "8",
                "config": { "task_config_v2": { "tasks": { "PLAY_IN_VR": { "target": 120 } } } }
            }]
        });
        let quests = parse_quests(&root, NOW).unwrap();
        assert_eq!(quests[0].task, QuestTask::Unknown);
        assert_eq!(quests[0].task_raw, "PLAY_IN_VR");
        assert_eq!(quests[0].target_seconds, 120);
        assert!(!quests[0].is_runnable(NOW));
    }
    #[test]
    fn progress_is_read_from_whichever_task_key_discord_used() {
        let root = serde_json::json!({
            "quests": [{
                "id": "9",
                "config": { "task_config_v2": { "tasks": { "WATCH_VIDEO": { "target": 300 } } } },
                "user_status": {
                    "enrolled_at": "2026-11-20T10:00:00Z",
                    "progress": { "SOMETHING_ELSE": { "value": 90 }, "WATCH_VIDEO": { "value": 210 } }
                }
            }]
        });
        assert_eq!(parse_quests(&root, NOW).unwrap()[0].progress_seconds, 210);
    }
    #[test]
    fn a_number_sent_as_a_string_is_still_a_number() {
        let root = serde_json::json!({
            "quests": [{ "id": 12, "config": { "task_config": { "tasks": { "WATCH_VIDEO": { "target": "450" } } } } }]
        });
        let quests = parse_quests(&root, NOW).unwrap();
        assert_eq!(quests[0].id, "12");
        assert_eq!(quests[0].target_seconds, 450);
    }
    #[test]
    fn timestamps_read_as_unix_seconds_in_every_shape_discord_sent_them() {
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso("2000-01-01T00:00:00Z"), Some(946_684_800));
        assert_eq!(parse_iso("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(parse_iso("2026-11-25T20:38:54Z"), Some(NOW));
        assert_eq!(parse_iso("2026-11-25T20:38:54.123456+00:00"), Some(NOW));
        assert_eq!(parse_iso("2026-11-25T22:38:54+02:00"), Some(NOW));
        assert_eq!(parse_iso("2026-11-25T15:38:54-05:00"), Some(NOW));
        assert_eq!(parse_iso("2026-11-25"), None);
        assert_eq!(parse_iso("nonsense-but-long-enough"), None);
        assert_eq!(parse_time(&serde_json::json!(1_795_639_134)), Some(NOW));
        assert_eq!(parse_time(&serde_json::json!(1_795_639_134_000i64)), Some(NOW));
        assert_eq!(parse_time(&serde_json::json!(null)), None);
    }
    #[test]
    fn a_bar_never_goes_past_its_end() {
        assert_eq!(ratio(0, 0), 0.0);
        assert_eq!(ratio(50, 100), 0.5);
        assert_eq!(ratio(400, 100), 1.0);
    }
    #[test]
    fn discord_sends_artwork_as_a_path_inside_its_cdn() {
        let with_hero = serde_json::json!({
            "quests": [{
                "id": "10",
                "config": {
                    "task_config_v2": { "tasks": { "WATCH_VIDEO": { "target": 60 } } },
                    "assets": { "hero": "quests/10/1573061974479212745.jpg", "game_tile": "PLACEHOLDER" }
                }
            }]
        });
        let parsed = parse_quests(&with_hero, NOW).unwrap();
        let quest = &parsed[0];
        assert_eq!(
            quest.image_url.as_deref(),
            Some("https://cdn.discordapp.com/quests/10/1573061974479212745.jpg?format=webp&width=640&height=360")
        );
        // A placeholder is no artwork at all.
        let placeholder = serde_json::json!({
            "quests": [{
                "id": "11",
                "config": {
                    "task_config_v2": { "tasks": { "WATCH_VIDEO": { "target": 60 } } },
                    "assets": { "hero": "PLACEHOLDER", "game_tile": "" }
                }
            }]
        });
        assert_eq!(parse_quests(&placeholder, NOW).unwrap()[0].image_url, None);
    }
    #[test]
    fn an_account_discord_is_not_offering_quests_to_reads_as_just_that() {
        // What Discord really answers for an account with no quests to offer:
        // no list, no limit, nothing left out.
        let empty = serde_json::json!({
            "quests": [],
            "excluded_quests": [],
            "quest_access_suspended_until": null,
            "quest_enrollment_blocked_until": null
        });
        let page = parse_page(&empty, NOW).unwrap();
        assert!(page.quests.is_empty());
        assert_eq!(page.access, QuestAccess::default());
        assert!(!page.access.is_restricted(NOW));
    }
    #[test]
    fn a_missing_or_malformed_list_reports_an_error() {
        for root in [
            serde_json::Value::Null,
            serde_json::json!({}),
            serde_json::json!({ "quests": {} }),
            serde_json::json!({ "quests": [{ "config": {} }, "invalid quest"] }),
        ] {
            assert!(parse_page(&root, NOW).is_err());
        }
    }
    #[test]
    fn a_suspended_account_says_until_when() {
        let answer = serde_json::json!({
            "quests": [],
            "excluded_quests": ["1", "2"],
            "quest_access_suspended_until": "2026-12-31T00:00:00+00:00",
            "quest_enrollment_blocked_until": null
        });
        let access = parse_access(&answer);
        assert_eq!(access.excluded, 2);
        assert_eq!(access.suspended_until, parse_iso("2026-12-31T00:00:00Z"));
        assert!(access.is_restricted(NOW));
        assert!(!access.is_restricted(1_800_000_000));
        // A quest list without any of these fields is not a restricted account.
        assert_eq!(parse_access(&serde_json::json!({ "quests": [] })), QuestAccess::default());
    }
}
