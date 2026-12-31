//! One pipe to a Discord that runs on this PC: the questions, each with its
//! own answer, and what Discord tells by itself. Several questions can be on
//! their way at once, so a slow answer holds up nothing else, and a no is an
//! answer like any other. Only a pipe that ends is the end.
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;

/// Discord's own limit is far below this.
const LARGEST: usize = 1 << 20;
const PATIENCE: Duration = Duration::from_secs(8);
/// The kinds of frames.
const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

pub(super) trait Pipe: AsyncRead + AsyncWrite + Send + Unpin + 'static {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> Pipe for T {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    /// The pipe has ended, or something else than Discord is behind it.
    Gone,
    /// Discord ended it, by its number for why.
    Closed(i64),
    /// Discord says no to this one thing, by its number for why.
    Refused(i64),
    /// No answer in time. The pipe may well be fine.
    Slow,
}
/// Something Discord tells by itself.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Event {
    pub(super) name: String,
    pub(super) data: Value,
}

type Answer = Result<Value, Failure>;
#[derive(Default)]
struct Waiting {
    questions: HashMap<u64, oneshot::Sender<Answer>>,
    ended: Option<Failure>,
}
fn lock(waiting: &Mutex<Waiting>) -> MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(|p| p.into_inner())
}

/// Ends the two tasks of the pipe with the last of its users.
struct Tasks([AbortHandle; 2]);
impl Drop for Tasks {
    fn drop(&mut self) {
        self.0.iter().for_each(AbortHandle::abort);
    }
}
#[derive(Clone)]
pub(super) struct Rpc {
    out: mpsc::UnboundedSender<(u32, Vec<u8>)>,
    waiting: Arc<Mutex<Waiting>>,
    next: Arc<AtomicU64>,
    _tasks: Arc<Tasks>,
}
impl Rpc {
    /// Says which application this is, and waits until Discord knows it. Gives what Discord says of itself: who is signed in.
    pub(super) async fn open(pipe: impl Pipe, application: &str) -> Result<(Self, mpsc::UnboundedReceiver<Event>, Value), Failure> {
        let (reader, writer) = tokio::io::split(pipe);
        let (out, frames) = mpsc::unbounded_channel();
        let (tell, mut events) = mpsc::unbounded_channel();
        let waiting = Arc::<Mutex<Waiting>>::default();
        let tasks = Tasks([
            tokio::spawn(read(reader, waiting.clone(), out.clone(), tell)).abort_handle(),
            tokio::spawn(write(writer, frames, waiting.clone())).abort_handle(),
        ]);
        let rpc = Self { out, waiting, next: Arc::default(), _tasks: Arc::new(tasks) };
        rpc.send(HANDSHAKE, &json!({ "v": 1, "client_id": application }));
        let ready = async {
            loop {
                match events.recv().await {
                    Some(Event { name, data }) if name == "READY" => return Ok(data),
                    Some(Event { name, data }) if name == "ERROR" => return Err(Failure::Refused(number(&data))),
                    Some(_) => {}
                    None => return Err(rpc.ended()),
                }
            }
        };
        let ready = tokio::time::timeout(PATIENCE, ready).await.unwrap_or(Err(Failure::Slow))?;
        Ok((rpc, events, ready))
    }
    pub(super) fn ended(&self) -> Failure {
        lock(&self.waiting).ended.unwrap_or(Failure::Gone)
    }
    fn send(&self, kind: u32, what: &Value) {
        // Without anybody to write it, the pipe has ended, and every question is told so.
        let _ = self.out.send((kind, what.to_string().into_bytes()));
    }
    /// On its way as soon as this is called, in the order of the calls. The answer may be left alone.
    pub(super) fn ask(&self, command: &str, arguments: Value) -> impl Future<Output = Answer> + Send + 'static {
        self.question(json!({ "cmd": command, "args": arguments }), PATIENCE)
    }
    /// The same, for a question that the user answers.
    pub(super) fn ask_user(&self, command: &str, arguments: Value, patience: Duration) -> impl Future<Output = Answer> + Send + 'static {
        self.question(json!({ "cmd": command, "args": arguments }), patience)
    }
    pub(super) fn subscribe(&self, event: &str, arguments: Value) -> impl Future<Output = Answer> + Send + 'static {
        self.question(json!({ "cmd": "SUBSCRIBE", "evt": event, "args": arguments }), PATIENCE)
    }
    pub(super) fn unsubscribe(&self, event: &str, arguments: Value) -> impl Future<Output = Answer> + Send + 'static {
        self.question(json!({ "cmd": "UNSUBSCRIBE", "evt": event, "args": arguments }), PATIENCE)
    }
    fn question(&self, mut question: Value, patience: Duration) -> impl Future<Output = Answer> + Send + 'static {
        let nonce = self.next.fetch_add(1, Ordering::Relaxed);
        question["nonce"] = json!(nonce.to_string());
        let (tell, told) = oneshot::channel();
        let mut waiting = lock(&self.waiting);
        let ended = waiting.ended;
        if ended.is_none() {
            waiting.questions.insert(nonce, tell);
        }
        drop(waiting);
        self.send(FRAME, &question);
        let all = self.waiting.clone();
        async move {
            if let Some(ended) = ended {
                return Err(ended);
            }
            match tokio::time::timeout(patience, told).await {
                Ok(answer) => answer.unwrap_or(Err(Failure::Gone)),
                Err(_) => {
                    lock(&all).questions.remove(&nonce);
                    Err(Failure::Slow)
                }
            }
        }
    }
}
/// Discord's number for what is wrong, without its words: they can repeat what was sent.
fn number(data: &Value) -> i64 {
    data["code"].as_i64().unwrap_or(1000)
}

