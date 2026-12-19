// ! Discord Quests: the types the page and the engine share. ! ! A quest is a sponsored promotion Discord pays out for watching a short ! video or playing a game. Discord describes it with a task id and a target in ! seconds, and accepts progress over its own API — a video timestamp for the ! video quests, a heartbeat for the game ones. Everything here is normalised ! out of that JSON by `parser`, so the page never sees Discord's shape.
use serde::{Deserialize, Serialize};
/// The task ids Discord puts in a quest's config, in the order they are looked for.
pub const TASK_WATCH_VIDEO: &str = "WATCH_VIDEO";
pub const TASK_WATCH_VIDEO_ON_MOBILE: &str = "WATCH_VIDEO_ON_MOBILE";
pub const TASK_PLAY_ON_DESKTOP: &str = "PLAY_ON_DESKTOP";
pub const TASK_STREAM_ON_DESKTOP: &str = "STREAM_ON_DESKTOP";
pub const TASK_PLAY_ACTIVITY: &str = "PLAY_ACTIVITY";
pub const TASK_ACHIEVEMENT_IN_ACTIVITY: &str = "ACHIEVEMENT_IN_ACTIVITY";
pub const TASK_PLAY_ON_XBOX: &str = "PLAY_ON_XBOX";
pub const TASK_PLAY_ON_PLAYSTATION: &str = "PLAY_ON_PLAYSTATION";
pub const TASKS: [&str; 8] = [
    TASK_PLAY_ON_DESKTOP,
    TASK_STREAM_ON_DESKTOP,
    TASK_PLAY_ACTIVITY,
    TASK_ACHIEVEMENT_IN_ACTIVITY,
    TASK_WATCH_VIDEO,
    TASK_WATCH_VIDEO_ON_MOBILE,
    TASK_PLAY_ON_XBOX,
    TASK_PLAY_ON_PLAYSTATION,
];
/// What a quest asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QuestTask {
    WatchVideo,
    WatchVideoOnMobile,
    PlayOnDesktop,
    StreamOnDesktop,
    PlayActivity,
    /// An achievement inside a Discord activity: the activity has to be played
    /// for real, and the achievement earned there.
    AchievementInActivity,
    PlayOnXbox,
    PlayOnPlaystation,
    /// A task id Discord added after this was written.
    Unknown,
}
impl QuestTask {
    /// The task a raw id names, or `Unknown` for one this page has never seen.
    pub fn from_raw(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            TASK_WATCH_VIDEO => QuestTask::WatchVideo,
            TASK_WATCH_VIDEO_ON_MOBILE => QuestTask::WatchVideoOnMobile,
            TASK_PLAY_ON_DESKTOP => QuestTask::PlayOnDesktop,
            TASK_STREAM_ON_DESKTOP => QuestTask::StreamOnDesktop,
            TASK_PLAY_ACTIVITY => QuestTask::PlayActivity,
            TASK_ACHIEVEMENT_IN_ACTIVITY => QuestTask::AchievementInActivity,
            TASK_PLAY_ON_XBOX => QuestTask::PlayOnXbox,
            TASK_PLAY_ON_PLAYSTATION => QuestTask::PlayOnPlaystation,
            _ => QuestTask::Unknown,
        }
    }
    /// The short label the page shows next to a quest.
    pub fn label(self) -> &'static str {
        match self {
            QuestTask::WatchVideo => "PC Video",
            QuestTask::WatchVideoOnMobile => "Mobile Video",
            QuestTask::PlayOnDesktop => "Play",
            QuestTask::StreamOnDesktop => "Stream",
            QuestTask::PlayActivity => "Discord Activity",
            QuestTask::AchievementInActivity => "Activity Achievement",
            QuestTask::PlayOnXbox => "Xbox",
            QuestTask::PlayOnPlaystation => "PlayStation",
            QuestTask::Unknown => "Unknown task",
        }
    }
    /// Video quests progress by themselves over the API: no process, no Discord client.
    pub fn is_video(self) -> bool {
        matches!(self, QuestTask::WatchVideo | QuestTask::WatchVideoOnMobile)
    }
    /// Whether this page can finish the quest by itself. A Discord activity has
    /// to be launched by Discord, so Auto-Pilot leaves those, the console quests
    /// and any task it has never seen alone rather than trying and failing.
    pub fn is_supported(self) -> bool {
        matches!(
            self,
            QuestTask::WatchVideo
                | QuestTask::WatchVideoOnMobile
                | QuestTask::PlayOnDesktop
                | QuestTask::StreamOnDesktop
        )
    }
    /// How a quest of this task is finished, which is what the page's badge says.
    pub fn method(self) -> QuestMethod {
        match self {
            QuestTask::WatchVideo => QuestMethod::PcVideo,
            QuestTask::WatchVideoOnMobile => QuestMethod::MobileVideo,
            QuestTask::PlayOnDesktop | QuestTask::StreamOnDesktop => QuestMethod::GameProcess,
            QuestTask::PlayActivity => QuestMethod::DiscordActivity,
            QuestTask::AchievementInActivity
            | QuestTask::PlayOnXbox
            | QuestTask::PlayOnPlaystation
            | QuestTask::Unknown => QuestMethod::Unsupported,
        }
    }
}
/// How a quest is completed: two ways that need only Discord's API, and two that
/// also need something running on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QuestMethod {
    /// A video timestamp posted with desktop telemetry.
    PcVideo,
    /// The same, posted with the telemetry of a phone.
    MobileVideo,
    /// A process named like the game, plus a heartbeat.
    GameProcess,
    /// A heartbeat against the signed-in user's activity.
    DiscordActivity,
    Unsupported,
}
impl QuestMethod {
    /// What the page's method badge reads while the quest runs.
    pub fn badge(self) -> &'static str {
        match self {
            QuestMethod::PcVideo => "PC Video Heartbeat",
            QuestMethod::MobileVideo => "Mobile Video Heartbeat",
            QuestMethod::GameProcess => "Process Spoof",
            QuestMethod::DiscordActivity => "Discord Activity",
            QuestMethod::Unsupported => "Not supported",
        }
    }
}
/// Where a quest stands, as the page's tabs are drawn from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QuestStatus {
    /// Not accepted yet.
    Available,
    /// Accepted, and still short of its target.
    InProgress,
    /// Discord counts it as done and the reward is unclaimed.
    ReadyToClaim,
    /// The reward has been claimed.
    Completed,
    Expired,
}
/// The first reward of a quest, which is all the card shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reward {
    pub name: String,
    /// `reward_code`, `collectible_sku`, or whatever Discord calls it.
    pub kind: Option<String>,
}
/// One quest, normalised out of Discord's JSON.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quest {
    pub id: String,
    pub application_id: String,
    /// The game's title, or the quest's own name when Discord gives no game.
    pub game_name: String,
    pub quest_name: String,
    pub task: QuestTask,
    /// The task id exactly as Discord wrote it, so an unexpected one is still named.
    pub task_raw: String,
    pub target_seconds: i64,
    pub progress_seconds: i64,
    pub enrolled: bool,
    pub completed: bool,
    pub claimed: bool,
    /// Unix seconds.
    pub enrolled_at: Option<i64>,
    pub expires_at: Option<i64>,
    pub reward: Reward,
    /// The banner: Discord's own wide artwork, or `None` and the card draws its own.
    pub image_url: Option<String>,
    /// The game's square icon, for the tile beside its name.
    pub icon_url: Option<String>,
    /// The program Discord watches for, when this build could work it out. A
    /// game quest without one cannot be started here, and the card says so
    /// instead of failing at the last moment.
    pub executable: Option<String>,
    pub status: QuestStatus,
    /// 0…1, clamped.
    pub progress_ratio: f64,
}
impl Quest {
    /// Whether this quest is past its last day.
    pub fn is_expired(&self, now: i64) -> bool {
        self.expires_at.is_some_and(|expires| expires <= now)
    }
    /// Whether the engine can run it right now: accepted, unfinished, unexpired and supported.
    pub fn is_runnable(&self, now: i64) -> bool {
        self.enrolled
            && !self.completed
            && !self.claimed
            && self.task.is_supported()
            && !self.is_expired(now)
    }
    /// Whether this quest has everything MYLE needs to run it: video quests need
    /// only Discord's API, whereas a process quest needs a published executable.
    pub fn has_program(&self) -> bool {
        self.task.method() != QuestMethod::GameProcess || self.executable.is_some()
    }
    /// How long is left of it, in seconds.
    pub fn remaining_seconds(&self) -> i64 {
        (self.target_seconds - self.progress_seconds).max(0)
    }
}
/// What Discord says about the account's own access to quests, from the same
/// answer as the list. An account Discord is not offering quests to gets an
/// empty list; when it is restricted, one of the two dates says until when.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestAccess {
    /// Unix seconds. Until then Discord shows this account no quests at all.
    pub suspended_until: Option<i64>,
    /// Unix seconds. Until then no new quest can be accepted; finishing one
    /// already accepted still works.
    pub enrolment_blocked_until: Option<i64>,
    /// How many quests Discord left out of this answer.
    pub excluded: u32,
}
impl QuestAccess {
    /// Whether either limit is still running at `now`.
    pub fn is_restricted(&self, now: i64) -> bool {
        self.suspended_until.is_some_and(|until| until > now)
            || self.enrolment_blocked_until.is_some_and(|until| until > now)
    }
}
/// Everything one answer from `/quests/@me` carries.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestPage {
    pub quests: Vec<Quest>,
    pub access: QuestAccess,
}
/// The signed-in Discord account, as the header's badge shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub id: String,
    pub username: String,
    /// Discord's `global_name` when there is one, else the user name.
    pub display_name: String,
    pub avatar_url: Option<String>,
}
/// Whether Discord's own client is there, and whether its IPC pipe answers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Presence {
    pub running: bool,
    pub ipc: bool,
    /// The Discord process's id, when one was found.
    pub pid: Option<u32>,
    /// What the page should say when nothing answers.
    pub note: Option<String>,
}
/// One quest waiting behind the current one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub quest_id: String,
    pub game_name: String,
    pub task: QuestTask,
    pub target_seconds: i64,
    pub progress_seconds: i64,
}
impl QueueItem {
    pub fn of(quest: &Quest) -> Self {
        QueueItem {
            quest_id: quest.id.clone(),
            game_name: quest.game_name.clone(),
            task: quest.task,
            target_seconds: quest.target_seconds,
            progress_seconds: quest.progress_seconds,
        }
    }
}
/// Where the engine stands, in the words the page needs. An idle session is
/// `None` rather than a third value, so "is anything running" is one check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RunState {
    Running,
    Paused,
}
/// Everything the page knows about a session, sent whole on every `discord-quests://status`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshot {
    pub state: Option<RunState>,
    pub auto_pilot: bool,
    pub quest: Option<Quest>,
    pub method: Option<QuestMethod>,
    /// Unix seconds the current quest started.
    pub started_at: Option<i64>,
    pub progress_seconds: i64,
    pub target_seconds: i64,
    pub fraction: f64,
    /// Seconds left, from what Discord still wants; `None` when there is nothing to count.
    pub eta_seconds: Option<i64>,
    pub queue: Vec<QueueItem>,
    /// How many this session has finished.
    pub completed: u32,
    /// Why the last session ended, when it did not end by itself.
    pub stopped_reason: Option<String>,
    pub last_error: Option<String>,
}
/// `discord-quests://progress`: the smooth bar's own event, sent as the number moves.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub quest_id: String,
    pub progress_seconds: i64,
    pub target_seconds: i64,
    pub fraction: f64,
    pub eta_seconds: Option<i64>,
    /// Unix seconds.
    pub at: i64,
}
/// `discord-quests://log`: one line of the engine's own record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    /// Unix seconds.
    pub at: i64,
    pub level: LogLevel,
    pub text: String,
}
/// What the page reads once, before anything else.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Whether a sealed token is on this PC, never the token itself.
    pub has_token: bool,
    /// Discord no longer accepts that token: it ended that sign-in.
    pub token_refused: bool,
    pub token_backup: TokenBackup,
    pub account: Option<AccountInfo>,
    pub presence: Presence,
    pub settings: DbSettings,
    pub session: SessionSnapshot,
    /// What this build can do, so the page can say why a quest is not offered.
    pub unsupported_tasks: Vec<String>,
}
/// Whether the user's MYLE account has a copy of the token (`cloud`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TokenBackup {
    Saved,
    /// It is made the next time MYLE Passwords is unlocked.
    VaultLocked,
    /// There is no vault to seal it with.
    NoVault,
    SignedOut,
}
/// The page's settings. Kept in `settings.json` under the local data folder.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DbSettings {
    /// Finish every eligible quest one after another.
    pub auto_pilot: bool,
    /// Show the game in Discord over its IPC pipe while a process quest runs.
    pub rich_presence: bool,
    /// Leave MYLE's corner notice when a quest completes.
    pub notify_on_complete: bool,
    /// Accept a quest that is only available, so Auto-Pilot can run it: nothing
    /// is counted before Discord has the quest.
    pub auto_enrol: bool,
    /// Seconds between video progress posts. Discord ignores anything under 5.
    pub video_interval_seconds: u32,
    /// Seconds between game heartbeats.
    pub heartbeat_interval_seconds: u32,
}
impl Default for DbSettings {
    fn default() -> Self {
        DbSettings {
            auto_pilot: false,
            rich_presence: true,
            notify_on_complete: true,
            auto_enrol: true,
            video_interval_seconds: 10,
            heartbeat_interval_seconds: 15,
        }
    }
}
impl DbSettings {
    /// Keeps a hand-edited or older `settings.json` inside what the engine can do.
    pub fn sane(mut self) -> Self {
        self.video_interval_seconds = self.video_interval_seconds.clamp(5, 60);
        self.heartbeat_interval_seconds = self.heartbeat_interval_seconds.clamp(10, 120);
        self
    }
}
/// What one quest's run came to, for the page and the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QuestOutcome {
    Completed,
    Cancelled,
    Failed,
}
/// What a claim attempt answered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimOutcome {
    pub claimed: bool,
    /// Discord wants a captcha the app will not solve.
    pub needs_captcha: bool,
    pub message: String,
}
#[cfg(test)]
mod tests {
    use super::*;
    fn quest(task: QuestTask, enrolled: bool, target: i64, progress: i64) -> Quest {
        Quest {
            id: "1".into(),
            application_id: "2".into(),
            game_name: "Hades II".into(),
            quest_name: "Play Hades II".into(),
            task,
            task_raw: TASK_PLAY_ON_DESKTOP.into(),
            target_seconds: target,
            progress_seconds: progress,
            enrolled,
            completed: false,
            claimed: false,
            enrolled_at: None,
            expires_at: None,
            reward: Reward::default(),
            image_url: None,
            icon_url: None,
            executable: None,
            status: QuestStatus::InProgress,
            progress_ratio: 0.0,
        }
    }
    #[test]
    fn a_task_id_is_read_in_any_case_and_an_unknown_one_is_kept_as_such() {
        assert_eq!(QuestTask::from_raw("watch_video_on_mobile"), QuestTask::WatchVideoOnMobile);
        assert_eq!(QuestTask::from_raw(" PLAY_ON_DESKTOP "), QuestTask::PlayOnDesktop);
        assert_eq!(QuestTask::from_raw("PLAY_AROUND"), QuestTask::Unknown);
        assert!(!QuestTask::from_raw("PLAY_AROUND").is_supported());
    }
    #[test]
    fn the_video_tasks_need_nothing_but_the_api_and_the_console_ones_are_not_offered() {
        assert!(QuestTask::WatchVideo.is_video() && QuestTask::WatchVideoOnMobile.is_video());
        assert!(!QuestTask::PlayOnDesktop.is_video());
        assert!(QuestTask::WatchVideo.method() == QuestMethod::PcVideo);
        assert!(QuestTask::WatchVideoOnMobile.method() == QuestMethod::MobileVideo);
        assert!(QuestTask::StreamOnDesktop.method() == QuestMethod::GameProcess);
        assert!(!QuestTask::PlayActivity.is_supported(), "only Discord can launch an activity");
        assert!(!QuestTask::PlayOnXbox.is_supported());
        assert!(!QuestTask::AchievementInActivity.is_supported(), "an activity achievement has to be earned in the activity");
        assert_eq!(QuestTask::from_raw("achievement_in_activity"), QuestTask::AchievementInActivity);
        assert_eq!(QuestTask::AchievementInActivity.label(), "Activity Achievement");
        assert!(!QuestTask::PlayOnPlaystation.is_supported());
        assert!(!QuestTask::Unknown.is_supported());
    }
    #[test]
    fn only_an_accepted_unfinished_unexpired_quest_can_run() {
        let now = 1_000;
        assert!(quest(QuestTask::WatchVideo, true, 60, 0).is_runnable(now));
        assert!(!quest(QuestTask::WatchVideo, false, 60, 0).is_runnable(now));
        let mut done = quest(QuestTask::WatchVideo, true, 60, 60);
        done.completed = true;
        assert!(!done.is_runnable(now));
        let mut late = quest(QuestTask::WatchVideo, true, 60, 0);
        late.expires_at = Some(now);
        assert!(late.is_expired(now));
        assert!(!late.is_runnable(now));
        assert!(!quest(QuestTask::PlayOnXbox, true, 60, 0).is_runnable(now));
    }
    #[test]
    fn a_game_quest_needs_a_published_executable_to_run() {
        assert!(quest(QuestTask::WatchVideo, true, 60, 0).has_program());
        assert!(!quest(QuestTask::PlayOnDesktop, true, 60, 0).has_program());
        assert!(!quest(QuestTask::StreamOnDesktop, true, 60, 0).has_program());
        let mut with_exe = quest(QuestTask::PlayOnDesktop, true, 60, 0);
        with_exe.executable = Some("game.exe".into());
        assert!(with_exe.has_program());
    }
    #[test]
    fn settings_start_carefully_and_are_kept_inside_what_the_engine_can_do() {
        let settings = DbSettings::default();
        assert!(!settings.auto_pilot, "nothing runs by itself");
        assert!(settings.rich_presence && settings.notify_on_complete);
        let wild = DbSettings { video_interval_seconds: 1, heartbeat_interval_seconds: 5_000, ..DbSettings::default() }.sane();
        assert_eq!((wild.video_interval_seconds, wild.heartbeat_interval_seconds), (5, 120));
    }
    #[test]
    fn the_session_snapshot_reaches_the_page_in_camel_case() {
        let snapshot = SessionSnapshot {
            state: Some(RunState::Paused),
            auto_pilot: true,
            progress_seconds: 30,
            target_seconds: 120,
            fraction: 0.25,
            ..SessionSnapshot::default()
        };
        let value = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(value["state"], "paused");
        assert_eq!(value["autoPilot"], true);
        assert_eq!(value["progressSeconds"], 30);
        assert_eq!(value["etaSeconds"], serde_json::Value::Null);
    }
    #[test]
    fn a_quest_task_and_method_reach_the_page_as_words() {
        assert_eq!(serde_json::to_value(QuestTask::WatchVideoOnMobile).unwrap(), "watchVideoOnMobile");
        assert_eq!(serde_json::to_value(QuestMethod::PcVideo).unwrap(), "pcVideo");
        assert_eq!(serde_json::to_value(QuestStatus::ReadyToClaim).unwrap(), "readyToClaim");
        assert_eq!(serde_json::to_value(LogLevel::Warn).unwrap(), "warn");
        assert_eq!(serde_json::to_value(QuestOutcome::Cancelled).unwrap(), "cancelled");
    }
    #[test]
    fn a_restriction_reads_only_while_it_is_still_running() {
        let now = 1_000;
        assert!(!QuestAccess::default().is_restricted(now));
        let paused = QuestAccess { suspended_until: Some(now + 60), ..QuestAccess::default() };
        assert!(paused.is_restricted(now));
        assert!(!paused.is_restricted(now + 60), "the moment it lifts, it is over");
        let blocked = QuestAccess { enrolment_blocked_until: Some(now + 60), ..QuestAccess::default() };
        assert!(blocked.is_restricted(now));
        let page = QuestPage { quests: Vec::new(), access: paused.clone() };
        let value = serde_json::to_value(&page).unwrap();
        assert_eq!(value["access"]["suspendedUntil"], now + 60);
        assert_eq!(value["access"]["excluded"], 0);
        assert_eq!(value["quests"], serde_json::json!([]));
    }
}
