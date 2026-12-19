//! The session's own state, kept apart from the engine so every transition can
//! be tested without a network or a process: which quest is running, whether it
//! is paused, what waits behind it, and what the page is told.
use super::models::{QueueItem, Quest, QuestMethod, QuestOutcome, RunState, SessionSnapshot};
use super::parser::ratio;
/// What the engine is doing, from the page's point of view.
#[derive(Default)]
pub struct Session {
    auto_pilot: bool,
    quest: Option<Quest>,
    method: Option<QuestMethod>,
    started_at: Option<i64>,
    paused: bool,
    progress_seconds: i64,
    target_seconds: i64,
    queue: Vec<QueueItem>,
    completed: u32,
    stopped_reason: Option<String>,
    last_error: Option<String>,
}
impl Session {
    /// Starts a session on `quest`, with what waits behind it.
    pub fn begin(&mut self, quest: Quest, queue: Vec<QueueItem>, auto_pilot: bool, now: i64) {
        self.auto_pilot = auto_pilot;
        self.paused = false;
        self.completed = 0;
        self.stopped_reason = None;
        self.last_error = None;
        self.enter(quest, queue, now);
    }
    /// Moves on to the next quest of a session, counting the one that finished.
    pub fn next(&mut self, quest: Quest, queue: Vec<QueueItem>, now: i64) {
        self.completed = self.completed.saturating_add(1);
        self.paused = false;
        self.enter(quest, queue, now);
    }
    /// Moves on to the next quest after the current one failed, without counting it as finished.
    pub fn skip_to_next(&mut self, quest: Quest, queue: Vec<QueueItem>, now: i64) {
        self.paused = false;
        self.enter(quest, queue, now);
    }
    fn enter(&mut self, quest: Quest, queue: Vec<QueueItem>, now: i64) {
        self.method = Some(quest.task.method());
        self.target_seconds = quest.target_seconds;
        self.progress_seconds = quest.progress_seconds;
        self.started_at = Some(now);
        self.quest = Some(quest);
        self.queue = queue;
    }
    /// Where the running quest has got to.
    pub fn progress(&mut self, seconds: i64, target: i64) {
        self.progress_seconds = seconds.max(0);
        if target > 0 {
            self.target_seconds = target;
        }
        if let Some(quest) = self.quest.as_mut() {
            quest.progress_seconds = self.progress_seconds;
            if target > 0 {
                quest.target_seconds = target;
            }
            quest.progress_ratio = ratio(self.progress_seconds, self.target_seconds);
        }
    }
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused && self.quest.is_some();
    }
    pub fn set_auto_pilot(&mut self, on: bool) {
        self.auto_pilot = on;
    }
    /// The engine stopped: no quest is running any more.
    pub fn stop(&mut self, reason: Option<String>) {
        self.stopped_reason = reason;
        self.quest = None;
        self.method = None;
        self.queue.clear();
        self.paused = false;
        self.started_at = None;
        self.progress_seconds = 0;
        self.target_seconds = 0;
    }
    /// A quest failed: it is not a session end, so the reason is kept as the error.
    pub fn fail(&mut self, error: String) {
        self.last_error = Some(error);
    }
    /// The reason the last run ended, for the page's last line.
    pub fn note_outcome(&mut self, outcome: QuestOutcome, note: Option<String>) {
        if outcome != QuestOutcome::Completed {
            self.stopped_reason = note;
        }
    }
    pub fn snapshot(&self) -> SessionSnapshot {
        let state = self.quest.as_ref().map(|_| if self.paused { RunState::Paused } else { RunState::Running });
        let remaining = self.target_seconds - self.progress_seconds;
        SessionSnapshot {
            state,
            auto_pilot: self.auto_pilot,
            quest: self.quest.clone(),
            method: self.method,
            started_at: self.started_at,
            progress_seconds: self.progress_seconds,
            target_seconds: self.target_seconds,
            fraction: ratio(self.progress_seconds, self.target_seconds),
            // Only what Discord still wants, and only while it is running.
            eta_seconds: (state == Some(RunState::Running) && self.target_seconds > 0 && remaining > 0).then_some(remaining),
            queue: self.queue.clone(),
            completed: self.completed,
            stopped_reason: self.stopped_reason.clone(),
            last_error: self.last_error.clone(),
        }
    }
}
/// The quests that can run now, in the order the engine should take them: the
/// one that expires soonest first, and among those the one nearest to done.
pub fn runnable_order(quests: &[Quest], now: i64) -> Vec<Quest> {
    let mut runnable: Vec<Quest> = quests.iter().filter(|quest| quest.is_runnable(now)).cloned().collect();
    runnable.sort_by(|left, right| {
        left.expires_at
            .unwrap_or(i64::MAX)
            .cmp(&right.expires_at.unwrap_or(i64::MAX))
            .then_with(|| right.progress_ratio.total_cmp(&left.progress_ratio))
    });
    runnable
}
/// What waits behind the current quest: the runnable ones, in queue order,
/// without the quest that is running.
pub fn queue_after(quests: &[Quest], current_id: &str, now: i64) -> Vec<QueueItem> {
    runnable_order(quests, now)
        .iter()
        .filter(|quest| quest.id != current_id)
        .map(QueueItem::of)
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord_quests::models::{
        QuestStatus, QuestTask, Reward, TASK_PLAY_ACTIVITY, TASK_PLAY_ON_DESKTOP, TASK_WATCH_VIDEO,
        TASK_WATCH_VIDEO_ON_MOBILE,
    };
    use crate::discord_quests::test_support::now_seconds;
    fn quest(id: &str, task: QuestTask, enrolled: bool, target: i64, progress: i64, expires_at: Option<i64>) -> Quest {
        Quest {
            id: id.into(),
            application_id: "app".into(),
            game_name: format!("Game {id}"),
            quest_name: format!("Quest {id}"),
            task,
            task_raw: match task {
                QuestTask::WatchVideo => TASK_WATCH_VIDEO,
                QuestTask::WatchVideoOnMobile => TASK_WATCH_VIDEO_ON_MOBILE,
                QuestTask::PlayActivity => TASK_PLAY_ACTIVITY,
                _ => TASK_PLAY_ON_DESKTOP,
            }
            .into(),
            target_seconds: target,
            progress_seconds: progress,
            enrolled,
            completed: false,
            claimed: false,
            enrolled_at: enrolled.then_some(1),
            expires_at,
            reward: Reward::default(),
            image_url: None,
            icon_url: None,
            executable: None,
            status: if enrolled { QuestStatus::InProgress } else { QuestStatus::Available },
            progress_ratio: ratio(progress, target),
        }
    }
    const NOW: i64 = 1_795_639_134;
    #[test]
    fn the_queue_takes_what_expires_first_and_leaves_out_what_cannot_run() {
        let mut quests = vec![
            quest("1", QuestTask::WatchVideo, true, 300, 300, Some(NOW + 9000)),
            quest("2", QuestTask::WatchVideo, true, 300, 10, Some(NOW + 60)),
            quest("3", QuestTask::WatchVideo, true, 300, 10, None),
            quest("4", QuestTask::WatchVideo, false, 300, 0, Some(NOW + 10)),
            quest("5", QuestTask::PlayOnXbox, true, 300, 0, Some(NOW + 10)),
            quest("6", QuestTask::WatchVideo, true, 300, 0, Some(NOW - 1)),
            quest("7", QuestTask::WatchVideo, true, 300, 200, Some(NOW + 90)),
        ];
        // Discord has marked the done one complete; progress alone does not hide it.
        quests[0].completed = true;
        let ordered = runnable_order(&quests, NOW);
        let ids: Vec<&str> = ordered.iter().map(|quest| quest.id.as_str()).collect();
        assert_eq!(ids, vec!["2", "7", "3"], "soonest expiry first, then nearest to done, and never the console one");
    }
    #[test]
    fn the_queue_behind_a_quest_leaves_that_quest_out() {
        let quests = vec![
            quest("1", QuestTask::WatchVideo, true, 300, 0, Some(NOW + 60)),
            quest("2", QuestTask::WatchVideo, true, 300, 0, Some(NOW + 90)),
        ];
        let queue = queue_after(&quests, "1", NOW);
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].quest_id, "2");
        assert_eq!(queue[0].game_name, "Game 2");
    }
    #[test]
    fn a_session_runs_pauses_and_resumes() {
        let mut session = Session::default();
        assert!(session.snapshot().quest.is_none());
        assert_eq!(session.snapshot().state, None);
        session.begin(quest("1", QuestTask::WatchVideoOnMobile, true, 600, 120, Some(NOW + 900)), Vec::new(), true, NOW);
        let running = session.snapshot();
        assert_eq!(running.state, Some(RunState::Running));
        assert_eq!(running.method, Some(QuestMethod::MobileVideo));
        assert_eq!(running.fraction, 0.2);
        assert_eq!(running.eta_seconds, Some(480));
        assert!(running.auto_pilot);
        session.set_paused(true);
        let paused = session.snapshot();
        assert_eq!(paused.state, Some(RunState::Paused));
        assert_eq!(paused.eta_seconds, None, "nothing is counted while it waits");
        session.set_paused(false);
        assert_eq!(session.snapshot().state, Some(RunState::Running));
        assert_eq!(session.snapshot().started_at, Some(NOW), "a resume does not restart the clock");
    }
    #[test]
    fn progress_moves_the_bar_and_stops_counting_at_the_target() {
        let mut session = Session::default();
        session.begin(quest("1", QuestTask::WatchVideo, true, 300, 0, None), Vec::new(), false, NOW);
        session.progress(150, 300);
        let half = session.snapshot();
        assert_eq!((half.progress_seconds, half.fraction, half.eta_seconds), (150, 0.5, Some(150)));
        session.progress(300, 300);
        let done = session.snapshot();
        assert_eq!((done.fraction, done.eta_seconds), (1.0, None));
        session.progress(-5, 0);
        assert_eq!(session.snapshot().progress_seconds, 0, "a negative count is not a count");
    }
    #[test]
    fn the_next_quest_counts_the_one_that_finished_and_clears_the_pause() {
        let mut session = Session::default();
        session.begin(quest("1", QuestTask::WatchVideo, true, 300, 0, None), Vec::new(), true, NOW);
        session.set_paused(true);
        session.next(quest("2", QuestTask::WatchVideoOnMobile, true, 600, 0, None), Vec::new(), NOW + 300);
        let snapshot = session.snapshot();
        assert_eq!(snapshot.completed, 1);
        assert_eq!(snapshot.state, Some(RunState::Running), "a new quest is not paused");
        assert_eq!(snapshot.quest.unwrap().id, "2");
        assert_eq!(snapshot.started_at, Some(NOW + 300));
    }
    #[test]
    fn skipping_a_failed_quest_advances_without_counting_it_finished() {
        let mut session = Session::default();
        session.begin(quest("1", QuestTask::PlayOnDesktop, true, 900, 0, None), Vec::new(), true, NOW);
        session.progress(120, 900);
        assert_eq!(session.snapshot().quest.as_ref().unwrap().progress_seconds, 120);
        session.skip_to_next(quest("2", QuestTask::WatchVideo, true, 60, 0, None), Vec::new(), NOW + 60);
        let snapshot = session.snapshot();
        assert_eq!(snapshot.completed, 0);
        assert_eq!(snapshot.quest.unwrap().id, "2");
    }
    #[test]
    fn stopping_leaves_nothing_running_and_keeps_the_reason() {
        let mut session = Session::default();
        let queued = QueueItem { quest_id: "2".into(), game_name: "Game 2".into(), task: QuestTask::WatchVideo, target_seconds: 60, progress_seconds: 0 };
        session.begin(quest("1", QuestTask::WatchVideo, true, 300, 10, None), vec![queued], true, NOW);
        session.stop(Some("Discord's token was refused.".into()));
        let snapshot = session.snapshot();
        assert_eq!(snapshot.state, None);
        assert!(session.snapshot().quest.is_none());
        assert!(snapshot.queue.is_empty());
        assert!(snapshot.auto_pilot, "the switch is not flipped by a stop");
        assert_eq!(snapshot.stopped_reason.as_deref(), Some("Discord's token was refused."));
    }
    #[test]
    fn the_switch_can_move_without_a_running_session() {
        let mut session = Session::default();
        session.set_auto_pilot(true);
        assert!(session.snapshot().auto_pilot);
        session.stop(None);
        assert_eq!(session.snapshot().stopped_reason, None);
    }
    #[test]
    fn an_error_is_kept_separately_from_the_reason_a_session_ended() {
        let mut session = Session::default();
        session.begin(quest("1", QuestTask::WatchVideo, true, 300, 0, None), Vec::new(), false, NOW);
        session.fail("Discord answered 500".into());
        session.note_outcome(QuestOutcome::Failed, Some("Stopped after a failure.".into()));
        let snapshot = session.snapshot();
        assert_eq!(snapshot.last_error.as_deref(), Some("Discord answered 500"));
        assert_eq!(snapshot.stopped_reason.as_deref(), Some("Stopped after a failure."));
        // A completed quest is not reported as a stop.
        let mut second = Session::default();
        second.begin(quest("1", QuestTask::WatchVideo, true, 300, 0, None), Vec::new(), false, NOW);
        second.note_outcome(QuestOutcome::Completed, Some("Finished".into()));
        assert_eq!(second.snapshot().stopped_reason, None);
    }
    #[test]
    fn a_session_starts_at_now_when_it_is_asked_for_seconds() {
        let mut session = Session::default();
        session.begin(quest("1", QuestTask::WatchVideo, true, 300, 0, None), Vec::new(), false, now_seconds() as i64);
        assert_eq!(session.snapshot().started_at, Some(now_seconds() as i64));
    }
}
