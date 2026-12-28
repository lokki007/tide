//! Small moments that show what just happened. Each is over in less than a fifth of a second, nothing waits for one, what can
//! be clicked never moves, and there are none where a person wants none: in Tide's settings, or in those of Windows.
use crate::gfx::Rect;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Beat { /// Another place is open.
    Here, /// Files were let go over this part.
    Landed(Rect), /// Something was done that can be taken back.
    Done, /// The bin took something.
    Bin, /// Another file is looked at.
    Look, /// One more in the stash.
    Stash, /// A star was given.
    Star }
impl Beat {
    fn takes(self) -> Duration { Duration::from_millis(match self { Beat::Look => 95, Beat::Here | Beat::Landed(_) => 140, _ => 180 }) }
}
#[derive(Default)]
pub struct Beats(Vec<(Beat, Instant)>);
impl Beats {
    /// Begins one. The same thing twice begins again.
    pub fn go(&mut self, b: Beat) {
        self.0.retain(|x| std::mem::discriminant(&x.0) != std::mem::discriminant(&b));
        if crate::shell::lively() { self.0.push((b, Instant::now())); }
    }
    /// How far it is, from 0 to 1, quick at first. 1 when there is none.
    pub fn at(&self, b: Beat) -> f32 { self.0.iter().find(|x| x.0 == b).map_or(1.0, |x| { let k = (x.1.elapsed().as_secs_f32() / x.0.takes().as_secs_f32()).min(1.0); 1.0 - (1.0 - k).powi(3) }) }
    pub fn landed(&self) -> Option<(Rect, f32)> { self.0.iter().find_map(|x| match x.0 { Beat::Landed(r) => Some((r, self.at(x.0))), _ => None }) }
    /// Whether one is still going on.
    pub fn on(&mut self) -> bool { self.0.retain(|x| x.1.elapsed() < x.0.takes()); !self.0.is_empty() }
}
