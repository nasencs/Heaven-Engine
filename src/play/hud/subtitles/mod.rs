pub mod config;
pub mod parser;
pub mod render;

pub use config::{
    SubtitleConfig, SubtitleConfigPatch, SubtitleHighlightMode, SubtitleTemplate,
    parse_subtitle_color_str,
};
pub use parser::{SubtitleCue, parse_srt, parse_subtitles_auto};
pub use render::{cleanup_subtitles_when_exited, spawn_subtitle_visuals, sync_subtitles};