async fn read(mut pipe: impl AsyncRead + Unpin, waiting: Arc<Mutex<Waiting>>, out: mpsc::UnboundedSender<(u32, Vec<u8>)>, tell: mpsc::UnboundedSender<Event>) {
    let why = loop {
        let Some((kind, bytes)) = frame(&mut pipe).await else { break Failure::Gone };
        match kind {
            PING => drop(out.send((PONG, bytes))),
            PONG => {}
            CLOSE => break serde_json::from_slice(&bytes).map_or(Failure::Gone, |why| Failure::Closed(number(&why))),
            FRAME => {
                let Ok(mut said) = serde_json::from_slice::<Value>(&bytes) else { break Failure::Gone };
                let (event, data) = (said["evt"].as_str().unwrap_or_default().to_owned(), said["data"].take());
                match said["nonce"].as_str() {
                    Some(nonce) => {
                        let question = nonce.parse().ok().and_then(|nonce: u64| lock(&waiting).questions.remove(&nonce));
                        if let Some(question) = question {
                            let _ = question.send(if event == "ERROR" { Err(Failure::Refused(number(&data))) } else { Ok(data) });
                        }
                    }
                    None => drop(tell.send(Event { name: event, data })),
                }
            }
            _ => break Failure::Gone,
        }
    };
    end(&waiting, why);
}
async fn write(mut pipe: impl AsyncWrite + Unpin, mut frames: mpsc::UnboundedReceiver<(u32, Vec<u8>)>, waiting: Arc<Mutex<Waiting>>) {
    while let Some((kind, bytes)) = frames.recv().await {
        let mut frame = Vec::with_capacity(8 + bytes.len());
        frame.extend(kind.to_le_bytes());
        frame.extend((bytes.len() as u32).to_le_bytes());
        frame.extend(bytes);
        let written = async { pipe.write_all(&frame).await.is_ok() && pipe.flush().await.is_ok() };
        if !tokio::time::timeout(PATIENCE, written).await.unwrap_or(false) {
            break;
        }
    }
    end(&waiting, Failure::Gone);
}
fn end(waiting: &Mutex<Waiting>, why: Failure) {
    let mut waiting = lock(waiting);
    let why = *waiting.ended.get_or_insert(why);
    for (_, question) in waiting.questions.drain() {
        let _ = question.send(Err(why));
    }
}
/// `None`: the pipe has ended, or sends something that is no frame.
async fn frame(pipe: &mut (impl AsyncRead + Unpin)) -> Option<(u32, Vec<u8>)> {
    let kind = pipe.read_u32_le().await.ok()?;
    let length = pipe.read_u32_le().await.ok()? as usize;
    if length > LARGEST {
        return None;
    }
    let mut bytes = vec![0; length];
    pipe.read_exact(&mut bytes).await.ok()?;
    Some((kind, bytes))
}

