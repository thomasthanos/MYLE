//! Where the words of a video are: in the file or beside it, in its picture,
//! or only in what is heard. Looked up as soon as a video is chosen, so that
//! the page can say what will happen before anything is started.

use serde::Serialize;

use super::{Session, SubtitleTranslator, burned, media::Video, root};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Words {
    /// A track with text, in the file or beside it.
    Track,
    /// English subtitles that are part of the picture.
    Picture,
    /// Neither. What is said can still be listened to.
    Nowhere,
    /// It was not looked, or could not be.
    #[default]
    Unknown,
}

impl Words {
    /// What can be told without looking at the picture.
    pub(super) fn of(video: &Video) -> Self {
        if video.preferred_track(true).is_some() { Self::Track } else { Self::Unknown }
    }
}

impl Session {
    /// Opens a video, with nothing of the last one.
    pub(super) fn open(&mut self, video: Video) {
        self.words = Words::of(&video);
        self.video = Some(video);
        self.output = None;
        self.enhancements = super::enhance::Exports::default();
        self.last_translation = None;
        self.last_recheck = None;
    }
}

impl SubtitleTranslator {
    /// Looks for subtitles in the picture of a video that has none as text. What
    /// goes wrong here is no error: it can still be started by hand.
    pub(super) async fn look_for_words(&self, video: &Video, stop: tokio::sync::watch::Receiver<bool>) -> Words {
        let known = Words::of(video);
        if known != Words::Unknown {
            return known;
        }
        if let Some(words) = self.lock().looked.get(&video.fingerprint) {
            return *words;
        }
        let Ok(root) = root() else { return Words::Unknown };
        let progress = |label: &str, done: f64| {
            self.progress(super::Progress { done: done.clamp(0.0, 1.0), total: Some(1.0), ..super::Progress::new(label) }, None);
        };
        let words = match burned::glance(video.path.clone(), &root, stop, &progress).await {
            Ok(true) => Words::Picture,
            Ok(false) => Words::Nowhere,
            Err(_) => return Words::Unknown,
        };
        self.lock().looked.insert(video.fingerprint.clone(), words);
        words
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `MYLE_TEST_VIDEOS=<file>|<file>` and `MYLE_TEST_MODELS=<folder with models>`: where MYLE finds the words of each.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "looks at videos of your own with the downloaded models"]
    async fn where_the_words_of_real_videos_are() {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name}"));
        let models = root().unwrap().join("models");
        std::fs::create_dir_all(&models).unwrap();
        for model in std::fs::read_dir(std::path::Path::new(&var("MYLE_TEST_MODELS")).join("models")).unwrap().flatten().filter(|file| file.path().extension().is_some_and(|kind| kind == "onnx")) {
            std::fs::copy(model.path(), models.join(model.file_name())).unwrap();
        }
        for path in var("MYLE_TEST_VIDEOS").split('|') {
            let (job, begun) = (SubtitleTranslator::default(), std::time::Instant::now());
            let video = super::super::media::probe(path.into()).await.unwrap();
            let (_sender, stop) = tokio::sync::watch::channel(false);
            println!("{:?} after {:.1} s: {path}", job.look_for_words(&video, stop).await, begun.elapsed().as_secs_f64());
        }
    }
}
