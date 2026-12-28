/// The words of all languages, packed: the English lines once, and for every language what they mean, line by line.
fn words() {
    println!("cargo:rerun-if-changed=lang");
    let out = std::env::var("OUT_DIR").unwrap();
    let read = |l: &str| std::fs::read_to_string(format!("lang/{l}")).unwrap().trim_start_matches('\u{feff}').to_string();
    let put = |l: &str, v: Vec<&str>| std::fs::write(format!("{out}/{l}"), miniz_oxide::deflate::compress_to_vec(v.join("\n").as_bytes(), 10)).unwrap();
    let en = read("en.txt");
    let en: Vec<&str> = en.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    for f in std::fs::read_dir("lang").unwrap() {
        let f = f.unwrap().file_name().into_string().unwrap();
        let t = read(&f);
        let t: std::collections::HashMap<&str, &str> = t.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(" = ")).map(|(e, t)| (e.trim(), t.trim())).collect();
        put(&f, if f == "en.txt" { en.clone() } else { en.iter().map(|e| t.get(e).copied().unwrap_or("")).collect() });
    }
}
fn main() {
    words();
    println!("cargo:rerun-if-changed=tide.ico");
    println!("cargo:rerun-if-changed=tide.manifest");
    // Windows parts this program names are only ever taken from System32, never from beside it.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // That holds for the parts named here, but not for what those bring along: Direct3D would take a dxgi.dll
    // lying beside the program. So they are fetched when first used, after main() has closed that door, too.
    for d in ["d3d11", "d2d1", "dwrite", "dwmapi", "coremessaging", "version", "rstrtmgr"] { println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{d}.dll"); }
    // One of them has no button yet, which is no reason to warn.
    println!("cargo:rustc-link-arg-bins=/IGNORE:4199");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    winresource::WindowsResource::new().set_icon("tide.ico").set("ProductName", "Tide").set("FileDescription", "Tide").set("CompanyName", "Tide open source project").set("LegalCopyright", "MIT licence").set("InternalName", "tide").set("OriginalFilename", "tide.exe").set_manifest(include_str!("tide.manifest")).compile().unwrap();
}
