//! Subtitles that are drawn into the picture of a video. This part has only the
//! work on pixels and words; MYLE brings the frames and the two networks, one
//! that reads a line and one that paints what was behind it
//! (`subtitle_translator/burned`).

mod cleaner;
pub mod find;
pub mod lines;
mod motion;
pub mod picture;
mod resize;
pub mod script;

pub use cleaner::{Batch, Cleaner, Gatherer};
pub use find::{Finder, Found, Size};
pub use lines::{Area, Cover};

/// Pictures are looked at as if they were this high, and only their lower part.
pub const LOOKED_HIGH: usize = 720;
pub const LOOKED_PART: usize = 302;

/// The size of the part of a video's picture that is looked at.
pub fn looked(video: Size) -> Size {
    Size { width: (video.width * LOOKED_HIGH / video.height).next_multiple_of(2), height: LOOKED_PART }
}
