//! What MYLE Sensors tells the dashboard. It goes one way only: the service
//! never reads anything, so there is nothing anybody could ask of it.
//!
//! ```text
//! MYLE Sensors 2
//! cpu 100 54 52 - 49          once a second: the limit, the whole chip, and each core
//! fans 1180 0 800             rounds per minute at each place for a fan
//! board 52.5 38 41 - -        °C at each place that the board's chip measures
//! memory 85 2 41.2 4 39.5     the limit, and each module by its slot
//!                             an empty line ends a round
//! cpu ! driver                or why there is no number
//! ```
use crate::model::Reason;

/// Goes up when the two no longer understand each other: then, and only then, it has to be approved anew.
const PROTOCOL: u32 = 2;
/// One that was built to try things out says so. A MYLE that is given to anybody does not take it for the real one, so nobody goes on with it for ever.
const TRIAL: u32 = 1000;
pub(crate) const PIPE: &str = r"\\.\pipe\MYLE Sensors";
const NAME: &str = "MYLE Sensors ";
/// Nothing that is said is longer than this.
pub(crate) const LONGEST_LINE: usize = 4096;
const MOST_CORES: usize = 256;
const MOST_PLACES: usize = 32;

/// How hot the processor is, in °C.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Heat {
    /// Where it slows itself down.
    pub(crate) limit: Option<f32>,
    pub(crate) package: Option<f32>,
    pub(crate) cores: Vec<Option<f32>>,
}
impl Heat {
    pub(crate) fn hottest(&self) -> Option<f32> {
        self.cores.iter().flatten().copied().max_by(f32::total_cmp)
    }
}
/// What the chip on the board says, place by place.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Board {
    /// Rounds per minute. 0: it stands still, or there is none.
    pub(crate) fans: Vec<Option<u16>>,
    pub(crate) degrees: Vec<Option<f32>>,
}
/// How warm the memory is.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Memory {
    /// Where the modules themselves give the alarm.
    pub(crate) limit: Option<f32>,
    /// Each by its slot, counted from 1.
    pub(crate) modules: Vec<(u8, Option<f32>)>,
}
/// Everything that is said at once. `None`: nothing yet, or not lately.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Round {
    pub(crate) cpu: Option<Result<Heat, Reason>>,
    pub(crate) board: Option<Result<Board, Reason>>,
    pub(crate) memory: Option<Result<Memory, Reason>>,
}

/// Only these reasons can come from the service.
const REASONS: [(Reason, &str); 3] = [(Reason::DriverMissing, "driver"), (Reason::NotSupported, "unsupported"), (Reason::Failed, "failed")];

pub(crate) fn greeting() -> String {
    format!("{NAME}{}\n", PROTOCOL + if cfg!(debug_assertions) { TRIAL } else { 0 })
}
/// Whether the first line is of one that is understood. `None`: that is not MYLE Sensors.
pub(crate) fn greets(line: &str) -> Option<bool> {
    let protocol: u32 = line.strip_prefix(NAME)?.trim_end().parse().ok()?;
    Some(protocol == PROTOCOL || (cfg!(debug_assertions) && protocol == PROTOCOL + TRIAL))
}

