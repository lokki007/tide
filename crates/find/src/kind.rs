//! What a file is, in the words a person would use, and what counts as noise.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind { Folder, Picture, Video, Audio, Pdf, Document, Sheet, Slides, Page, Archive, Program, Model, Code, Data, Log, Other }

pub fn ext(name: &str) -> &str {
    match name.rfind('.') { Some(i) if i > 0 => &name[i + 1..], _ => "" }
}
/// Whether opening it may start something. Everything counts whose kind is not known, and what is known to.
pub fn starts(name: &str) -> bool {
    let name = name.trim_end_matches(['.', ' ']);
    // Windows goes by what stands behind the last dot, also when nothing stands before it.
    let Some(at) = name.rfind('.') else { return false };
    let x = name[at + 1..].to_ascii_lowercase();
    !x.is_empty() && (at > 0 && matches!(of(name), Kind::Program | Kind::Other) || matches!(x.as_str(), "exe" | "com" | "scr" | "pif" | "bat" | "cmd" | "ps1" | "psm1" | "vbs" | "vbe" | "js" | "jse" | "wsf" | "wsh" | "wsc" | "sct" | "hta" | "msi" | "msp" | "msu" | "msix" | "msixbundle" | "appx" | "appxbundle" | "appinstaller" | "application" | "appref-ms" | "lnk" | "url" | "website" | "scf" | "reg" | "inf" | "cpl" | "msc" | "jar" | "jnlp" | "py" | "pyw" | "pyz" | "rb" | "php" | "lua" | "contact" | "group" | "chm" | "hlp" | "diagcab" | "settingcontent-ms" | "library-ms" | "search-ms" | "searchconnector-ms" | "theme" | "themepack" | "deskthemepack" | "rdp" | "gadget" | "sh" | "ahk" | "xll" | "xlam" | "iqy" | "slk" | "iso" | "img" | "vhd" | "vhdx" | "docm" | "dotm" | "xlsm" | "xltm" | "pptm" | "ppam"))
}
pub fn of(name: &str) -> Kind {
    use Kind::*;
    match ext(name).to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "avif" | "svg" | "psd" | "ico" | "raw" | "cr2" | "dng" => Picture,
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "mpg" | "camrec" => Video,
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "aac" | "opus" | "aif" | "aiff" | "mid" => Audio,
        "pdf" => Pdf,
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "epub" | "pages" => Document,
        "xls" | "xlsx" | "csv" | "ods" => Sheet,
        "ppt" | "pptx" | "odp" | "key" => Slides,
        "html" | "htm" | "url" => Page,
        "zip" | "rar" | "7z" | "gz" | "tar" | "iso" | "tgz" => Archive,
        "exe" | "msi" | "apk" | "aab" | "msix" | "crx" => Program,
        "blend" | "glb" | "gltf" | "fbx" | "obj" | "stl" | "rvt" | "step" | "usdz" => Model,
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "cs" | "cpp" | "c" | "h" | "go" | "java" | "kt" | "swift" | "css" | "scss" | "sql" | "sh" | "ps1" | "psm1" | "gd" | "lua" | "vue" | "php" | "rb" | "bat" | "cmd" => Code,
        "json" | "toml" | "yaml" | "yml" | "xml" | "lock" | "ini" | "db" | "sqlite" | "bin" | "dat" | "map" | "tscn" | "tres" | "import" | "uid" | "lnk" => Data,
        "log" | "err" | "out" | "tmp" | "bak" | "etl" | "crdownload" | "part" | "partial" => Log,
        _ => Other,
    }
}
/// Whether a file of this name holds no words that could be looked for. Asked for each file, before the disk is.
pub fn sealed(name: &str) -> bool { matches!(of(name), Kind::Picture | Kind::Video | Kind::Audio | Kind::Archive | Kind::Program | Kind::Pdf) && !ext(name).eq_ignore_ascii_case("svg") }
impl Kind {
    pub fn word(self) -> &'static str {
        use Kind::*;
        match self { Folder => "Folder", Picture => "Picture", Video => "Video", Audio => "Audio", Pdf => "PDF", Document => "Document", Sheet => "Spreadsheet", Slides => "Slides", Page => "Web page", Archive => "Archive", Program => "Program", Model => "3D model", Code => "Code", Data => "Data", Log => "Log", Other => "File" }
    }
    /// Something a person would open, as opposed to the parts things are made of.
    pub fn result(self) -> bool {
        use Kind::*;
        !matches!(self, Folder | Code | Data | Log | Other)
    }
}
/// A sign that turns the direction of writing: with one, `exe.gpj` reads as `jpg.exe`. The two marks that Hebrew and Arabic need are none.
pub fn turns(c: char) -> bool { matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') }
/// What a collection or a search is narrowed to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub enum Group { #[default] All, Folders, Pictures, Videos, Documents, Music, Programs }
impl Group {
    pub const EVERY: [Group; 7] = [Group::All, Group::Folders, Group::Pictures, Group::Videos, Group::Documents, Group::Music, Group::Programs];
    pub fn word(self) -> &'static str { ["Everything", "Folders", "Pictures", "Videos", "Documents", "Music", "Programs and zips"][self as usize] }
    pub fn key(self) -> &'static str { ["all", "folders", "pictures", "videos", "documents", "music", "programs"][self as usize] }
    pub fn read(s: &str) -> Option<Group> { Group::EVERY.into_iter().find(|g| g.key() == s) }
    pub fn has(self, k: Kind) -> bool {
        use Kind::*;
        match self { Group::All => true, Group::Folders => k == Folder, Group::Pictures => k == Picture, Group::Videos => k == Video, Group::Documents => matches!(k, Pdf | Document | Sheet | Slides | Page), Group::Music => k == Audio, Group::Programs => matches!(k, Program | Archive) }
    }
}
/// Folders whose insides nobody looks for. They are listed but not walked.
pub fn pruned(lower: &str) -> bool {
    matches!(lower, "node_modules" | ".git" | "__pycache__" | ".next" | ".turbo" | ".pnpm-store" | ".gradle" | ".venv" | "venv" | "site-packages" | "winsxs" | "$recycle.bin" | "system volume information" | "servicing" | "driverstore" | ".cargo" | ".rustup" | "inetcache" | "cachedata" | "code cache" | "gpucache" | "cache_data" | "shadercache" | ".godot" | ".cxx")
}
/// Stores of downloaded parts, millions of files with codes for names. Only skipped inside a
/// program's own folders: a project may well have a folder called this.
pub fn cache(lower: &str) -> bool { matches!(lower, "cache" | "caches" | "_cacache" | "pnpm-store" | "bun-install-cache") }
/// Folders that are walked and can be found, but never push themselves forward.
pub fn quiet(lower: &str) -> bool {
    matches!(lower, "windows" | "program files" | "program files (x86)" | "programdata" | "appdata" | "target" | "dist" | "build" | ".cache" | "temp" | "tmp" | "intermediates" | "steamapps" | "vendor" | "$windows.~bt" | "windows.old" | "recovery" | "coverage" | "test-results")
        || (lower.starts_with('.') && lower.len() > 1)
}
