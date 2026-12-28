//! Everything about files that has nothing to do with drawing. What has to be fast lies in `tide-find` and is found here too.
pub use tide_find::*;
pub mod clear;
pub mod code;
pub mod git;
pub mod marks;
pub mod notes;
pub mod pack;
pub mod pics;
pub mod rename;
pub mod rules;
pub mod seal;
pub mod sheet;
pub mod table;
pub mod tree;