fn words<T: ToString>(numbers: impl IntoIterator<Item = Option<T>>) -> String {
    numbers.into_iter().map(|number| number.map_or_else(|| "-".into(), |number| number.to_string())).collect::<Vec<_>>().join(" ")
}
fn number<T: std::str::FromStr>(word: &str) -> Option<T> {
    word.parse().ok()
}
/// None that nothing in a PC can have.
fn degrees(word: &str) -> Option<f32> {
    number(word).filter(|degrees| (0.0..=255.0).contains(degrees))
}
impl Round {
    pub(crate) fn text(&self) -> String {
        let mut text = String::new();
        let mut say = |what: &str, words: String| text.push_str(&format!("{what} {words}\n"));
        let why = |reason: &Reason| format!("! {}", REASONS.iter().find(|(known, _)| known == reason).map_or("failed", |(_, word)| word));
        match &self.cpu {
            Some(Ok(heat)) => say("cpu", words([heat.limit, heat.package].into_iter().chain(heat.cores.iter().copied()))),
            Some(Err(reason)) => say("cpu", why(reason)),
            None => {}
        }
        match &self.board {
            Some(Ok(board)) => {
                say("fans", words(board.fans.iter().copied()));
                say("board", words(board.degrees.iter().copied()));
            }
            Some(Err(reason)) => say("board", why(reason)),
            None => {}
        }
        match &self.memory {
            Some(Ok(memory)) => say("memory", words([memory.limit].into_iter().chain(memory.modules.iter().flat_map(|(slot, degrees)| [Some(f32::from(*slot)), *degrees])))),
            Some(Err(reason)) => say("memory", why(reason)),
            None => {}
        }
        text.push('\n');
        text
    }
    /// One more line of it. What makes no sense is no number, and a line of a later version is left out.
    pub(crate) fn take(&mut self, line: &str) {
        let mut words = line.split_whitespace().peekable();
        let what = words.next();
        let why = words.next_if_eq(&"!").map(|_| REASONS.iter().find(|(_, word)| words.peek() == Some(word)).map_or(Reason::Failed, |(reason, _)| *reason));
        match (what, why) {
            (Some("cpu"), Some(why)) => self.cpu = Some(Err(why)),
            (Some("cpu"), None) => {
                let mut degrees = words.map(degrees);
                self.cpu = Some(Ok(Heat { limit: degrees.next().flatten(), package: degrees.next().flatten(), cores: degrees.take(MOST_CORES).collect() }));
            }
            (Some("board"), Some(why)) => self.board = Some(Err(why)),
            (Some("board"), None) => self.board().degrees = words.map(degrees).take(MOST_PLACES).collect(),
            (Some("fans"), None) => self.board().fans = words.map(number).take(MOST_PLACES).collect(),
            (Some("memory"), Some(why)) => self.memory = Some(Err(why)),
            (Some("memory"), None) => {
                let limit = words.next().and_then(degrees);
                let modules = std::iter::from_fn(|| words.next().zip(words.next())).filter_map(|(slot, word)| Some((number(slot)?, degrees(word))));
                self.memory = Some(Ok(Memory { limit, modules: modules.take(MOST_PLACES).collect() }));
            }
            _ => {}
        }
    }
    /// It comes in two lines.
    fn board(&mut self) -> &mut Board {
        if !matches!(self.board, Some(Ok(_))) {
            self.board = Some(Ok(Board::default()));
        }
        match &mut self.board {
            Some(Ok(board)) => board,
            _ => unreachable!("just made"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Round {
        let mut round = Round::default();
        text.lines().for_each(|line| round.take(line));
        round
    }

    #[test]
    fn what_is_said_is_what_is_heard() {
        let heat = Heat { limit: Some(100.0), package: Some(54.0), cores: vec![Some(52.0), None, Some(49.0)] };
        assert_eq!(heat.hottest(), Some(52.0));
        let board = Board { fans: vec![Some(1180), Some(0), None], degrees: vec![Some(52.5), Some(38.0), None] };
        let memory = Memory { limit: Some(85.0), modules: vec![(2, Some(41.25)), (4, None)] };
        let round = Round { cpu: Some(Ok(heat)), board: Some(Ok(board)), memory: Some(Ok(memory)) };
        assert_eq!(round.text(), "cpu 100 54 52 - 49\nfans 1180 0 -\nboard 52.5 38 -\nmemory 85 2 41.25 4 -\n\n");
        assert_eq!(read(&round.text()), round);
        for reason in [Reason::DriverMissing, Reason::NotSupported, Reason::Failed] {
            let none = Round { cpu: Some(Err(reason)), board: Some(Err(reason)), memory: Some(Err(reason)) };
            assert_eq!(read(&none.text()), none);
        }
        assert_eq!((Round::default().text().as_str(), read("\n")), ("\n", Round::default()));
        assert_eq!(Round { cpu: Some(Err(Reason::Waiting)), ..Round::default() }.text(), "cpu ! failed\n\n", "that is none of the service's");
    }
    #[test]
    fn nonsense_is_no_number() {
        assert_eq!(read("cpu 100 999 52 -4 5x").cpu, Some(Ok(Heat { limit: Some(100.0), package: None, cores: vec![Some(52.0), None, None] })));
        assert_eq!(read("board 1e9 NaN inf -3 41").board.unwrap().unwrap().degrees, [None, None, None, None, Some(41.0)]);
        assert_eq!(read("fans 70000 -1 1.5 900").board.unwrap().unwrap().fans, [None, None, None, Some(900)]);
        assert_eq!(read("memory 85 2 41 x 40 4").memory, Some(Ok(Memory { limit: Some(85.0), modules: vec![(2, Some(41.0))] })));
        assert_eq!(read("cpu ! something new").cpu, Some(Err(Reason::Failed)));
        for line in ["", "-", r"C:\Windows", "voltage 12", "!"] {
            assert_eq!(read(line), Round::default(), "{line}");
        }
        let many = " 40".repeat(5000);
        let long = read(&format!("cpu 100 50{many}\nfans{many}\nboard{many}\nmemory 85{many}"));
        assert_eq!(long.cpu.unwrap().unwrap().cores.len(), MOST_CORES);
        let board = long.board.unwrap().unwrap();
        assert_eq!((board.fans.len(), board.degrees.len(), long.memory.unwrap().unwrap().modules.len()), (MOST_PLACES, MOST_PLACES, MOST_PLACES));
    }
    #[test]
    fn it_says_which_language_it_speaks() {
        assert_eq!(greets(greeting().trim_end()), Some(true));
        assert_eq!(greets("MYLE Sensors 2\r"), Some(true), "one that was given to somebody is understood by both");
        assert_eq!((greets("MYLE Sensors 1"), greets("MYLE Sensors 1001"), greets("MYLE Sensors 7")), (Some(false), Some(false), Some(false)));
        assert_eq!(greets("MYLE Sensors 1002"), Some(cfg!(debug_assertions)));
        for other in ["", "MYLE Sensors", "MYLE Sensors x", "HTTP/1.1 200 OK"] {
            assert_eq!(greets(other), None, "{other}");
        }
    }
}
