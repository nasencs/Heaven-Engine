// Public notes/strumline API surface exposed for note mechanics and scripts.
#![allow(dead_code)]

pub mod data;
pub mod effects;
pub mod gameplay;
pub mod modchart;
pub mod render;
pub mod skin;
pub mod skin_swap;
pub mod strum;

pub use data::{NoteDirection, NoteKindManager, NoteParams, SongNoteData};
pub use skin::NoteStyle;
pub use skin_swap::NoteskinPreloadCache;
pub use strum::{CharNoteSignal, Strumline};
