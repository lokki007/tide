//! Everything about files that has nothing to do with drawing.
pub mod ask;
pub mod clear;
pub mod code;
pub mod dir;
pub mod git;
pub mod grep;
pub mod index;
pub mod kind;
pub mod landed;
pub mod marks;
pub mod near;
pub mod notes;
pub mod pack;
pub mod paths;
pub mod pics;
pub mod projects;
pub mod rename;
pub mod rules;
pub mod seal;
pub mod sheet;
pub mod store;
pub mod table;
pub mod tree;
pub mod walk;

/// Seconds since 1970, which fit a u32 until 2106.
pub fn now() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0)
}
