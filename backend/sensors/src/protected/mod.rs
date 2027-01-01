//! What only an administrator may read. It runs in MYLE Sensors alone
//! (`service`), and nothing from outside reaches it: it is not told what to
//! read, and says the same to everybody it speaks to.
mod intel;
pub(crate) mod line;
mod nct6687;
mod pawnio;
mod spd5118;
mod turns;

use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use crate::model::Reason;
use crate::wire::{Board, Memory, Round};
use intel::Intel;
use nct6687::Chip;
use pawnio::Module;
use spd5118::Modules;
use turns::Turns;

/// Before another try, where the driver is not there or does not answer any more.
const TRY_AGAIN: Duration = Duration::from_secs(10);
const BOARD_EVERY: Duration = Duration::from_secs(1);
const MEMORY_EVERY: Duration = Duration::from_secs(5);
/// Others read the same chips. Whoever keeps one for longer than this is not waited for.
const PATIENCE: Duration = Duration::from_millis(300);
/// The first round is waited for a little, so that whoever listens has everything at once.
const FIRST: Duration = Duration::from_millis(500);

/// Something that is opened when it is first asked, and anew a while after it stopped answering.
struct Kept<T> {
    open: fn() -> Result<T, Reason>,
    /// It, or why there is none, and since when.
    now: Option<(Result<T, Reason>, Instant)>,
}
impl<T> Kept<T> {
    fn new(open: fn() -> Result<T, Reason>) -> Self {
        Self { open, now: None }
    }
    fn ask<A>(&mut self, look: impl FnOnce(&T) -> Result<A, Reason>) -> Result<A, Reason> {
        // Another chip than the one it is for stays another chip.
        self.now.take_if(|(it, since)| matches!(it, Err(reason) if *reason != Reason::NotSupported) && since.elapsed() >= TRY_AGAIN);
        let (it, since) = self.now.get_or_insert_with(|| ((self.open)(), Instant::now()));
        let answer = look(it.as_ref().map_err(|reason| *reason)?);
        if let Err(reason) = answer {
            // Its driver may have been changed meanwhile.
            (*it, *since) = (Err(reason), Instant::now());
        }
        answer
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
/// What may have to wait for others, on a thread of its own: nobody waits for it.
struct Aside<T> {
    every: Duration,
    asked: Option<Instant>,
    ask: SyncSender<()>,
    said: Arc<Mutex<Option<(Instant, T)>>>,
}
impl<T: Clone + Send + 'static> Aside<T> {
    /// `look`: `None` is nothing new.
    fn new(every: Duration, look: impl FnOnce() -> Box<dyn FnMut() -> Option<T>> + Send + 'static) -> Self {
        let (ask, asked) = sync_channel(1);
        let said = Arc::<Mutex<_>>::default();
        let says = said.clone();
        std::thread::spawn(move || {
            let mut look = look();
            for () in asked {
                if let Some(answer) = look() {
                    *lock(&says) = Some((Instant::now(), answer));
                }
            }
        });
        Self { every, asked: None, ask, said }
    }
    /// What it said last, if that is not long ago, and it is asked again if it is time.
    fn now(&mut self) -> Option<T> {
        // A little early is on time: a round is a second, more or less.
        if self.asked.is_none_or(|at| at.elapsed() + Duration::from_millis(200) >= self.every) {
            self.asked = Some(Instant::now());
            // Full: it has not answered the last time yet.
            let _ = self.ask.try_send(());
        }
        let old = self.every * 2 + Duration::from_secs(2);
        lock(&self.said).as_ref().filter(|(at, _)| at.elapsed() < old).map(|(_, said)| said.clone())
    }
}

pub(crate) struct Reader {
    cpu: Kept<Intel>,
    board: Aside<Result<Board, Reason>>,
    memory: Aside<Result<Memory, Reason>>,
}
impl Default for Reader {
    fn default() -> Self {
        Self { cpu: Kept::new(Intel::open), board: Aside::new(BOARD_EVERY, || Box::new(board())), memory: Aside::new(MEMORY_EVERY, || Box::new(memory())) }
    }
}
impl Reader {
    pub(crate) fn round(&mut self) -> Round {
        let until = if self.board.asked.is_none() { Instant::now() + FIRST } else { Instant::now() };
        // These two are at work while the processor is read.
        self.board.now();
        self.memory.now();
        let cpu = Some(self.cpu.ask(Intel::heat));
        loop {
            let round = Round { cpu: cpu.clone(), board: self.board.now(), memory: self.memory.now() };
            if (round.board.is_some() && round.memory.is_some()) || Instant::now() >= until {
                return round;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
fn board() -> impl FnMut() -> Option<Result<Board, Reason>> {
    let turns = Turns::of(turns::BOARD);
    let mut chip = Kept::new(|| Chip::find(Module::load(pawnio::BOARD)?));
    move || {
        // Without the agreement of the others it is not touched.
        let Some(turns) = &turns else { return Some(Err(Reason::Failed)) };
        let _turn = turns.take(PATIENCE)?;
        Some(chip.ask(|chip| {
            let board = Board { fans: chip.fans(), degrees: chip.degrees() };
            if board.fans.iter().all(Option::is_none) { Err(Reason::Failed) } else { Ok(board) }
        }))
    }
}
fn memory() -> impl FnMut() -> Option<Result<Memory, Reason>> {
    let turns = Turns::of(turns::MEMORY);
    let mut modules = Kept::new(|| Modules::find(Module::load(pawnio::MEMORY)?));
    move || {
        let Some(turns) = &turns else { return Some(Err(Reason::Failed)) };
        let _turn = turns.take(PATIENCE)?;
        Some(modules.ask(|modules| Ok(Memory { limit: modules.limit(), modules: modules.degrees() })))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use super::*;

    #[test]
    fn it_says_why_there_is_nothing() {
        // Without an administrator's rights the driver answers nobody. With them it may.
        let mut reader = Reader::default();
        for _ in 0..2 {
            let Round { cpu, board, memory } = reader.round();
            for said in [cpu.map(Result::err), board.map(Result::err), memory.map(Result::err)] {
                assert!(matches!(said, Some(Some(Reason::DriverMissing | Reason::NotSupported) | None)), "all of it at once, and every time: {said:?}");
            }
        }
    }
    #[test]
    fn the_first_round_does_not_wait_for_ever() {
        let slow = |wait: Duration| {
            move || {
                let look: Box<dyn FnMut() -> Option<Result<Board, Reason>>> = Box::new(move || {
                    std::thread::sleep(wait);
                    Some(Ok(Board::default()))
                });
                look
            }
        };
        let reader = |wait: Duration| Reader {
            cpu: Kept::new(|| Err(Reason::NotSupported)),
            board: Aside::new(BOARD_EVERY, slow(wait)),
            memory: Aside::new(MEMORY_EVERY, || Box::new(|| Some(Err(Reason::NotSupported)))),
        };
        let timed = |reader: &mut Reader| {
            let began = Instant::now();
            (reader.round(), began.elapsed())
        };
        let (round, took) = timed(&mut reader(Duration::from_millis(60)));
        assert!(round.board.is_some() && round.memory.is_some() && took < FIRST, "{took:?}");
        let mut stuck = reader(Duration::from_secs(3));
        let (round, took) = timed(&mut stuck);
        assert!(round.board.is_none() && round.memory.is_some() && took >= FIRST && took < FIRST * 2, "{took:?}");
        let (round, took) = timed(&mut stuck);
        assert!(round.board.is_none() && took < FIRST / 2, "only the first: {took:?}");
    }
    #[test]
    fn what_stops_answering_is_opened_anew_after_a_while() {
        thread_local!(static OPENED: Cell<u32> = const { Cell::new(0) });
        let opened = || OPENED.with(Cell::get);
        let mut kept = Kept::new(|| {
            OPENED.with(|count| count.set(count.get() + 1));
            if OPENED.with(Cell::get) == 3 { Err(Reason::NotSupported) } else { Ok(7) }
        });
        let later = |kept: &mut Kept<i32>| kept.now.as_mut().unwrap().1 = Instant::now().checked_sub(TRY_AGAIN).unwrap();
        assert_eq!((kept.ask(|it| Ok(*it)), kept.ask(|it| Ok(it + 1)), opened()), (Ok(7), Ok(8), 1));
        assert_eq!(kept.ask(|_| Err::<(), _>(Reason::Failed)), Err(Reason::Failed));
        assert_eq!((kept.ask(|it| Ok(*it)), opened()), (Err(Reason::Failed), 1), "not at once");
        later(&mut kept);
        assert_eq!((kept.ask(|it| Ok(*it)), opened()), (Ok(7), 2));
        kept.ask(|_| Err::<(), _>(Reason::Failed)).unwrap_err();
        later(&mut kept);
        assert_eq!((kept.ask(|it| Ok(*it)), opened()), (Err(Reason::NotSupported), 3));
        later(&mut kept);
        assert_eq!((kept.ask(|it| Ok(*it)), opened()), (Err(Reason::NotSupported), 3), "that will not change");
    }
    #[test]
    fn nobody_waits_for_what_waits_itself() {
        let (go, waits) = std::sync::mpsc::channel::<Option<u32>>();
        let mut aside = Aside::new(Duration::from_millis(200), move || Box::new(move || waits.recv().ok().flatten()));
        let began = Instant::now();
        assert_eq!((aside.now(), aside.now()), (None, None));
        assert!(began.elapsed() < Duration::from_millis(100));
        go.send(Some(7)).unwrap();
        let soon = |aside: &mut Aside<u32>, what: Option<u32>| (0..200).any(|_| aside.now() == what || { std::thread::sleep(Duration::from_millis(5)); false });
        assert!(soon(&mut aside, Some(7)));
        go.send(None).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(aside.now(), Some(7), "nothing new is no news");
        lock(&aside.said).as_mut().unwrap().0 = Instant::now().checked_sub(Duration::from_secs(3)).unwrap();
        assert_eq!(aside.now(), None, "but that was long ago");
    }
}