/// The other side of the pipe, for tests.
#[cfg(test)]
pub(super) mod peer {
    use tokio::io::DuplexStream;
    use super::*;

    pub(in super::super) struct Peer(pub(in super::super) DuplexStream);
    impl Peer {
        pub(in super::super) fn pair() -> (DuplexStream, Self) {
            let (ours, theirs) = tokio::io::duplex(1 << 16);
            (ours, Self(theirs))
        }
        /// `None`: MYLE has let go of the pipe.
        pub(in super::super) async fn hear(&mut self) -> Option<Value> {
            let (kind, bytes) = frame(&mut self.0).await?;
            let mut said: Value = serde_json::from_slice(&bytes).unwrap();
            if kind == HANDSHAKE {
                said["cmd"] = json!("HANDSHAKE");
            }
            Some(said)
        }
        pub(in super::super) async fn raw(&mut self, kind: u32, bytes: &[u8]) {
            let mut frame = kind.to_le_bytes().to_vec();
            frame.extend((bytes.len() as u32).to_le_bytes());
            frame.extend(bytes);
            let _ = self.0.write_all(&frame).await;
        }
        async fn say(&mut self, what: Value) {
            self.raw(FRAME, what.to_string().as_bytes()).await;
        }
        pub(in super::super) async fn tell(&mut self, event: &str, data: Value) {
            self.say(json!({ "cmd": "DISPATCH", "evt": event, "data": data })).await;
        }
        pub(in super::super) async fn answer(&mut self, question: &Value, data: Value) {
            self.say(json!({ "cmd": question["cmd"], "nonce": question["nonce"], "data": data })).await;
        }
        pub(in super::super) async fn refuse(&mut self, question: &Value, code: i64) {
            self.say(json!({ "cmd": question["cmd"], "nonce": question["nonce"], "evt": "ERROR", "data": { "code": code, "message": "said back: a secret" } })).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::peer::Peer;
    use super::*;

    async fn opened() -> (Rpc, mpsc::UnboundedReceiver<Event>, Peer) {
        let (ours, mut peer) = Peer::pair();
        let open = tokio::spawn(Rpc::open(ours, "42"));
        assert_eq!(peer.hear().await.unwrap(), json!({ "v": 1, "client_id": "42", "cmd": "HANDSHAKE" }));
        peer.tell("READY", json!({ "user": { "id": "1" } })).await;
        let (rpc, events, ready) = open.await.unwrap().unwrap();
        assert_eq!(ready["user"]["id"], "1");
        (rpc, events, peer)
    }

    #[tokio::test]
    async fn every_question_gets_its_own_answer_in_any_order() {
        let (rpc, mut events, mut peer) = opened().await;
        let (first, second) = (rpc.ask("A", json!({})), rpc.ask("B", json!({ "x": 1 })));
        let (a, b) = (peer.hear().await.unwrap(), peer.hear().await.unwrap());
        assert_eq!((&a["cmd"], &b["cmd"], &b["args"]), (&json!("A"), &json!("B"), &json!({ "x": 1 })), "they go out in the order of the calls");
        peer.tell("SPEAKING_START", json!({ "user_id": "2" })).await;
        peer.answer(&b, json!("b")).await;
        assert_eq!(second.await, Ok(json!("b")), "the first one is still on its way");
        assert_eq!(events.recv().await.unwrap(), Event { name: "SPEAKING_START".into(), data: json!({ "user_id": "2" }) });
        peer.refuse(&a, 4006).await;
        assert_eq!(first.await, Err(Failure::Refused(4006)));
        // A no is no end.
        let third = rpc.subscribe("C", json!({}));
        let c = peer.hear().await.unwrap();
        assert_eq!((&c["cmd"], &c["evt"]), (&json!("SUBSCRIBE"), &json!("C")));
        peer.answer(&c, Value::Null).await;
        assert_eq!(third.await, Ok(Value::Null));
    }
    #[tokio::test]
    async fn a_ping_is_answered_and_a_strange_answer_left_alone() {
        let (rpc, _events, mut peer) = opened().await;
        peer.raw(PING, b"are you there").await;
        assert_eq!(frame(&mut peer.0).await, Some((PONG, b"are you there".to_vec())));
        peer.answer(&json!({ "cmd": "A", "nonce": "999" }), Value::Null).await;
        let asked = rpc.ask("A", json!({}));
        let a = peer.hear().await.unwrap();
        peer.answer(&a, json!(1)).await;
        assert_eq!(asked.await, Ok(json!(1)));
    }
    #[tokio::test(start_paused = true)]
    async fn a_question_that_is_not_answered_ends_by_itself() {
        let (rpc, _events, mut peer) = opened().await;
        assert_eq!(rpc.ask("A", json!({})).await, Err(Failure::Slow));
        let late = peer.hear().await.unwrap();
        peer.answer(&late, Value::Null).await;
        let asked = rpc.ask("B", json!({}));
        let b = peer.hear().await.unwrap();
        peer.answer(&b, json!(2)).await;
        assert_eq!(asked.await, Ok(json!(2)), "and the pipe is as good as before");
    }
    #[tokio::test]
    async fn when_the_pipe_ends_every_question_is_told_why() {
        let (rpc, mut events, mut peer) = opened().await;
        let asked = rpc.ask("A", json!({}));
        peer.raw(CLOSE, br#"{"code":4003,"message":"revoked"}"#).await;
        assert_eq!(asked.await, Err(Failure::Closed(4003)));
        assert_eq!(rpc.ask("B", json!({})).await, Err(Failure::Closed(4003)));
        assert_eq!(events.recv().await, None);
        assert_eq!(rpc.ended(), Failure::Closed(4003));

        let (rpc, _events, peer) = opened().await;
        let asked = rpc.ask("A", json!({}));
        drop(peer);
        assert_eq!(asked.await, Err(Failure::Gone));
    }
    #[tokio::test]
    async fn an_application_discord_does_not_know_is_refused_at_the_door() {
        let (ours, mut peer) = Peer::pair();
        let open = tokio::spawn(Rpc::open(ours, "0"));
        peer.hear().await.unwrap();
        peer.raw(CLOSE, br#"{"code":4000,"message":"Invalid Client ID"}"#).await;
        assert_eq!(open.await.unwrap().err(), Some(Failure::Closed(4000)));
    }
    #[tokio::test]
    async fn a_frame_that_is_too_large_is_not_even_read() {
        let (mut theirs, mut ours) = tokio::io::duplex(64);
        theirs.write_all(&[1, 0, 0, 0, 0, 0, 0, 0xFF]).await.unwrap();
        assert_eq!(frame(&mut ours).await, None);
    }
    #[tokio::test]
    async fn the_pipe_is_let_go_of_with_the_last_of_its_users() {
        let (rpc, events, mut peer) = opened().await;
        let other = rpc.clone();
        drop((rpc, events));
        drop(other.ask("A", json!({})));
        assert_eq!(peer.hear().await.unwrap()["cmd"], "A", "asked, and the answer left alone");
        drop(other);
        assert_eq!(peer.hear().await, None);
    }
}
