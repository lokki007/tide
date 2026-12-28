//! What changed between two texts, side by side.
use std::collections::HashMap;
use std::ops::Range;

/// One line of the view. Both sides and not `same`: a line that was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row { pub left: Option<usize>, pub right: Option<usize>, pub same: bool }

/// So many differences are looked for at once. The way found is the shortest one up to here; past it, lines
/// that are there only once show the way, and where there are none it goes on from the furthest point.
const FAR: usize = 800;
const STEP: usize = 256;
/// Pairs of lines that are compared with each other to find out which one became which.
const PAIRS: usize = 200_000;
/// Letters of a line that count for that.
const LOOK: usize = 200;
/// Longer lines are only cut at both ends in `words`.
const LINE: usize = 20_000;

/// The rows for two texts, line by line. Belongs on a worker: two unrelated texts of 50 000 lines take under 200 ms.
pub fn diff(a: &[String], b: &[String]) -> Vec<Row> {
    let mut ids: HashMap<&str, u32> = HashMap::with_capacity(a.len() + b.len());
    let mut id = |s| { let n = ids.len() as u32; *ids.entry(s).or_insert(n) };
    let x: Vec<u32> = a.iter().map(|s| id(s.as_str())).collect();
    let y: Vec<u32> = b.iter().map(|s| id(s.as_str())).collect();
    let mut rows = Vec::with_capacity(a.len().max(b.len()));
    let (mut i, mut j, mut left) = (0, 0, PAIRS);
    let mut same = vec![];
    shared(&x, &y, 0, 0, 0, &mut same);
    same.push((a.len(), b.len(), 0));
    for (p, q, n) in same {
        changed(a, b, i..p, j..q, &mut left, &mut rows);
        rows.extend((0..n).map(|k| Row { left: Some(p + k), right: Some(q + k), same: true }));
        (i, j) = (p + n, q + n);
    }
    rows
}
type Runs = Vec<(usize, usize, usize)>;
/// The runs that are in both, in order: where in `a`, where in `b`, how long.
fn shared(a: &[u32], b: &[u32], ao: usize, bo: usize, level: u8, out: &mut Runs) {
    let n = a.iter().zip(b).take_while(|(p, q)| p == q).count();
    if n > 0 { out.push((ao, bo, n)); }
    let (mut x, mut y, mut i, mut j) = (&a[n..], &b[n..], ao + n, bo + n);
    let end = x.iter().rev().zip(y.iter().rev()).take_while(|(p, q)| p == q).count();
    (x, y) = (&x[..x.len() - end], &y[..y.len() - end]);
    while !x.is_empty() && !y.is_empty() {
        let (runs, p, q) = walk(x, y, if level < 3 { FAR } else { STEP });
        if (p, q) != (x.len(), y.len()) && level < 3 {
            let marks = once(x, y);
            // Nothing in here is there only once: on in short steps.
            if marks.is_empty() { shared(x, y, i, j, 3, out); break; }
            let (mut p, mut q) = (0, 0);
            for (m, k) in marks {
                shared(&x[p..m], &y[q..k], i + p, j + q, level + 1, out);
                out.push((i + m, j + k, 1));
                (p, q) = (m + 1, k + 1);
            }
            shared(&x[p..], &y[q..], i + p, j + q, level + 1, out);
            break;
        }
        out.extend(runs.into_iter().map(|(p, q, n)| (i + p, j + q, n)));
        (x, y, i, j) = (&x[p..], &y[q..], i + p, j + q);
    }
    if end > 0 { out.push((ao + a.len() - end, bo + b.len() - end, end)); }
}
/// The shortest way from the start of both, after Myers, with at most `far` differences: what it has in common, and how far it came.
fn walk(a: &[u32], b: &[u32], far: usize) -> (Runs, usize, usize) {
    let (n, m) = (a.len() as i32, b.len() as i32);
    let far = far.min(a.len() + b.len()) as i32;
    let at = |k: i32| (k + far + 1) as usize;
    // For each diagonal how far along `a` it got; -1 where nobody was.
    let mut v = vec![-1i32; 2 * far as usize + 3];
    let mut before: Vec<Vec<i32>> = vec![];
    v[at(1)] = 0;
    let mut stop = (0, 0, 0);
    'all: for d in 0..=far {
        before.push(v[at(-d)..=at(d)].to_vec());
        let mut best = -1;
        for k in (-d..=d).step_by(2) {
            let mut x = if k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]) { v[at(k + 1)] } else { v[at(k - 1)] + 1 };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] { x += 1; y += 1; }
            v[at(k)] = x;
            // Some of them run off the edge, which leads nowhere.
            if x <= n && y <= m && x + y > best { best = x + y; stop = (d, x, y); }
            if x == n && y == m { break 'all; }
        }
    }
    let (mut d, mut x, mut y) = stop;
    let (p, q) = (x as usize, y as usize);
    let mut runs: Runs = vec![];
    while d > 0 {
        // As it was before this step; `before[d]` holds the diagonals from -d to d.
        let w = &before[d as usize];
        let g = |k: i32| w.get((k + d) as usize).copied().unwrap_or(-1);
        let k = x - y;
        let down = k == -d || (k != d && g(k - 1) < g(k + 1));
        let from = if down { g(k + 1) } else { g(k - 1) };
        let start = if down { from } else { from + 1 };
        if x > start { runs.push((start as usize, (start - k) as usize, (x - start) as usize)); }
        x = from;
        y = from - if down { k + 1 } else { k - 1 };
        d -= 1;
    }
    if x > 0 { runs.push((0, 0, x as usize)); }
    runs.reverse();
    (runs, p, q)
}
/// Lines that are there exactly once on both sides, the longest row of them that is in the same order.
fn once(a: &[u32], b: &[u32]) -> Vec<(usize, usize)> {
    let mut seen: HashMap<u32, (u32, u32, usize)> = HashMap::with_capacity(b.len());
    for (j, &x) in b.iter().enumerate() { let e = seen.entry(x).or_default(); e.0 += 1; e.2 = j; }
    for x in a { if let Some(e) = seen.get_mut(x) { e.1 += 1; } }
    let both: Vec<(usize, usize)> = a.iter().enumerate().filter_map(|(i, x)| seen.get(x).filter(|e| e.0 == 1 && e.1 == 1).map(|e| (i, e.2))).collect();
    let mut tops: Vec<usize> = vec![];
    let mut back = vec![usize::MAX; both.len()];
    for (k, &(_, j)) in both.iter().enumerate() {
        let p = tops.partition_point(|&t| both[t].1 < j);
        if p > 0 { back[k] = tops[p - 1]; }
        if p == tops.len() { tops.push(k); } else { tops[p] = k; }
    }
    let mut out = vec![];
    let mut k = tops.last().copied().unwrap_or(usize::MAX);
    while k != usize::MAX { out.push(both[k]); k = back[k]; }
    out.reverse();
    out
}
/// Lines that are not the same: which one became which.
fn changed(a: &[String], b: &[String], x: Range<usize>, y: Range<usize>, left: &mut usize, rows: &mut Vec<Row>) {
    let (n, m) = (x.len(), y.len());
    // Where lines were only put side by side, two may be the same by chance.
    let pair = |i: usize, j: usize| Row { left: Some(i), right: Some(j), same: a[i] == b[j] };
    let mut at = (x.start, y.start);
    let mut pairs = vec![];
    if n > 0 && m > 0 {
        if n * m == 1 || n.saturating_mul(m) > *left {
            // Too many to compare, so one beside the other.
            pairs.extend(x.clone().zip(y.clone()));
        } else {
            *left -= n * m;
            let (p, q): (Vec<_>, Vec<_>) = (a[x.clone()].iter().map(|s| twos(s)).collect(), b[y.clone()].iter().map(|s| twos(s)).collect());
            // The best sum of likeness for everything from (i, j) on.
            let w = m + 1;
            let mut best = vec![0f32; (n + 1) * w];
            let mut like = vec![0f32; n * m];
            for i in (0..n).rev() { for j in (0..m).rev() {
                let l = alike(&p[i], &q[j]);
                like[i * m + j] = l;
                let both = if l >= 0.4 { l + best[(i + 1) * w + j + 1] } else { 0.0 };
                best[i * w + j] = both.max(best[(i + 1) * w + j]).max(best[i * w + j + 1]);
            } }
            let (mut i, mut j) = (0, 0);
            while i < n && j < m {
                let l = like[i * m + j];
                if l >= 0.4 && best[i * w + j] == l + best[(i + 1) * w + j + 1] { pairs.push((x.start + i, y.start + j)); i += 1; j += 1; } else if best[i * w + j] == best[(i + 1) * w + j] { i += 1; } else { j += 1; }
            }
        }
    }
    pairs.push((x.end, y.end));
    for (i, j) in pairs {
        rows.extend((at.0..i).map(|i| Row { left: Some(i), right: None, same: false }));
        rows.extend((at.1..j).map(|j| Row { left: None, right: Some(j), same: false }));
        if i < x.end && j < y.end { rows.push(pair(i, j)); }
        at = (i + 1, j + 1);
    }
}
/// The neighbouring letters of a line, two by two and in order, as a rough picture of it.
fn twos(s: &str) -> Vec<u64> {
    let mut v: Vec<u64> = vec![];
    let mut last = ' ';
    for c in s.trim().chars().take(LOOK) { v.push((last as u64) << 32 | c as u64); last = c; }
    v.sort_unstable();
    v
}
/// 1 for the same letters, 0 for none.
fn alike(a: &[u64], b: &[u64]) -> f32 {
    if a.is_empty() || b.is_empty() { return 0.0; }
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() { match a[i].cmp(&b[j]) { std::cmp::Ordering::Equal => { n += 1; i += 1; j += 1; } std::cmp::Ordering::Less => i += 1, _ => j += 1 } }
    2.0 * n as f32 / (a.len() + b.len()) as f32
}

