//! Everything about files that has nothing to do with drawing.
pub mod ask;
pub mod cal;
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
pub mod text;
pub mod tree;
pub mod walk;

/// Putting things in order. The long sorting routine is made once for each kind of thing and not once for each place
/// that sorts: what is compared comes in as a pointer, which costs nothing beside comparing two names.
pub trait Sorted<T> {
    fn order(&mut self, f: &mut dyn FnMut(&T, &T) -> std::cmp::Ordering);
    fn order_by<K: Ord>(&mut self, key: &mut dyn FnMut(&T) -> K) { self.order(&mut |a, b| key(a).cmp(&key(b))) }
}
impl<T> Sorted<T> for [T] {
    #[inline(never)]
    fn order(&mut self, f: &mut dyn FnMut(&T, &T) -> std::cmp::Ordering) { self.sort_by(f) }
}

/// Seconds since 1970, which fit a u32 until 2106.
pub fn now() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::Sorted;
    /// What is equal keeps its place, whichever of the two is used.
    #[test]
    fn putting_in_order() {
        let v: Vec<(u32, usize)> = (0..5000).map(|i| (i as u32 * 7919 % 31, i)).collect();
        let (mut a, mut b, mut c) = (v.clone(), v.clone(), v);
        a.order(&mut |x, y| y.0.cmp(&x.0));
        b.order_by(&mut |x| std::cmp::Reverse(x.0));
        c.sort_by_key(|x| (std::cmp::Reverse(x.0), x.1));
        assert!(a == c && b == c);
    }
}
