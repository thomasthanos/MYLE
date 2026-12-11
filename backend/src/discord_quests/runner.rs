// ! The engine: one quest, or a whole queue of them, until they are done, the ! user stops it, or Discord stops answering. ! ! It runs in the background, so closing MYLE's window to the tray does not stop ! it — and because it outlives the command that started it, it reports over ! events rather than a per-call channel: `discord-quests://status` for the whole ! picture, `discord-quests://progress` for the bar, and `discord-quests://log` ! for the engine's record.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use super::client::{ApiError, DiscordApi};
use super::games::{self, GameList};
use super::ipc::{self, DiscordIpc};
use super::models::*;
use super::session::{queue_after, runnable_order};
use super::settings;
use super::spoof::{self, DummyProcess};
use super::{DiscordQuestsState, RunPermit, unix_seconds, with_artwork};
use crate::game_saves::notice::{self, Notice};
/// The whole session, sent whenever it changes.
pub const STATUS_EVENT: &str = "discord-quests://status";
/// The bar's own event, sent as the number moves.
pub const PROGRESS_EVENT: &str = "discord-quests://progress";
/// One line of the engine's record.
pub const LOG_EVENT: &str = "discord-quests://log";
/// How long Discord is given to count a quest as finished after its last
/// timestamp or heartbeat.
const CONFIRM_SECONDS: u64 = 60;
/// How long two quests of one session are kept apart.
const BETWEEN_QUESTS_SECONDS: u64 = 5;
/// Discord counting nothing for this long means it does not see the game: the
/// session ends with that said, instead of running all day at 0%.
const STALL_SECONDS: u64 = 600;
/// A game quest may not run longer than its own target plus this, whatever
/// Discord does, so no session can last hours at 0%.
const OVERTIME_SECONDS: u64 = 1800;
/// What a run was started with.
pub struct Plan {
    pub quest: Quest,
    pub auto_pilot: bool,
    pub settings: DbSettings,
}
/// What one quest's run came to.
enum Step {
    Done,
    Cancelled,
    Failed(String),
    /// An account/token failure that cannot be recovered by moving to another quest.
    Fatal(String),
}
/// Everything a step of a run needs, gathered once so each step is about the
/// quest rather than about passing six things along.
struct Run<'a> {
    app: &'a AppHandle,
    state: &'a DiscordQuestsState,
    api: &'a DiscordApi,
    plan: &'a Plan,
    cancel: &'a Arc<AtomicBool>,
    paused: &'a Arc<AtomicBool>,
}
/// Runs the plan to its end, whatever that is, and leaves the session idle.
pub async fn run(app: AppHandle, plan: Plan, generation: u64) {
    let state = super::state_of(&app);
    let Some(permit) = state.begin_run(generation) else {
        return;
    };
    run_permitted(&app, &state, &plan, permit).await;
}
async fn run_permitted(app: &AppHandle, state: &DiscordQuestsState, plan: &Plan, permit: RunPermit) {
    if permit.is_cancelled() {
        return;
    }
    let (cancel, paused) = permit.flags();
    let mut finished_games = Vec::new();
    let (outcome, note) = drive(app, state, plan, cancel, paused, &mut finished_games).await;
    state.with_session(|session| {
        session.note_outcome(outcome, note.clone());
        // A finished session stopped nothing; only a stop has a reason to keep.
        session.stop(if outcome == QuestOutcome::Completed { None } else { note.clone() });
    });
    state.emit_status(app);
    match outcome {
        QuestOutcome::Completed => state.log(app, LogLevel::Info, "Session finished."),
        QuestOutcome::Cancelled => state.log(app, LogLevel::Info, note.unwrap_or_else(|| "Session stopped.".into())),
        QuestOutcome::Failed => {
            state.log(app, LogLevel::Error, note.unwrap_or_else(|| "Session stopped after a failure.".into()))
        }
    }
    if let Some(summary) = Notice::quests_done(&finished_games, unix_seconds() as u64) {
        notice::show(&summary);
    }
}
/// Auto-Pilot on its own: accepts what it may, then runs every quest the account
/// can finish, one after another, without being told which.
pub async fn run_pilot(app: AppHandle, generation: u64) {
    let state = super::state_of(&app);
    let Some(permit) = state.begin_run(generation) else {
        return;
    };
    let plan = tokio::select! {
        biased;
        _ = permit.cancelled() => None,
        plan = prepare_pilot(&app, &state) => plan,
    };
    if let Some(plan) = plan {
        run_permitted(&app, &state, &plan, permit).await;
    }
}

