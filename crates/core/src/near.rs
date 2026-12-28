//! "invioce" finds the invoice: names that differ from what was typed by a slip of the finger.
//!
//! All names are run through once for each word, letter by letter, while a few bits remember how much of the
//! word fits so far and with how many slips.
use crate::ask::Ask;
use crate::index::*;
use rayon::prelude::*;
use std::collections::HashSet;

/// Below everything that `search` finds.
const LOW: i32 = -100_000;
/// Every bit is one letter of the word, and two are needed at the end.
const LONG: usize = 60;
/// With more words than this it is a paste, and nobody typed it.
const MOST: usize = 16;

/// One word as it may be mistyped.
struct Slip { slips: usize, end: u64,
    /// One bit for each letter in it: `letters`.
    all: u64, ascii: [u64; 128], other: Vec<(char, u64)>,
    /// A short word is close to very many, so it has to stand by itself.
    alone: bool }
/// Which letters are in a name, squeezed into 64 bits. The last byte of a letter has its lowest six in every case, so
/// bytes will do; the others only add bits, and too many do no harm.
fn letters(name: &[u8]) -> u64 { name.iter().fold(0, |a, b| a | 1 << (b & 63)) }
impl Slip {
    /// Whether it is worth a closer look: one slip takes away one letter at most.
    fn may(&self, letters: u64) -> bool { (self.all & !letters).count_ones() as usize <= self.slips }
    /// `None` when it has to be there as it was typed: short words, and numbers, where one digit off is another number.
    fn new(w: &str) -> Option<Slip> {
        let n = w.chars().count();
        if !(4..=LONG).contains(&n) || !w.chars().any(char::is_alphabetic) { return None; }
        let mut s = Slip { slips: if n >= 8 { 2 } else { 1 }, end: 1 << n, all: w.chars().fold(0, |a, c| a | 1 << (c as u32 & 63)), ascii: [0; 128], other: vec![], alone: n < 6 };
        for (i, c) in w.chars().enumerate() {
            if c.is_ascii() { s.ascii[c as usize] |= 1 << i; } else if let Some(o) = s.other.iter_mut().find(|o| o.0 == c) { o.1 |= 1 << i; } else { s.other.push((c, 1 << i)); }
        }
        Some(s)
    }
    /// The fewest slips with which the word is in this name, and what the place is worth.
    fn at(&self, name: &str, alone: bool) -> Option<(usize, i32)> {
        let b = name.as_bytes();
        // Bit n: the first n letters of the word end here. One row for each number of slips.
        let first = |p: usize| (!alone || p == 0 || !b[p - 1].is_ascii_alphanumeric() && b[p - 1] < 128 || b[p - 1].is_ascii_digit() && !b[p].is_ascii_digit()) as u64;
        let mut now = [1u64, 3, 7];
        let mut last = [0u64; 3];
        let (mut before, mut p) = (0u64, 0);
        let mut best: Option<(usize, i32)> = None;
        while p < b.len() {
            let (m, long) = if b[p] < 128 { (self.ascii[b[p] as usize], 1) } else { let c = name[p..].chars().next().unwrap(); (self.other.iter().find(|o| o.0 == c).map_or(0, |o| o.1), c.len_utf8()) };
            p += long;
            let mut next = [((now[0] & m) << 1) | if p < b.len() { first(p) } else { 0 }, 0, 0];
            for k in 1..=self.slips {
                // It fits, one letter too many, a wrong one, one missing, or two that changed places.
                next[k] = ((now[k] & m) << 1) | now[k - 1] | now[k - 1] << 1 | next[k - 1] | next[k - 1] << 1 | (last[k - 1] & m & before >> 1) << 2;
            }
            (last, now, before) = (now, next, m);
            if now[self.slips] & self.end == 0 { continue; }
            let k = (0..=self.slips).find(|&k| now[k] & self.end != 0).unwrap_or(self.slips);
            if best.is_some_and(|b| b.0 < k) { continue; }
            let tail = name[p..].chars().take(3).take_while(|c| c.is_alphabetic()).count();
            // "photo" and "photos" are one word to a person, "noah" and "noahs ark" are too.
            if alone && self.alone && tail > 2 { continue; }
            let worth = match tail { 0 => 35, 1 | 2 => 15, _ => 0 };
            if best.is_none_or(|b| k < b.0 || worth > b.1) { best = Some((k, worth)); }
        }
        best
    }
    /// As it counts: a short word only by itself, and a long one is worth more there.
    fn find(&self, name: &[u8]) -> Option<(usize, i32)> {
        let name = std::str::from_utf8(name).ok()?;
        if self.alone { return self.at(name, true); }
        let (k, worth) = self.at(name, false)?;
        Some((k, worth + if self.at(name, true).is_some_and(|a| a.0 <= k) { 40 } else { 0 }))
    }
}

