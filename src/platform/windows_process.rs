// SPDX-License-Identifier: GPL-3.0-or-later
// A running game: its process, its modules, and a DLL loaded in it (LoadLibraryW, called by a thread started there), as
// every mod injector does. Plain Windows calls.
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

type Handle = *mut c_void;

#[repr(C)]
struct ProcessEntry {
    size: u32, usage: u32, pid: u32, heap: usize, module: u32, threads: u32, parent: u32, priority: i32, flags: u32, exe: [u16; 260],
}
#[repr(C)]
struct ModuleEntry {
    size: u32, module: u32, pid: u32, usage: u32, usage_here: u32, base: *mut u8, base_size: u32, handle: Handle, name: [u16; 256], path: [u16; 260],
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(s: Handle, e: *mut ProcessEntry) -> i32;
    fn Process32NextW(s: Handle, e: *mut ProcessEntry) -> i32;
    fn Module32FirstW(s: Handle, e: *mut ModuleEntry) -> i32;
    fn Module32NextW(s: Handle, e: *mut ModuleEntry) -> i32;
    fn CloseHandle(h: Handle) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn IsWow64Process(h: Handle, wow: *mut i32) -> i32;
    fn VirtualAllocEx(h: Handle, at: *const c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualFreeEx(h: Handle, at: *mut c_void, size: usize, kind: u32) -> i32;
    fn WriteProcessMemory(h: Handle, at: *mut c_void, from: *const c_void, size: usize, written: *mut usize) -> i32;
    fn CreateRemoteThread(h: Handle, attr: *const c_void, stack: usize, start: *const c_void, arg: *mut c_void, flags: u32, id: *mut u32) -> Handle;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn GetProcAddress(m: Handle, name: *const u8) -> *const c_void;
}

const INVALID: Handle = -1isize as Handle;

fn text(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())])
}

// The process running a program of that name.
pub fn find(program: &str) -> Option<u32> {
    unsafe {
        let s = CreateToolhelp32Snapshot(2, 0); // TH32CS_SNAPPROCESS
        if s == INVALID {
            return None;
        }
        let mut e: ProcessEntry = std::mem::zeroed();
        e.size = std::mem::size_of::<ProcessEntry>() as u32;
        let mut found = None;
        let mut more = Process32FirstW(s, &mut e) != 0;
        while more && found.is_none() {
            if text(&e.exe).eq_ignore_ascii_case(program) {
                found = Some(e.pid);
            }
            more = Process32NextW(s, &mut e) != 0;
        }
        CloseHandle(s);
        found
    }
}

pub fn has_module(pid: u32, name: &str) -> bool {
    unsafe {
        // The list can be refused while the process loads something: asked a few times.
        for _ in 0..10 {
            let s = CreateToolhelp32Snapshot(0x8 | 0x10, pid); // TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32
            if s == INVALID {
                std::thread::sleep(std::time::Duration::from_millis(50));
                continue;
            }
            let mut e: ModuleEntry = std::mem::zeroed();
            e.size = std::mem::size_of::<ModuleEntry>() as u32;
            let (mut found, mut more) = (false, Module32FirstW(s, &mut e) != 0);
            while more && !found {
                found = text(&e.name).eq_ignore_ascii_case(name);
                more = Module32NextW(s, &mut e) != 0;
            }
            CloseHandle(s);
            return found;
        }
        false
    }
}

pub fn load_dll(pid: u32, dll: &Path) -> Result<(), String> {
    let name = dll.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let path: Vec<u16> = dll.as_os_str().encode_wide().chain(Some(0)).collect();
    let bytes = path.len() * 2;
    let failed = |what: &str| format!("{name} : {what} ({})", std::io::Error::last_os_error());
    unsafe {
        // Create a thread, query, read, write and reserve memory.
        let h = OpenProcess(0x0002 | 0x0400 | 0x0008 | 0x0020 | 0x0010, 0, pid);
        if h.is_null() {
            return Err(failed("jeu inaccessible, peut-être lancé en administrateur"));
        }
        let r = (|| {
            let mut wow = 0;
            if IsWow64Process(h, &mut wow) != 0 && wow != 0 {
                return Err(format!("{name} : jeu 32 bits, UEVR est en 64 bits"));
            }
            let k32: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
            // kernel32 is at the same address in every 64-bit process.
            let load = GetProcAddress(GetModuleHandleW(k32.as_ptr()), c"LoadLibraryW".as_ptr().cast());
            let mem = VirtualAllocEx(h, std::ptr::null(), bytes, 0x3000, 4); // committed, read and write
            if load.is_null() || mem.is_null() {
                return Err(failed("mémoire refusée par le jeu"));
            }
            if WriteProcessMemory(h, mem, path.as_ptr().cast(), bytes, std::ptr::null_mut()) == 0 {
                let e = failed("écriture refusée par le jeu");
                VirtualFreeEx(h, mem, 0, 0x8000);
                return Err(e);
            }
            let t = CreateRemoteThread(h, std::ptr::null(), 0, load, mem, 0, std::ptr::null_mut());
            if t.is_null() {
                let e = failed("chargement refusé par le jeu");
                VirtualFreeEx(h, mem, 0, 0x8000);
                return Err(e);
            }
            let done = WaitForSingleObject(t, 60_000) == 0;
            CloseHandle(t);
            if !done {
                // Its thread may still read the path: the memory is left to it.
                return Err(format!("{name} : chargement pas terminé en 60 s"));
            }
            VirtualFreeEx(h, mem, 0, 0x8000);
            Ok(())
        })();
        CloseHandle(h);
        r?;
    }
    if has_module(pid, &name) {
        Ok(())
    } else {
        Err(format!("{name} : absent du jeu après son chargement (fichier manquant ou refus du jeu)"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_process() {
        let me = std::env::current_exe().unwrap();
        assert!(super::find(&me.file_name().unwrap().to_string_lossy()).is_some());
        assert!(super::find("no-such-program.exe").is_none());
        assert!(super::has_module(std::process::id(), "KERNEL32.dll"));
        assert!(!super::has_module(std::process::id(), "UEVRBackend.dll"));
    }
}
