//! Whether the microphone hears you while you are muted. Only the level that
//! Windows itself measures is read, ten times a second: no sound is taken.
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::core::HSTRING;

const EVERY: Duration = Duration::from_millis(100);
/// A quiet room is far below this, speech above it.
const LOUD: f32 = 0.05;
/// So many of the last moments have to be loud. Whoever talks is loud most of the time, while the keys of a game are
/// one moment each, with a quiet one after it.
const LAST: u32 = 10;
const LOUD_ONES: u32 = 6;
/// Between two words it is still talking.
const PAUSE: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct Speech {
    /// The last moments, the newest in the lowest bit.
    moments: u32,
    last: Option<Instant>,
}
impl Speech {
    /// Whether somebody talks, with this level now.
    fn hears(&mut self, level: f32, now: Instant) -> bool {
        self.moments = (self.moments << 1 | u32::from(level >= LOUD)) & ((1 << LAST) - 1);
        if self.moments.count_ones() >= LOUD_ONES {
            self.last = Some(now);
        }
        self.last.is_some_and(|last| now.duration_since(last) < PAUSE)
    }
}

/// Listens until it is dropped.
pub(super) struct Ear {
    _here: mpsc::Sender<()>,
}
impl Ear {
    /// `device`: the microphone Discord uses, by Windows' name for it; otherwise the one that is for calls. `tell`: talking began, or ended.
    pub(super) fn open(device: Option<String>, tell: impl Fn(bool) + Send + 'static) -> Self {
        let (here, gone) = mpsc::channel::<()>();
        // Without it nothing is said about talking, and all else works.
        let _ = std::thread::Builder::new().name("touch-microphone".into()).spawn(move || {
            // SAFETY: COM begins and ends on this thread, and the meter is gone in between.
            unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                if let Ok(meter) = meter(device) {
                    listen(&gone, &tell, || meter.GetPeakValue().unwrap_or(0.0));
                }
                CoUninitialize();
            }
        });
        Self { _here: here }
    }
}
fn listen(gone: &mpsc::Receiver<()>, tell: &impl Fn(bool), level: impl Fn() -> f32) {
    let (mut speech, mut told) = (Speech::default(), false);
    while gone.recv_timeout(EVERY) == Err(RecvTimeoutError::Timeout) {
        let talks = speech.hears(level(), Instant::now());
        if std::mem::replace(&mut told, talks) != talks {
            tell(talks);
        }
    }
}
/// # Safety
/// COM has begun on this thread.
unsafe fn meter(device: Option<String>) -> windows::core::Result<IAudioMeterInformation> {
    // SAFETY: the caller's promise; everything here may fail and says so.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let chosen: Option<IMMDevice> = device.filter(|device| device != "default").and_then(|device| all.GetDevice(&HSTRING::from(device)).ok());
        let device = match chosen {
            Some(device) => device,
            None => all.GetDefaultAudioEndpoint(eCapture, eCommunications)?,
        };
        device.Activate(CLSCTX_ALL, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_count_and_keys_do_not() {
        let start = Instant::now();
        let mut speech = Speech::default();
        let mut hears = |levels: &[f32], from: u32| levels.iter().zip(from..).map(|(level, at)| speech.hears(*level, start + EVERY * at)).collect::<Vec<_>>();
        assert_eq!(hears(&[0.01, 0.9, 0.02, 0.01, 0.0, 0.0, 0.9, 0.0, 0.0, 0.0], 0), [false; 10], "two keys");
        assert_eq!(hears(&[0.3, 0.02].repeat(10), 10), [false; 20], "five keys a second");
        assert_eq!(hears(&[0.02; 10], 30), [false; 10]);
        assert_eq!(hears(&[0.2, 0.3, 0.1, 0.0, 0.2, 0.4, 0.0, 0.1, 0.2], 40), [false, false, false, false, false, false, false, true, true]);
        assert_eq!(hears(&[0.0; 14], 49), [true; 14], "a pause between two sentences");
        assert_eq!(hears(&[0.0; 6], 63).last(), Some(&false), "and then it is over");
    }
    #[test]
    fn it_ends_when_nobody_wants_to_know() {
        let (here, gone) = mpsc::channel::<()>();
        let (tell, told) = mpsc::channel();
        let ear = std::thread::spawn(move || listen(&gone, &|talks| tell.send(talks).unwrap(), || 0.5));
        assert_eq!(told.recv(), Ok(true));
        drop(here);
        ear.join().unwrap();
        assert!(told.recv().is_err());
    }
    #[test]
    #[ignore = "needs a microphone"]
    fn windows_gives_the_level_of_the_microphone() {
        // SAFETY: COM begins first, on this thread, which ends with the test.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
            let meter = meter(None).unwrap();
            for _ in 0..20 {
                println!("{:.4}", meter.GetPeakValue().unwrap());
                std::thread::sleep(EVERY);
            }
        }
    }
}