impl Volume {
    /// Names that hold every word with at most one wrong, missing, extra or swapped letter, or two from eight letters
    /// on. As (score, id), best first, and nothing that `search` finds. Meant for when that found next to nothing:
    /// it takes up to some 100 ms, so for a thread of its own.
    pub fn near(&self, ask: &Ask, limit: usize, now: u32) -> Vec<(i32, u32)> {
        let mut v: Vec<(i32, u32)> = self.slips(ask, limit, now).into_iter().map(|(s, (i, _))| (s, i)).collect();
        v.truncate(limit);
        v
    }
    /// The same, with the number of the reading.
    pub(crate) fn slips(&self, ask: &Ask, limit: usize, now: u32) -> Vec<(i32, (u32, u8))> {
        if self.is_empty() || limit == 0 { return vec![]; }
        let mut out: Vec<(i32, (u32, u8))> = Vec::new();
        for (n, a) in std::iter::once(ask).chain(&ask.also).take(u8::MAX as usize).enumerate() {
            let words: Vec<Option<Slip>> = a.words.iter().filter(|w| !w.is_empty()).map(|w| Slip::new(&String::from_utf8_lossy(&fold(w).0))).collect();
            if words.len() > MOST || words.iter().all(|w| w.is_none()) { continue; }
            let Some(p) = Plan::new(self, ask, a) else { break };
            out.extend(self.chunks(|lo, hi| self.best((lo as u32..hi as u32).filter_map(|i| Some((self.close(i, &words, &p, now)?, i))).collect(), limit, &p)).into_iter().map(|(s, i)| (s + LOW + a.rank, (i, n as u8))));
        }
        if out.is_empty() { return out; }
        out.par_sort_unstable_by(|a, b| b.cmp(a));
        let mut have: HashSet<u32> = self.search(ask, limit.max(200), now).into_iter().map(|h| h.1).collect();
        out.retain(|x| have.insert(x.1.0));
        out
    }
    fn close(&self, i: u32, words: &[Option<Slip>], p: &Plan, now: u32) -> Option<i32> {
        if self.flags[i as usize] & DEAD != 0 { return None; }
        let name = self.lower(i);
        // Most names have none of the words, and that has to be known quickly.
        let all = letters(name);
        let mut any = false;
        let mut here = [None; MOST];
        for ((w, f), h) in words.iter().zip(&p.words).zip(&mut here) {
            *h = match w { Some(w) if !w.may(all) => None, Some(w) if !w.alone => w.find(name), Some(w) => if f.find(name).is_some() { Some((0, 35)) } else { w.find(name) }, None => f.find(name).map(|_| (0, 35)) };
            any |= h.is_some();
        }
        if !any || !self.fits(i, p) { return None; }
        let (mut slips, mut s) = (0, 0);
        for ((w, f), h) in words.iter().zip(&p.words).zip(here) {
            // As it was typed in a folder above is better than nearly so in the name.
            let up = || self.above(i, |n| f.find(n).is_some());
            match h {
                Some((0, v)) => s += 100 + v,
                Some((k, v)) => if up() { s += 40 } else { slips += k; s += 100 + v - 50 * k as i32 },
                None if up() => s += 40,
                None => { let w = w.as_ref()?; if !self.above(i, |n| w.may(letters(n)) && w.find(n).is_some()) { return None; } slips += 1; s -= 20; }
            }
        }
        (slips > 0).then(|| s + self.weight(i, now))
    }
}
