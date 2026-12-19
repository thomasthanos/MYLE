//! One explicitly approved uninstall queue. This pipe can only run the
//! existing validated vendor operations and the queue's automatic cleanup.
use super::{elevated, steam_cleanup, vendor};
use crate::elevated_pipe::{self, Helper, Session};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const HELPER: Helper = Helper {
    flag: "--uninstall-queue-helper",
    pipe_prefix: r"\\.\pipe\myle-uninstall-queue-",
    what: "administrator uninstall queue",
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    apps: Vec<String>,
    auto_cleanup: bool,
    restore_point: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
enum Request {
    Begin(Plan),
    RestorePoint,
    Vendor { app: String, request: vendor::Request },
    Steam { app: String, request: steam_cleanup::Request },
    Cleanup { app: String, request: elevated::Request },
}

#[derive(Deserialize, Serialize)]
enum Reply {
    Ready,
    Vendor(i32),
    Steam,
    Cleanup(elevated::Reply),
}

type Answer = Result<Reply, String>;
const BAD_REPLY: &str = "The administrator uninstall queue gave an unexpected answer.";

/// Kept by the native batch command, including between items. No session is
/// cached, and a declined prompt or lost helper is never reopened in this queue.
pub(super) struct Approval {
    plan: Plan,
    session: Option<Result<Session, String>>,
    app: Option<String>,
}

impl Approval {
    pub(super) fn new(apps: Vec<String>, auto_cleanup: bool, restore_point: bool) -> Self {
        Self { plan: Plan { apps, auto_cleanup, restore_point }, session: None, app: None }
    }

    pub(super) fn select(&mut self, app: &str) {
        self.app = Some(app.to_owned());
    }

    #[cfg(test)]
    pub(super) fn requested(&self) -> bool {
        self.session.is_some()
    }

    async fn connect(&mut self) -> Result<&mut Session, String> {
        if self.session.is_none() {
            self.session = Some(async {
                let mut session = Session::start_lifetime(&HELPER).await?;
                match session.ask::<_, Answer>(&Request::Begin(self.plan.clone())).await
                    .map_err(|error| error.to_string())?? {
                    Reply::Ready => Ok(session),
                    _ => Err(BAD_REPLY.into()),
                }
            }.await);
        }
        self.session.as_mut().expect("queue connection was attempted").as_mut().map_err(|e| e.clone())
    }

    pub(super) async fn ensure(&mut self) -> Result<(), String> {
        self.connect().await.map(|_| ())
    }

    async fn ask(&mut self, request: Request) -> Answer {
        if serde_json::to_vec(&request).map_err(|error| error.to_string())?.len() as u64 >= elevated_pipe::MAX_REQUEST {
            return Err("The request is too large for the administrator uninstall queue.".into());
        }
        match self.connect().await?.ask(&request).await {
            Ok(reply) => reply,
            Err(error) => {
                let message = format!("The administrator uninstall queue closed: {error}");
                self.session = Some(Err(message.clone()));
                Err(message)
            }
        }
    }

    pub(super) async fn vendor(&mut self, request: vendor::Request) -> Result<i32, String> {
        let app = self.current()?;
        match self.ask(Request::Vendor { app, request }).await {
            Ok(Reply::Vendor(code)) => Ok(code),
            Ok(_) => Err(BAD_REPLY.into()),
            Err(error) if error == elevated_pipe::DECLINED => Ok(crate::apps::process::ERROR_CANCELLED),
            Err(error) => Err(error),
        }
    }

    pub(super) async fn steam(&mut self, request: steam_cleanup::Request) -> Result<(), String> {
        let app = self.current()?;
        match self.ask(Request::Steam { app, request }).await? {
            Reply::Steam => Ok(()),
            _ => Err(BAD_REPLY.into()),
        }
    }

    pub(super) async fn cleanup(&mut self, request: &elevated::Request) -> Result<elevated::Reply, String> {
        let app = self.current()?;
        match self.ask(Request::Cleanup { app, request: request.clone() }).await? {
            Reply::Cleanup(reply) => Ok(reply),
            _ => Err(BAD_REPLY.into()),
        }
    }

    pub(super) async fn restore_point(&mut self) -> Result<(), String> {
        match self.ask(Request::RestorePoint).await? {
            Reply::Cleanup(elevated::Reply::RestorePoint { point }) => super::restore_point_result(point),
            _ => Err(BAD_REPLY.into()),
        }
    }

    fn current(&self) -> Result<String, String> {
        self.app.clone().ok_or_else(|| "No application is selected in the uninstall queue.".into())
    }
}

#[derive(Default)]
struct Scope {
    plan: Option<Plan>,
    started: HashSet<String>,
}

impl Scope {
    fn begin(&mut self, plan: Plan) -> Answer {
        let unique: HashSet<_> = plan.apps.iter().collect();
        if self.plan.is_some() || plan.apps.is_empty() || plan.apps.len() > 100 || unique.len() != plan.apps.len()
            || plan.apps.iter().any(|id| id.len() > 2048 || !valid_id(id)) {
            return Err("Invalid administrator uninstall queue.".into());
        }
        self.plan = Some(plan);
        Ok(Reply::Ready)
    }

    fn contains(&self, app: &str) -> bool {
        self.plan.as_ref().is_some_and(|plan| plan.apps.iter().any(|id| id == app))
    }

    fn start(&mut self, app: String, matches: bool) -> Result<(), String> {
        if !matches || !self.contains(&app) || !self.started.insert(app) {
            return Err("This uninstall was not approved for the active queue.".into());
        }
        Ok(())
    }

    fn take_restore_point(&mut self) -> bool {
        self.plan.as_mut().is_some_and(|plan| std::mem::take(&mut plan.restore_point))
    }

    fn can_cleanup(&self, app: &str, request: &elevated::Request) -> bool {
        self.contains(app) && self.plan.as_ref().is_some_and(|plan| plan.auto_cleanup)
            && matches!(request,
                elevated::Request::DeleteKey { .. } | elevated::Request::DeleteValue { .. }
                | elevated::Request::DeletePath { .. } | elevated::Request::DeleteOnRestart { .. }
                | elevated::Request::DeleteService { .. } | elevated::Request::DeleteTask { .. }
                | elevated::Request::RemoveFirewallRule { .. })
    }

    fn handle(&mut self, request: Request, pid: u32, account: &str) -> Answer {
        match request {
            Request::Begin(plan) => self.begin(plan),
            Request::RestorePoint if self.take_restore_point() => Ok(Reply::Cleanup(elevated::handle(
                elevated::Request::RestorePoint { turn_on: false }, Some(account),
            ))),
            Request::Vendor { app, request } => {
                let matches = request.matches_queue_app(&app);
                self.start(app, matches)?;
                vendor::handle(request, pid).map(Reply::Vendor)
            }
            Request::Steam { app, request } => {
                let matches = request.matches_queue_app(&app);
                self.start(app, matches)?;
                steam_cleanup::remove_machine_registration(request).map(|()| Reply::Steam)
            }
            Request::Cleanup { app, request } if self.can_cleanup(&app, &request) =>
                Ok(Reply::Cleanup(elevated::handle(request, Some(account)))),
            _ => Err("This action was not approved for the active queue.".into()),
        }
    }
}

fn valid_id(id: &str) -> bool {
    id.rsplit_once(':').is_some_and(|(name, hash)| !name.is_empty() && hash.len() == 64
        && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

pub(super) fn run_helper() -> Option<i32> {
    let args = elevated_pipe::helper_args(&HELPER)?;
    let result = elevated_pipe::parse_serve_args(&HELPER, &args).and_then(|(pipe, pid)| {
        let mut scope = Scope::default();
        serve_queue(&pipe, pid, |request, account| scope.handle(request, pid, account))
    });
    Some(if result.is_ok() { 0 } else { 2 })
}

fn serve_queue(pipe: &str, pid: u32, handle: impl FnMut(Request, &str) -> Answer) -> Result<(), String> {
    // The batch's pipe owns the lifetime. A vendor UI or unelevated item
    // may run longer than the standalone cleanup approval window.
    elevated_pipe::serve_lifetime(&HELPER, pipe, pid, handle, || Err("Invalid administrator uninstall request.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uninstall::inventory::{UNINSTALL, View};

    fn app(name: &str) -> String {
        format!("desktop:Machine:Registry64:{}\\{name}:{}", UNINSTALL.to_lowercase(), "a".repeat(64))
    }

    fn plan(auto_cleanup: bool) -> Plan {
        Plan { apps: vec![app("first"), app("second")], auto_cleanup, restore_point: true }
    }

    #[test]
    fn a_queue_binds_each_privileged_uninstaller_to_the_initial_selection() {
        let mut scope = Scope::default();
        let first = app("first");
        let second = app("second");
        let request = vendor::Request::Registered { leaf: "first".into(), view: View::Registry64, expected: first.clone() };
        assert!(scope.start(first.clone(), true).is_err());
        assert!(matches!(scope.begin(plan(true)), Ok(Reply::Ready)));
        assert!(scope.begin(Plan { apps: vec![app("third")], ..plan(true) }).is_err());
        assert!(scope.start(app("third"), true).is_err());
        assert!(scope.start(second.clone(), request.matches_queue_app(&second)).is_err());
        assert!(scope.start(first.clone(), request.matches_queue_app(&first)).is_ok());
        assert!(scope.start(first, true).is_err());
        assert!(scope.start(second, true).is_ok());
    }

    #[test]
    fn cleanup_can_only_use_the_confirmed_queue_options() {
        let delete = elevated::Request::DeleteTask { path: "\\Example".into(), job_id: "job".into() };
        let restore = elevated::Request::CreateTask { path: "\\Example".into(), file: "backup.xml".into() };
        let mut scope = Scope::default();
        scope.begin(plan(true)).unwrap();
        assert!(scope.take_restore_point());
        assert!(!scope.take_restore_point());
        assert!(scope.can_cleanup(&app("first"), &delete));
        assert!(!scope.can_cleanup(&app("third"), &delete));
        assert!(!scope.can_cleanup(&app("first"), &restore));
        let mut review_only = Scope::default();
        review_only.begin(plan(false)).unwrap();
        assert!(!review_only.can_cleanup(&app("first"), &delete));
    }

    #[tokio::test]
    async fn a_declined_or_disconnected_queue_never_reopens_a_prompt() {
        for error in [elevated_pipe::DECLINED, "The uninstall helper closed."] {
            let mut approval = Approval::new(plan(true).apps, true, false);
            assert!(!approval.requested());
            approval.session = Some(Err(error.into()));
            for name in ["first", "second"] {
                approval.select(&app(name));
                assert_eq!(approval.ensure().await, Err(error.into()));
                assert_eq!(approval.cleanup(&elevated::Request::DeleteTask {
                    path: "\\Example".into(), job_id: "job".into(),
                }).await, Err(error.into()));
            }
        }
    }

    #[test]
    #[ignore = "holds the real Windows queue pipe open for over five minutes"]
    fn a_live_queue_keeps_one_connection_past_the_cleanup_window() {
        use crate::elevated_pipe::tests::{connect_to, runtime};
        use tokio::net::windows::named_pipe::ServerOptions;

        runtime().block_on(async {
            let pipe = format!("{}{}", HELPER.pipe_prefix, uuid::Uuid::new_v4().simple());
            let mut options = ServerOptions::new();
            options.first_pipe_instance(true).reject_remote_clients(true);
            let server = elevated_pipe::create_private(&options, &pipe).unwrap();
            let helper = std::thread::spawn(move || {
                let mut scope = Scope::default();
                serve_queue(&pipe, std::process::id(), |request, _| match request {
                    Request::Begin(plan) => scope.begin(plan),
                    Request::Cleanup { app, request } if scope.can_cleanup(&app, &request) =>
                        Ok(Reply::Cleanup(elevated::Reply::Done)),
                    _ => Err("Unexpected test request.".into()),
                }).unwrap();
            });
            let mut session = connect_to(server).await;
            let begin = tokio::time::timeout(std::time::Duration::from_secs(5), session.ask::<_, Answer>(&Request::Begin(plan(true))))
                .await.unwrap().unwrap().unwrap();
            assert!(matches!(begin, Reply::Ready));
            let mut approval = Approval::new(plan(true).apps, true, false);
            approval.session = Some(Ok(session));
            let request = elevated::Request::DeleteTask { path: "\\Example".into(), job_id: "job".into() };
            approval.select(&app("first"));
            let first = tokio::time::timeout(std::time::Duration::from_secs(5), approval.cleanup(&request)).await.unwrap();
            assert!(matches!(first, Ok(elevated::Reply::Done)));
            eprintln!("First item answered; waiting 301 seconds on the same connection.");
            tokio::time::sleep(std::time::Duration::from_secs(301)).await;
            approval.select(&app("second"));
            let second = tokio::time::timeout(std::time::Duration::from_secs(5), approval.cleanup(&request)).await.unwrap();
            assert!(matches!(second, Ok(elevated::Reply::Done)));
            eprintln!("Second item answered on the original connection.");
            drop(approval);
            let ended = tokio::task::spawn_blocking(move || helper.join().unwrap());
            tokio::time::timeout(std::time::Duration::from_secs(5), ended).await.unwrap().unwrap();
        });
    }
}
