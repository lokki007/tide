//! Tries `src/pics_win.rs` by itself, as long as the program does not use it yet. Its checks stand in that file. Once
//! `main.rs` has `mod pics_win;` they run with the program, and this file can go.
#[path = "../src/pics_win.rs"]
mod pics_win;
mod gfx { pub struct Pixels { pub w: u32, pub h: u32, pub data: Vec<u8> } }
mod words { pub fn engine() -> Option<windows::Media::Ocr::OcrEngine> { windows::Media::Ocr::OcrEngine::TryCreateFromUserProfileLanguages().ok() } }
