//! Measures the engine without a window. Made only when asked for: `--features cli`.
use tide_core::*;
use std::sync::atomic::*;
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let Some(dir) = a.first().map(std::path::PathBuf::from).filter(|d| d.is_dir()) else { println!("tide-cli <folder with the drive lists> [find|locate|projects|landed|heavy|clear ...]"); return };
    let vols: Vec<index::Volume> = std::thread::scope(|sc| {
        let jobs: Vec<_> = walk::drives().into_iter().filter(|d| d.fixed).map(|d| { let f = dir.join(format!("{}.idx", &d.root[..1])); sc.spawn(move || {
            let t = Instant::now();
            match index::Volume::load(&f, &d.root) {
                Some(v) => { println!("{} loaded {} in {:?}", d.root, v.len(), t.elapsed()); v }
                None => { let v = walk::scan(&d.root, if d.spins { 4 } else { 12 }, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap(); println!("{} spins={} scanned {} in {:?}", d.root, d.spins, v.len(), t.elapsed()); v.save(&f).unwrap(); v }
            }
        }) }).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let r: Vec<&index::Volume> = vols.iter().collect();
    println!("total {} names, {} MB", r.iter().map(|v| v.len()).sum::<usize>(), r.iter().map(|v| v.bytes()).sum::<usize>() >> 20);
    match a.get(1).map(|s| s.as_str()) {
        Some("find") => { let q = a[2..].join(" "); let w = ask::Ask::parse(&q, now() / 86400 * 86400, now()); println!("{w:?}"); let mut last = vec![]; for _ in 0..3 { let t = Instant::now(); let mut h: Vec<_> = r.iter().flat_map(|v| v.search(&w, 12, now()).into_iter().map(move |(s, i)| (s, v.path(i)))).collect(); h.sort_by(|a, b| b.0.cmp(&a.0)); println!("{:?}", t.elapsed()); h.truncate(12); last = h; } for (s, p) in &last { println!("  {s} {}", p.display()) } }
        Some("locate") => for s in &a[2..] { let t = Instant::now(); let p = paths::read(s); println!("{s} -> {:?} {:?}", p.as_ref().map(|p| paths::locate(p, &r)), t.elapsed()) },
        Some("projects") => { let t = Instant::now(); let p = projects::find(&r); println!("{} projects, {} copies, {:?}", p.len(), p.iter().map(|p| p.copies.len()).sum::<usize>(), t.elapsed()); for p in p.iter().take(25) { println!("  {} {} +{}", p.path.display(), dir::age_words(p.touched, now()), p.copies.len()) } }
        Some("landed") => { let t = Instant::now(); let p = landed::find(&r, 14, 30, now()); println!("{:?}", t.elapsed()); for p in p { println!("  {:>10} {} [{}]", dir::age_words(p.landed, now()), p.name, p.note) } }
        // Which folders hold the most names, four levels down.
        Some("heavy") => for v in &r { if a.get(2).is_some_and(|d| !v.root.starts_with(d.as_str())) { continue; }
            let mut n: std::collections::HashMap<u32, usize> = Default::default();
            for i in 0..v.len() as u32 { let (mut at, mut chain) = (i, vec![]); while at != index::NONE { chain.push(at); at = v.parent[at as usize]; } if chain.len() > 1 { for d in 1..=6 { if chain.len() > d { *n.entry(chain[chain.len() - d]).or_default() += 1; } } } }
            let mut n: Vec<_> = n.into_iter().collect(); n.sort_by_key(|x| std::cmp::Reverse(x.1));
            for (i, c) in n.iter().take(45) { println!("{c:>9} {}", v.path(*i).display()) }
        },
        Some("clear") if a.len() > 3 => { let d = [std::path::PathBuf::from(&a[2]), std::path::PathBuf::from(&a[3])]; let t = Instant::now(); for (n, v) in [("installers", clear::installers(&d, now())), ("twins", clear::twins(&d)), ("logs", clear::logs(&walk::drives().into_iter().filter(|d| d.fixed).map(|d| d.root.into()).collect::<Vec<_>>(), now()))] { println!("{n}: {} files, {}, {:?}", v.len(), dir::size_words(v.iter().map(|i| i.size).sum()), t.elapsed()); } }
        _ => {}
    }
}
