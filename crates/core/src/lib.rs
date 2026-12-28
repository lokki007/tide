//! Everything about files that has nothing to do with drawing.
pub mod ask;
pub mod clear;
pub mod dir;
pub mod index;
pub mod kind;
pub mod landed;
pub mod marks;
pub mod paths;
pub mod projects;
pub mod rename;
pub mod rules;
pub mod walk;

/// Seconds since 1970, which fit a u32 until 2106.
pub fn now() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0)
}
