//! What a file was when Tide last did something with it, so that undoing never takes another one for it.
use crate::dir;
use crate::marks::{look, number, Id};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::Path;
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*};

#[derive(Clone, Debug, PartialEq)]
pub struct Seal { id: Option<Id>, made: u64, size: u64, written: u64, /// When this was noted, on the clock that files use.
    at: u64 }
/// The clock of the disks. The finer one is a little ahead of it.
fn clock() -> u64 { unsafe { let mut t: FILETIME = std::mem::zeroed(); windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut t); (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64 } }
impl Seal {
    /// A worker's job. `None` when it is not there.
    pub fn of(p: &Path) -> Option<Seal> {
        let f = look(p)?;
        let m = f.metadata().ok()?;
        Some(Seal { id: number(&f), made: m.creation_time(), size: m.file_size(), written: m.last_write_time(), at: clock() })
    }
    /// Whether what has this name now is still that one. It may have been written in since, also by a program that saves
    /// by putting a new file in the old one's place: such a file keeps the day it was made, and the old one is no more.
    /// Drives without short names don't keep the day for programs that only rename. Then it can't be told from another file
    /// and is taken for one, so that nothing of anybody's is moved.
    pub fn same(&self, p: &Path) -> bool {
        let Some(f) = look(p) else { return false };
        match (self.id, number(&f)) {
            (Some(a), Some(b)) if a == b => true,
            (Some(a), Some(b)) => a.drive == b.drive && self.dated(&f) && !lives(&f, a.file),
            // This drive has no numbers for its files.
            _ => self.dated(&f),
        }
    }
    /// Whether something was done since with this file, or in this folder at whatever depth: written, added or taken away.
    /// When that can't be found out in three seconds, the answer is yes.
    pub fn stirred(&self, p: &Path) -> bool {
        let t = std::time::Instant::now();
        let folder = |m: &std::fs::Metadata| m.is_dir() && !m.file_type().is_symlink();
        match dir::itself(p) { Err(_) => return dir::here(p), Ok(m) if !folder(&m) => return !self.untouched(p), _ => {} }
        let mut todo = vec![p.to_path_buf()];
        while let Some(d) = todo.pop() {
            // A folder's own name may have been another one meanwhile, which says nothing about what is in it.
            if t.elapsed().as_secs() >= 3 || dir::itself(&d).map_or(true, |m| m.last_write_time() > self.at) { return true; }
            let mut new = false;
            if changes(&d, |name, attrs, at| {
                if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 && attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0 { todo.push(d.join(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(name))) } else { new |= at > self.at }
            }).is_err() || new { return true; }
        }
        false
    }
    fn dated(&self, f: &std::fs::File) -> bool { f.metadata().is_ok_and(|m| m.creation_time() == self.made) }
    /// Still that one, with nothing written in it since.
    pub fn untouched(&self, p: &Path) -> bool { Seal::of(p).is_some_and(|s| s.size == self.size && s.written == self.written) && self.same(p) }
}
/// What lies in a folder, and when Windows last saw something happen to it. A program can give a file any day it likes, but not that one.
fn changes(d: &Path, mut f: impl FnMut(&[u16], u32, u64)) -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let h = std::fs::OpenOptions::new().access_mode(FILE_LIST_DIRECTORY).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(dir::exact(d))?;
    let mut b = vec![0u64; 8 << 10];
    loop {
        if unsafe { GetFileInformationByHandleEx(h.as_raw_handle(), FileFullDirectoryInfo, b.as_mut_ptr() as *mut _, (b.len() * 8) as u32) } == 0 {
            let e = std::io::Error::last_os_error();
            return if e.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) { Ok(()) } else { Err(e) };
        }
        let mut at = 0usize;
        loop {
            // SAFETY: Windows filled the buffer with entries of this kind, each at the distance the one before it says.
            let (i, name) = unsafe { let i = &*((b.as_ptr() as *const u8).add(at) as *const FILE_FULL_DIR_INFO); (i, std::slice::from_raw_parts(std::ptr::addr_of!(i.FileName) as *const u16, i.FileNameLength as usize / 2)) };
            if !matches!(name, [46] | [46, 46]) { f(name, i.FileAttributes, i.ChangeTime.max(i.LastWriteTime) as u64); }
            if i.NextEntryOffset == 0 { break; }
            at += i.NextEntryOffset as usize;
        }
    }
}
/// Whether the file with this number is still somewhere on the drive that `near` is on.
fn lives(near: &std::fs::File, file: u128) -> bool {
    unsafe {
        let mut d: FILE_ID_DESCRIPTOR = std::mem::zeroed();
        d.dwSize = size_of::<FILE_ID_DESCRIPTOR>() as u32;
        d.Type = ExtendedFileIdType;
        d.Anonymous.ExtendedFileId = FILE_ID_128 { Identifier: file.to_le_bytes() };
        let h = OpenFileById(near.as_raw_handle(), &d, FILE_READ_ATTRIBUTES, 7, std::ptr::null(), FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
        // In use or not ours to read means that it is there.
        if h == INVALID_HANDLE_VALUE { return matches!(GetLastError(), ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION); }
        let f = std::fs::File::from_raw_handle(h);
        // Deleted, and only kept by a program that still has it open: gone, for everybody else.
        let mut i: FILE_STANDARD_INFO = std::mem::zeroed();
        GetFileInformationByHandleEx(f.as_raw_handle(), FileStandardInfo, &mut i as *mut _ as *mut _, size_of::<FILE_STANDARD_INFO>() as u32) == 0 || !i.DeletePending && i.NumberOfLinks > 0
    }
}
/// Whether it carries more than its name and what is in it: data under a name of its own, which neither a size nor an empty
/// folder shows. Where a download came from does not count. When that can't be found out, the answer is yes.
pub fn laden(p: &Path) -> bool {
    unsafe {
        let mut d: WIN32_FIND_STREAM_DATA = std::mem::zeroed();
        let h = FindFirstStreamW(dir::wide(p, "").as_ptr(), FindStreamInfoStandard, &mut d as *mut _ as *mut _, 0);
        // None at all, or a drive that knows no such thing.
        if h == INVALID_HANDLE_VALUE { return !matches!(GetLastError(), ERROR_HANDLE_EOF | ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION); }
        let mut more = false;
        loop {
            let n = d.cStreamName.iter().position(|&c| c == 0).unwrap_or(d.cStreamName.len());
            more |= !matches!(String::from_utf16_lossy(&d.cStreamName[..n]).as_str(), "::$DATA" | ":Zone.Identifier:$DATA");
            if more || FindNextStreamW(h, &mut d as *mut _ as *mut _) == 0 { break; }
        }
        FindClose(h);
        more
    }
}
/// Takes a folder away, but only one that holds nothing at all.
pub fn sweep(d: &Path) -> bool { !dir::is_link(d) && !laden(d) && std::fs::remove_dir(dir::exact(d)).is_ok() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn another_file_of_that_name_is_not_the_same() {
        let d = std::env::temp_dir().join(format!("tide-seal-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        std::fs::write(&a, "one").unwrap();
        let s = Seal::of(&a).unwrap();
        assert!(s.same(&a) && s.untouched(&a));
        std::fs::write(&a, "one more").unwrap();
        assert!(s.same(&a) && !s.untouched(&a), "written in");
        std::fs::rename(&a, &b).unwrap();
        assert!(!s.same(&a) && s.same(&b), "moved aside");
        // Windows gives a new file of an old name the old one's day for a few seconds.
        std::fs::write(&a, "other").unwrap();
        assert!(!s.same(&a), "another one in its place");
        // The way a word processor saves: a new file, the old name, the old one gone.
        std::fs::remove_file(&a).unwrap();
        std::fs::rename(&b, &a).unwrap();
        let s = Seal::of(&a).unwrap();
        let new = d.join("new.tmp");
        std::fs::write(&new, "saved").unwrap();
        std::fs::rename(&a, d.join("old.tmp")).unwrap();
        std::fs::rename(&new, &a).unwrap();
        // Another program, such as one that looks for viruses, may still have the old one open.
        let held = std::fs::File::open(d.join("old.tmp")).unwrap();
        std::fs::remove_file(d.join("old.tmp")).unwrap();
        let kept = Seal::of(&a).unwrap().made == s.made;
        assert_eq!(s.same(&a), kept, "saved by a program");
        drop(held);
        assert_eq!(s.same(&a), kept);
        // Saved the way Windows offers for it, the day is kept on every drive.
        let s = Seal::of(&a).unwrap();
        std::fs::write(&new, "again").unwrap();
        let w = |p: &Path| dir::wide(p, "");
        assert!(unsafe { ReplaceFileW(w(&a).as_ptr(), w(&new).as_ptr(), std::ptr::null(), 0, std::ptr::null(), std::ptr::null()) } != 0);
        assert!(s.same(&a) && std::fs::read(&a).unwrap() == b"again");
        assert!(!laden(&a) && !laden(&d));
        std::fs::write(format!("{}:note", a.display()), "x").unwrap();
        std::fs::write(d.join("z.txt"), "").unwrap();
        std::fs::write(format!("{}:Zone.Identifier", d.join("z.txt").display()), "x").unwrap();
        assert!(laden(&a) && !laden(&d.join("z.txt")));
        let e = d.join("empty");
        std::fs::create_dir(&e).unwrap();
        std::fs::write(format!("{}:note", e.display()), "x").unwrap();
        assert!(laden(&e) && !sweep(&e) && e.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
