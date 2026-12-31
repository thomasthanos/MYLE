//! What only an administrator may read. It runs in MYLE Sensors alone
//! (`service`), and nothing from outside reaches it: it is not told what to
//! read, and says the same to everybody it speaks to.
mod intel;
pub(crate) mod line;
mod pawnio;

use std::time::{Duration, Instant};
use crate::model::Reason;
use crate::wire::Heat;
use intel::Intel;

/// Before another try, where the driver is not there or says no.
const TRY_AGAIN: Duration = Duration::from_secs(10);

/// The processor, or why it does not answer, and when it was tried last.
#[derive(Default)]
pub(crate) struct Reader(Option<(Result<Intel, Reason>, Instant)>);
impl Reader {
    pub(crate) fn heat(&mut self) -> Result<Heat, Reason> {
        self.0.take_if(|(cpu, tried)| cpu.is_err() && tried.elapsed() >= TRY_AGAIN);
        let (cpu, tried) = self.0.get_or_insert_with(|| (Intel::open(), Instant::now()));
        let heat = cpu.as_ref().map_err(|reason| *reason)?.heat();
        // One that answered and does not any more is opened anew a little later: its driver may have been changed meanwhile.
        if let Err(reason) = heat {
            (*cpu, *tried) = (Err(reason), Instant::now());
        }
        heat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_why_there_is_nothing_and_does_not_try_all_the_time() {
        // Without an administrator's rights the driver answers nobody. With them it may.
        let mut reader = Reader::default();
        match reader.heat() {
            Ok(heat) => assert!(heat.package.is_some() || heat.hottest().is_some()),
            Err(reason) => {
                assert!(matches!(reason, Reason::DriverMissing | Reason::NotSupported), "{reason:?}");
                let tried = |reader: &Reader| reader.0.as_ref().unwrap().1;
                let first = tried(&reader);
                assert_eq!((reader.heat(), tried(&reader)), (Err(reason), first));
                reader.0.as_mut().unwrap().1 = first.checked_sub(TRY_AGAIN).unwrap();
                assert_eq!(reader.heat(), Err(reason));
                assert!(tried(&reader) >= first, "after a while it is tried again");
            }
        }
    }
}
