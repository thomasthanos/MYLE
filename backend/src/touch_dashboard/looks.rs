//! What the PC does, for MYLE's own page: while that asks every second, and no
//! longer. The dashboard's page has its feed.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use myle_sensors::{Kind, Sensors, Shown};

/// When the page does not ask any more, nothing is read for it.
const STILL_ASKS: Duration = Duration::from_secs(4);
/// For whoever asks once: so long the first look at each part may take.
const FIRST_LOOK: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub(super) struct Looks(Arc<Mutex<Option<(Sensors, Instant)>>>);
impl Looks {
    pub(super) fn now(&self, kinds: &[Kind]) -> Vec<Shown> {
        let mut looks = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let (sensors, asked) = looks.get_or_insert_with(|| {
            let looks = self.0.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(STILL_ASKS / 2).await;
                    let mut looks = looks.lock().unwrap_or_else(|p| p.into_inner());
                    looks.take_if(|(_, asked)| asked.elapsed() > STILL_ASKS);
                    if looks.is_none() {
                        return;
                    }
                }
            });
            (Sensors::default(), Instant::now())
        });
        sensors.want(kinds);
        *asked = Instant::now();
        sensors.now()
    }
    /// Which devices there are. It may wait for a moment, so not from the UI thread.
    pub(super) fn devices(&self, kinds: &[Kind]) -> Vec<(Kind, String)> {
        let until = Instant::now() + FIRST_LOOK;
        loop {
            let found: Vec<_> = self.now(kinds).into_iter().map(|shown| (shown.device.kind, shown.device.id)).collect();
            if kinds.iter().all(|kind| found.iter().any(|(one, _)| one == kind)) || Instant::now() >= until {
                return found;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