async fn prepare_pilot(app: &AppHandle, state: &DiscordQuestsState) -> Option<Plan> {
    let settings = super::settings();
    if !settings.auto_pilot {
        return None;
    }
    let token = settings::token()?;
    let api = match DiscordApi::new(token) {
        Ok(api) => api,
        Err(error) => {
            state.log(app, LogLevel::Error, error.message);
            return None;
        }
    };
    let now = unix_seconds();
    let mut page = match api.quests(now).await {
        Ok(page) => page,
        Err(error) => {
            state.log(app, LogLevel::Error, format!("Auto-Pilot could not read the quests: {}", error.message));
            return None;
        }
    };
    let mut game_list = GameList::default();
    super::commands::fill_details_with(&api, &mut game_list, &mut page.quests, now).await;
    if settings.auto_enrol {
        let available: Vec<String> = page
            .quests
            .iter()
            .filter(|quest| {
                !quest.enrolled
                    && !quest.claimed
                    && !quest.is_expired(now)
                    && quest.task.is_supported()
                    && quest.task != QuestTask::AchievementInActivity
                    && quest.has_program()
            })
            .map(|quest| quest.id.clone())
            .take(8)
            .collect();
        for id in &available {
            match api.accept(id).await {
                Ok(()) => state.log(app, LogLevel::Info, format!("Accepted quest {id}.")),
                Err(error) => state.log(app, LogLevel::Warn, format!("Quest {id} was not accepted: {}", error.message)),
            }
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
        if !available.is_empty()
            && let Ok(mut fresh) = api.quests(now).await
        {
            super::commands::fill_details_with(&api, &mut game_list, &mut fresh.quests, now).await;
            page = fresh;
        }
    }
    // The video quests first — they need nothing else — then what expires soonest.
    let notified_folder = settings::folder().ok();
    let should_skip_done = |quest: &Quest| -> bool {
        let reached = quest.target_seconds > 0 && quest.progress_seconds >= quest.target_seconds;
        reached
            && notified_folder
                .as_ref()
                .is_some_and(|folder| settings::was_notified(folder, &quest.id))
    };
    for quest in page
        .quests
        .iter()
        .filter(|quest| quest.is_runnable(now) && !should_skip_done(quest) && !quest.has_program())
    {
        state.log(
            app,
            LogLevel::Warn,
            format!(
                "Skipped \"{}\" — Discord does not publish which program it uses.",
                quest.game_name
            ),
        );
    }
    let mut queue: Vec<Quest> = page
        .quests
        .iter()
        .filter(|quest| {
            quest.is_runnable(now)
                && quest.task != QuestTask::AchievementInActivity
                && !should_skip_done(quest)
                && quest.has_program()
        })
        .filter(|quest| quest.task.is_video())
        .cloned()
        .collect();
    let rest: Vec<Quest> = page
        .quests
        .iter()
        .filter(|quest| quest.is_runnable(now) && !should_skip_done(quest) && quest.has_program())
        .filter(|quest| !quest.task.is_video())
        .cloned()
        .collect();
    queue.extend(runnable_order(&rest, now));
    let Some(first) = queue.first().cloned() else {
        state.log(app, LogLevel::Info, "Auto-Pilot found nothing to run right now.");
        return None;
    };
    state.log(
        app,
        LogLevel::Info,
        format!("Auto-Pilot: {} quest{} to run, starting with \"{}\".", queue.len(), if queue.len() == 1 { "" } else { "s" }, first.game_name),
    );
    Some(Plan { quest: first, auto_pilot: true, settings })
}
async fn drive(
    app: &AppHandle,
    state: &DiscordQuestsState,
    plan: &Plan,
    cancel: &Arc<AtomicBool>,
    paused: &Arc<AtomicBool>,
    finished_games: &mut Vec<String>,
) -> (QuestOutcome, Option<String>) {
    let Some(token) = settings::token() else {
        return (QuestOutcome::Failed, Some("No Discord token is set. Open Set up token first.".into()));
    };
    let api = match DiscordApi::new(token) {
        Ok(api) => api,
        Err(error) => return (QuestOutcome::Failed, Some(error.message)),
    };
    let run = Run { app, state, api: &api, plan, cancel, paused };
    let now = unix_seconds();
    let mut game_list = GameList::default();
    game_list.ensure(&api, now as u64).await;
    if run.cancelled() {
        return (QuestOutcome::Cancelled, Some("Stopped.".into()));
    }
    let (mut queue, access) = queue_for(&api, &mut game_list, plan, now).await;
    if run.cancelled() {
        return (QuestOutcome::Cancelled, Some("Stopped.".into()));
    }
    let mut current = plan.quest.clone();
    with_artwork(&mut current, &game_list);
    for quest in &mut queue {
        with_artwork(quest, &game_list);
    }
    state.with_session(|session| {
        session.begin(current.clone(), queue.iter().map(QueueItem::of).collect(), plan.auto_pilot, now);
    });
    run.log(
        LogLevel::Info,
        format!("Started \"{}\" — {}.", current.game_name, current.task.method().badge()),
    );
    if access.is_restricted(now) {
        run.log(
            LogLevel::Warn,
            "Discord is limiting what this account is offered; some quests may not appear until the date the page shows.",
        );
    }
    state.emit_status(app);
    loop {
        let step = run.run_quest(&current, &mut game_list).await;
        match step {
            Step::Cancelled => return (QuestOutcome::Cancelled, Some("Stopped.".to_string())),
            Step::Fatal(error) => {
                state.with_session(|session| session.fail(error.clone()));
                let note = format!("\"{}\" did not finish. {}", current.game_name, error);
                return (QuestOutcome::Failed, Some(note));
            }
            Step::Failed(error) => {
                state.with_session(|session| session.fail(error.clone()));
                if plan.auto_pilot && !queue.is_empty() {
                    run.log(
                        LogLevel::Error,
                        format!("\"{}\" did not finish: {} Moving on to the next quest.", current.game_name, error),
                    );
                    let next = queue.remove(0);
                    state.with_session(|session| {
                        session.skip_to_next(next.clone(), queue.iter().map(QueueItem::of).collect(), unix_seconds());
                    });
                    state.emit_status(app);
                    run.log(LogLevel::Info, format!("Next: \"{}\".", next.game_name));
                    if run.wait(BETWEEN_QUESTS_SECONDS).await.is_err() {
                        return (QuestOutcome::Cancelled, Some("Stopped.".into()));
                    }
                    current = next;
                    continue;
                }
                let note = format!("\"{}\" did not finish. {}", current.game_name, error);
                return (QuestOutcome::Failed, Some(note));
            }
            Step::Done => {
                run.log(
                    LogLevel::Info,
                    format!("\"{}\" finished — claim the reward from its card, or in Discord.", current.game_name),
                );
                record_completion_notice(plan, &current, finished_games);
                if queue.is_empty() {
                    let note = Some(format!("\"{}\" was the last quest.", current.game_name));
                    return (QuestOutcome::Completed, note);
                }
                let next = queue.remove(0);
                state.with_session(|session| {
                    session.next(next.clone(), queue.iter().map(QueueItem::of).collect(), unix_seconds());
                });
                state.emit_status(app);
                run.log(LogLevel::Info, format!("Next: \"{}\".", next.game_name));
                if run.wait(BETWEEN_QUESTS_SECONDS).await.is_err() {
                    return (QuestOutcome::Cancelled, Some("Stopped.".into()));
                }
                current = next;
            }
        }
    }
}
impl Run<'_> {
    fn log(&self, level: LogLevel, text: impl Into<String>) {
        self.state.log(self.app, level, text);
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
    fn paused(&self) -> bool {
        super::is_paused(self.paused)
    }
    /// Waits, but not through a stop: every sleep here is interruptible.
    async fn wait(&self, seconds: u64) -> Result<(), ()> {
        let until = std::time::Instant::now() + Duration::from_secs(seconds.max(1));
        while std::time::Instant::now() < until {
            if self.cancelled() {
                return Err(());
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        if self.cancelled() { Err(()) } else { Ok(()) }
    }
    fn emit_progress(&self, quest_id: &str) {
        let snapshot = self.state.snapshot();
        let _ = self.app.emit(
            PROGRESS_EVENT,
            &ProgressEvent {
                quest_id: quest_id.to_string(),
                progress_seconds: snapshot.progress_seconds,
                target_seconds: snapshot.target_seconds,
                fraction: snapshot.fraction,
                eta_seconds: snapshot.eta_seconds,
                at: unix_seconds(),
            },
        );
    }
    async fn run_quest(&self, quest: &Quest, game_list: &mut GameList) -> Step {
        if self.cancelled() {
            return Step::Cancelled;
        }
        // The two video quests need nothing but Discord's API; everything else
        // needs something running here.
        if quest.task.is_video() {
            return self.run_video(quest).await;
        }
        match quest.task.method() {
            QuestMethod::GameProcess => self.run_with_process(quest, game_list).await,
            QuestMethod::DiscordActivity => self.run_heartbeat_only(quest).await,
            _ => Step::Failed(format!("{} quests cannot be finished from a PC.", quest.task.label())),
        }
    }
    /// A video quest: a timestamp every few seconds. No process, no Discord
    /// client, no game — and always the desktop client's telemetry, which is the
    /// only shape Discord answers: with a phone's it answers 404, which is what
    /// left a live session posting nothing for minutes.
    async fn run_video(&self, quest: &Quest) -> Step {
        if quest.target_seconds <= 0 {
            return Step::Failed("Discord did not say how long this video is.".into());
        }

        self.log(
            LogLevel::Info,
            format!(
                "Watching{}; {} left.",
                if quest.task == QuestTask::WatchVideoOnMobile {
                    " the mobile-only video from here"
                } else {
                    ""
                },
                human_duration(quest.remaining_seconds())
            ),
        );
        let since = quest.enrolled_at.unwrap_or_else(unix_seconds);
        loop {
            if self.cancelled() {
                return Step::Cancelled;
            }
            if self.paused() {
                if self.wait(1).await.is_err() {
                    return Step::Cancelled;
                }
                continue;
            }
            // Discord counts real time, so the timestamp is how long the quest
            // has been accepted for; it never goes backwards.
            let elapsed = (unix_seconds() - since).max(quest.progress_seconds);
            let timestamp = elapsed.min(quest.target_seconds);
            let terminal = timestamp >= quest.target_seconds;
            // The answer itself says when Discord counts the quest finished.
            let counted = match self.api.video_progress(&quest.id, timestamp).await {
                Ok(counted) => counted,
                Err(error) => match self.retry(&error).await {
                    Some(step) => return step,
                    None => continue,
                },
            };
            self.state.with_session(|session| session.progress(timestamp, quest.target_seconds));
            self.emit_progress(&quest.id);
            if counted {
                self.log(LogLevel::Info, "Discord counts the quest as finished.");
                return Step::Done;
            }
            if terminal {
                self.log(LogLevel::Info, "The whole video is counted; waiting for Discord to confirm it.");
                match self.confirm(&quest.id).await {
                    Confirm::Cancelled => return Step::Cancelled,
                    Confirm::Confirmed(fresh) => {
                        self.state.with_session(|session| session.progress(fresh.progress_seconds, fresh.target_seconds));
                        return Step::Done;
                    }
                    Confirm::NotYet => {
                        self.log(
                            LogLevel::Warn,
                            "Discord has not marked it done yet. It usually catches up within a few minutes.",
                        );
                        return Step::Done;
                    }
                }
            }
            if self.wait(u64::from(self.plan.settings.video_interval_seconds)).await.is_err() {
                return Step::Cancelled;
            }
        }
    }
    /// A quest Discord counts while an activity runs: it needs the activity in a
    /// voice channel, which only the user can join.
    async fn run_heartbeat_only(&self, quest: &Quest) -> Step {
        self.log(
            LogLevel::Warn,
            "Discord counts an activity quest only while it runs in a voice channel. Join one in Discord with an activity started; this session watches for the result.",
        );
        self.watch_loop(quest, None).await
    }
    /// A game or stream quest: a process Discord recognises. Discord's own
    /// client is what counts the time — it sees the process and reports it —
    /// so Discord must be running, and there is no request of ours to make.
    async fn run_with_process(&self, quest: &Quest, game_list: &mut GameList) -> Step {
        if ipc::discord_process().is_none() {
            return Step::Failed(
                "Discord is not running. A game quest is counted by Discord's own client, which has to see the game — open Discord and start it again.".into(),
            );
        }
        let Some(executable) = resolve_executable(self.api, game_list, quest).await else {
            return Step::Failed(
                "Discord did not say which executable to look for, and its game list has no answer either.".into(),
            );
        };
        let Some(target) = spoof::build_target(&quest.application_id, &quest.game_name, Some(&executable)) else {
            return Step::Failed(format!("The executable name Discord gave ({executable}) cannot be used."));
        };
        if spoof::process_running(&target.file_name()) {
            self.log(
                LogLevel::Warn,
                format!(
                    "{} is already running. If that is the real game, close it so Discord counts this one.",
                    target.file_name()
                ),
            );
        }
        if self.cancelled() {
            return Step::Cancelled;
        }
        let mut dummy = match DummyProcess::start(target.clone()) {
            Ok(dummy) => dummy,
            Err(error) => return Step::Failed(error),
        };
        self.log(
            LogLevel::Info,
            format!(
                "\"{}\" is running as {} (PID {}), with a real window off every screen — that is what Discord's detection looks for. It needs about half a minute to notice it, then counts the time itself.",
                target.game_name,
                target.file_name(),
                dummy.pid()
            ),
        );
        let pid = dummy.pid();
        let mut presence = self.start_presence(quest, pid).await;
        let step = self.watch_loop(quest, Some(&mut dummy)).await;
        if let Some(presence) = presence.as_mut() {
            let _ = presence.clear_activity(pid).await;
        }
        drop(presence);
        drop(dummy);
        self.log(LogLevel::Info, format!("{} stopped.", target.file_name()));
        step
    }
    /// Watches the quest Discord's client is counting. Nothing is posted: the
    /// route a heartbeat once used (`/quests/{id}/heartbeat`) no longer exists,
    /// and the client reports the playtime over its own connection. `dummy` is
    /// checked so a helper that died is never reported as a game being played.
    async fn watch_loop(&self, quest: &Quest, mut dummy: Option<&mut DummyProcess>) -> Step {
        let interval = u64::from(self.plan.settings.heartbeat_interval_seconds.max(10));
        let mut counted_something = quest.progress_seconds > 0;
        let mut discord_was_there = true;
        // Two clocks, because a session can otherwise run all day at 0%: how long
        // Discord has been counting nothing, and how long the quest has run.
        let mut since_counted = std::time::Instant::now();
        let mut since_started = std::time::Instant::now();
        let mut last_uncounted_log: Option<std::time::Instant> = None;
        let mut last_counted = quest.progress_seconds;
        let mut target = quest.target_seconds.max(0);
        // A target of zero means Discord said nothing: the cap alone decides.
        let hard_limit = std::time::Duration::from_secs(
            u64::try_from(target).unwrap_or(0) + OVERTIME_SECONDS,
        );
        loop {
            if self.cancelled() {
                return Step::Cancelled;
            }
            if self.paused() {
                // A pause counts nothing, so it must not count against the clocks.
                since_counted = std::time::Instant::now();
                since_started = std::time::Instant::now();
                if self.wait(1).await.is_err() {
                    return Step::Cancelled;
                }
                continue;
            }
            if let Some(dummy) = dummy.as_mut()
                && !dummy.alive()
            {
                return Step::Failed(format!(
                    "The fake {} process ended on its own. A virus scanner may be holding it; allow MYLE's data folder.",
                    dummy.file_name()
                ));
            }
            // Nothing counts once Discord is gone: its client is what reports the
            // playtime, so a session that lost it would otherwise look stuck.
            let there = ipc::discord_process().is_some();
            if discord_was_there && !there {
                self.log(
                    LogLevel::Warn,
                    "Discord is no longer running, so nothing is counting this quest. Open it again to carry on.",
                );
            }
            if !there {
                since_counted = std::time::Instant::now();
            }
            discord_was_there = there;
            if let Some(fresh) = refresh(self.api, &quest.id).await {
                if fresh.target_seconds > 0 {
                    target = fresh.target_seconds;
                }
                self.state.with_session(|session| session.progress(fresh.progress_seconds, fresh.target_seconds));
                self.emit_progress(&quest.id);
                let reached = fresh.target_seconds > 0 && fresh.progress_seconds >= fresh.target_seconds;
                if fresh.completed || reached {
                    if !fresh.completed {
                        self.log(LogLevel::Info, "The whole time is counted; waiting for Discord to confirm it.");
                        let _ = self.confirm(&quest.id).await;
                    }
                    return Step::Done;
                }
                if fresh.progress_seconds > 0 {
                    counted_something = true;
                } else if !counted_something
                    && there
                    && since_started.elapsed() >= std::time::Duration::from_secs(45)
                    && last_uncounted_log.is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(60))
                {
                    last_uncounted_log = Some(std::time::Instant::now());
                    self.log(
                        LogLevel::Warn,
                        "Discord has counted none of it yet. It has to see the process: keep Discord open and in the foreground for a moment.",
                    );
                }
                if fresh.progress_seconds > last_counted {
                    last_counted = fresh.progress_seconds;
                    since_counted = std::time::Instant::now();
                }
            }
            // Discord has to see the game for anything to count. Ten minutes of
            // nothing means it does not, and an endless 0% session is no help.
            if since_counted.elapsed() >= std::time::Duration::from_secs(STALL_SECONDS) {
                return Step::Failed(format!(
                    "Discord has not counted any of this quest for {} minutes. It has to see the game's window: keep Discord open and in front for a few seconds, then start it again.",
                    STALL_SECONDS / 60
                ));
            }
            if since_started.elapsed() >= hard_limit {
                return Step::Failed(format!(
                    "This quest has run for {} minutes and Discord still counts {} of {}. Stopping here instead of running all day: check that the game it looks for is the one playing.",
                    hard_limit.as_secs() / 60,
                    human_duration(last_counted),
                    human_duration(target)
                ));
            }
            if self.wait(interval).await.is_err() {
                return Step::Cancelled;
            }
        }
    }
    /// Whether Discord has marked a quest done yet, for up to a minute.
    async fn confirm(&self, quest_id: &str) -> Confirm {
        let until = std::time::Instant::now() + Duration::from_secs(CONFIRM_SECONDS);
        while std::time::Instant::now() < until {
            match refresh(self.api, quest_id).await {
                Some(fresh) if fresh.completed => return Confirm::Confirmed(Box::new(fresh)),
                Some(fresh) => {
                    self.state.with_session(|session| session.progress(fresh.progress_seconds, fresh.target_seconds));
                }
                None => {}
            }
            if self.wait(5).await.is_err() {
                return Confirm::Cancelled;
            }
        }
        Confirm::NotYet
    }
    /// What to do about a refused request: a refused token ends the run,
    /// anything else is logged and tried again after the wait Discord asked for.
    /// `Some(step)` means the run cannot go on.
    async fn retry(&self, error: &ApiError) -> Option<Step> {
        if error.unauthorized {
            // Discord answers 401 both for a dead token and for a call it will
            // not serve: ask who we are before telling the user to re-paste.
            let alive = self.api.account().await.is_ok();
            let reason = if alive {
                format!("{} The token itself still works, so Discord is refusing that particular call.", error.message)
            } else {
                format!("{} Paste a fresh token in the Discord Quests page.", error.message)
            };
            self.log(LogLevel::Error, reason.clone());
            return Some(if alive { Step::Failed(reason) } else { Step::Fatal(reason) });
        }
        let seconds = retry_after(error);
        self.log(LogLevel::Warn, format!("{} Trying again in {seconds}s.", error.message));
        if self.wait(seconds).await.is_err() {
            return Some(Step::Cancelled);
        }
        None
    }
    /// Rich Presence, when the user asked for it and Discord's client answers.
    async fn start_presence(&self, quest: &Quest, pid: u32) -> Option<DiscordIpc> {
        if self.cancelled() || !self.plan.settings.rich_presence || quest.application_id.is_empty() {
            return None;
        }
        match ipc::connect(&quest.application_id).await {
            Ok(mut presence) => {
                if self.cancelled() {
                    return None;
                }
                match presence.set_activity(pid, Some(&quest.game_name), Some(&quest.quest_name)).await {
                    Ok(()) => {
                        self.log(LogLevel::Info, "Rich Presence is on.");
                        Some(presence)
                    }
                    Err(error) => {
                        self.log(LogLevel::Warn, format!("Rich Presence could not be set: {error}"));
                        None
                    }
                }
            }
            Err(error) => {
                self.log(LogLevel::Warn, format!("Rich Presence is unavailable: {error}"));
                None
            }
        }
    }
}
/// Whether Discord has marked a quest done yet.
enum Confirm {
    Confirmed(Box<Quest>),
    NotYet,
    Cancelled,
}
/// What waits behind the chosen quest, when Auto-Pilot is on: the runnable
/// quests in the order the engine takes them, without the one that is running.
async fn queue_for(
    api: &DiscordApi,
    game_list: &mut GameList,
    plan: &Plan,
    now: i64,
) -> (Vec<Quest>, QuestAccess) {
    if !plan.auto_pilot {
        return (Vec::new(), QuestAccess::default());
    }
    let Ok(page) = api.quests(now).await else {
        return (Vec::new(), QuestAccess::default());
    };
    let mut quests = page.quests;
    super::commands::fill_details_with(api, game_list, &mut quests, now).await;
    quests.retain(|quest| quest.has_program());
    let queue = queue_after(&quests, &plan.quest.id, now)
        .iter()
        .filter_map(|item| quests.iter().find(|quest| quest.id == item.quest_id).cloned())
        .collect();
    (queue, page.access)
}
/// The executable Discord watches for, from the quest's own resolved details,
/// Discord's detectable list, or the application endpoint. Returns `None` when
/// Discord publishes no executable for this game (never guesses from its title).
async fn resolve_executable(api: &DiscordApi, game_list: &mut GameList, quest: &Quest) -> Option<String> {
    if let Some(executable) = quest.executable.as_deref().map(str::trim).filter(|name| !name.is_empty()) {
        return Some(executable.to_string());
    }
    game_list.ensure(api, unix_seconds() as u64).await;
    if let Some(game) = game_list.find(&quest.application_id, &quest.game_name)
        && let Some(executable) = games::pick_executable(game)
    {
        return Some(executable.name.clone());
    }
    if let Ok(items) = api.applications_public(std::slice::from_ref(&quest.application_id)).await {
        for item in items {
            let Some(game) = games::from_node(&item) else {
                continue;
            };
            if game.id == quest.application_id
                && let Some(executable) = games::pick_executable(&game)
            {
                return Some(executable.name.clone());
            }
        }
    }
    None
}
async fn refresh(api: &DiscordApi, quest_id: &str) -> Option<Quest> {
    api.quests(unix_seconds())
        .await
        .ok()?
        .quests
        .into_iter()
        .find(|quest| quest.id == quest_id)
}
/// How long a refused request waits before it is tried again.
fn retry_after(error: &ApiError) -> u64 {
    match error.retry_after {
        Some(seconds) if seconds > 0.0 => (seconds.ceil() as u64).clamp(1, 120),
        _ => 10,
    }
}
/// Adds a quest to the session's corner notice when the user asked to be told.
fn record_completion_notice(plan: &Plan, quest: &Quest, finished_games: &mut Vec<String>) {
    if !plan.settings.notify_on_complete {
        return;
    }
    if let Ok(folder) = settings::folder() {
        if settings::was_notified(&folder, &quest.id) {
            return;
        }
        settings::mark_notified(&folder, &quest.id);
    }
    finished_games.push(quest.game_name.clone());
}
/// "6 minutes", "1 hour 20 minutes", for a log line rather than a bar.
fn human_duration(seconds: i64) -> String {
    if seconds <= 0 {
        return "a moment".into();
    }
    if seconds < 60 {
        return format!("{seconds}s");
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return if minutes == 1 { "1 minute".into() } else { format!("{minutes} minutes") };
    }
    let hours = minutes / 60;
    let rest = minutes % 60;
    let hours = if hours == 1 { "1 hour".to_string() } else { format!("{hours} hours") };
    if rest == 0 { hours } else { format!("{hours} {rest} minutes") }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_refused_request_waits_for_what_discord_asked_and_never_absurdly_long() {
        let limited = ApiError { status: Some(429), message: "rate limited".into(), captcha: false, retry_after: Some(4.2), unauthorized: false };
        assert_eq!(retry_after(&limited), 5);
        let other = ApiError { status: Some(500), message: "server".into(), captcha: false, retry_after: None, unauthorized: false };
        assert_eq!(retry_after(&other), 10);
        let long = ApiError { retry_after: Some(9_999.0), ..other.clone() };
        assert_eq!(retry_after(&long), 120);
        let negative = ApiError { retry_after: Some(-1.0), ..other };
        assert_eq!(retry_after(&negative), 10);
    }
    #[test]
    fn a_duration_reads_as_words() {
        assert_eq!(human_duration(0), "a moment");
        assert_eq!(human_duration(45), "45s");
        assert_eq!(human_duration(60), "1 minute");
        assert_eq!(human_duration(360), "6 minutes");
        assert_eq!(human_duration(3600), "1 hour");
        assert_eq!(human_duration(4800), "1 hour 20 minutes");
    }
    #[test]
    fn the_events_are_the_names_the_page_listens_for() {
        assert_eq!(STATUS_EVENT, "discord-quests://status");
        assert_eq!(PROGRESS_EVENT, "discord-quests://progress");
        assert_eq!(LOG_EVENT, "discord-quests://log");
    }
}
