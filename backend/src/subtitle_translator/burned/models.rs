//! The networks, fetched once from where their makers publish them and
//! kept with the translator's own files. All may be used freely (Apache 2.0, MIT).

use std::path::{Path, PathBuf};

use tokio::sync::watch;

use crate::download;

pub(crate) struct Model {
    file: &'static str,
    url: &'static str,
    sha256: &'static str,
    size: u64,
}

/// PaddleOCR's network for English lines (PP-OCRv5, mobile).
pub(super) const READER: Model = Model {
    file: "en-pp-ocrv5-mobile-rec.onnx",
    url: "https://huggingface.co/PaddlePaddle/en_PP-OCRv5_mobile_rec_onnx/resolve/3fafbc3b5dcf93dd72add9f48368be8a3a2cd33b/inference.onnx",
    sha256: "b5f833dfc5d0eb71da397b4efa06ebeee9b431b690a47d6af40d77d8eabc557f",
    size: 7_848_423,
};

/// LaMa, trained further on anime and manga.
pub(super) const PAINTER: Model = Model {
    file: "lama-manga-dynamic.onnx",
    url: "https://huggingface.co/ogkalu/lama-manga-onnx-dynamic/resolve/ee4ed4a8447b6730fc41d34f90876b6c48af925a/lama-manga-dynamic.onnx",
    sha256: "de31ffa5ba26916b8ea35319f6c12151ff9654d4261bccf0583a69bb095315f9",
    size: 206_291_843,
};

/// OpenAI's Whisper (large-v3-turbo) as whisper.cpp runs it. The whole large-v3 hears hardly better
/// (measured on five minutes of a film against its subtitles), at twice the size and a third of the speed.
pub(crate) const EAR: Model = Model {
    file: "ggml-large-v3-turbo-q5_0.bin",
    url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
    sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    size: 574_041_195,
};

impl Model {
    fn path(&self, root: &Path) -> PathBuf {
        root.join("models").join(self.file)
    }

    /// How much is still to be fetched, in bytes.
    pub fn missing(&self, root: &Path) -> u64 {
        if self.path(root).metadata().is_ok_and(|file| file.len() == self.size) { 0 } else { self.size }
    }

    /// The file, fetched first if it is not there yet. Only the exact one counts.
    pub async fn get(&self, root: &Path, stop: &watch::Receiver<bool>, progress: impl Fn(f64)) -> Result<PathBuf, String> {
        let path = self.path(root);
        if self.missing(root) == 0 {
            let (kept, wanted) = (path.clone(), self.sha256);
            let right = tauri::async_runtime::spawn_blocking(move || std::fs::File::open(kept).ok().and_then(|mut file| download::hash_open_file(&mut file).ok()).is_some_and(|hash| hash == wanted)).await;
            if right.unwrap_or(false) {
                return Ok(path);
            }
        }
        tokio::fs::create_dir_all(root.join("models")).await.map_err(download::err)?;
        let part = path.with_extension("part");
        let hash = download::download_to(
            &download::http_client(concat!("MYLE/", env!("CARGO_PKG_VERSION")))?,
            self.url,
            &part,
            Some(self.size),
            |done, _| progress(done as f64 / self.size as f64),
            || *stop.borrow(),
        )
        .await
        .map_err(|error| if *stop.borrow() { super::CANCELLED.into() } else { format!("The model could not be downloaded. {error}") })?;
        if hash != self.sha256 {
            let _ = tokio::fs::remove_file(&part).await;
            return Err("The model that was downloaded is not the one MYLE knows. Nothing was kept.".into());
        }
        tokio::fs::rename(&part, &path).await.map_err(download::err)?;
        Ok(path)
    }
}