/// What changed inside a line, as bytes of the old and of the new one. Fast for lines of usual length.
pub fn words(a: &str, b: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    if a == b { return (vec![], vec![]); }
    let some = |r: Range<usize>| if r.is_empty() { vec![] } else { vec![r] };
    if a.len() > LINE || b.len() > LINE {
        let mut p = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
        while !a.is_char_boundary(p) || !b.is_char_boundary(p) { p -= 1; }
        let mut e = a[p..].bytes().rev().zip(b[p..].bytes().rev()).take_while(|(x, y)| x == y).count();
        while !a.is_char_boundary(a.len() - e) || !b.is_char_boundary(b.len() - e) { e -= 1; }
        return (some(p..a.len() - e), some(p..b.len() - e));
    }
    let (x, y) = (split(a), split(b));
    let mut ids: HashMap<&str, u32> = HashMap::new();
    let mut id = |s| { let n = ids.len() as u32; *ids.entry(s).or_insert(n) };
    let p: Vec<u32> = x.iter().map(|r| id(&a[r.clone()])).collect();
    let q: Vec<u32> = y.iter().map(|r| id(&b[r.clone()])).collect();
    let mut runs = vec![];
    shared(&p, &q, 0, 0, 0, &mut runs);
    // With next to nothing in common, single signs that happen to be the same only confuse.
    let kept: usize = runs.iter().flat_map(|&(i, _, n)| &x[i..i + n]).map(|r| a[r.clone()].trim().len()).sum();
    if kept * 5 < a.trim().len().min(b.trim().len()) { return (some(0..a.len()), some(0..b.len())); }
    runs.push((x.len(), y.len(), 0));
    let gaps = |s: &str, t: &[Range<usize>], of: fn(&(usize, usize, usize)) -> usize| {
        let mut out: Vec<Range<usize>> = vec![];
        let mut from = 0;
        for r in &runs {
            let to = of(r);
            if to > from {
                let g = t[from].start..t[to - 1].end;
                // A space between two changed words belongs to them.
                match out.last_mut() { Some(l) if s[l.end..g.start].trim().is_empty() => l.end = g.end, _ => out.push(g) }
            }
            from = to + r.2;
        }
        out
    };
    (gaps(a, &x, |r| r.0), gaps(b, &y, |r| r.1))
}
/// Words, spaces, and every other sign by itself.
fn split(s: &str) -> Vec<Range<usize>> {
    let kind = |c: char| if c.is_alphanumeric() || c == '_' { 0 } else if c.is_whitespace() { 1 } else { 2 };
    let mut out: Vec<Range<usize>> = vec![];
    let mut last = 3;
    for (i, c) in s.char_indices() {
        let k = kind(c);
        let e = i + c.len_utf8();
        match out.last_mut() { Some(l) if k == last && k < 2 => l.end = e, _ => out.push(i..e) }
        last = k;
    }
    out
}
