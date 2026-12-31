//! Start an interactive shell with its own console, not the GUI's stdin.
use std::{
    ffi::OsStr,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::null,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_CONSOLE, CreateProcessW, PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTUPINFOW,
};

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

pub(super) fn open(windows: &Path, root: &Path) -> Result<(), String> {
    // cmd cannot keep a UNC working directory. PowerShell supports UNC paths.
    let unc = root.to_string_lossy().starts_with(r"\\") || root.to_string_lossy().starts_with("//");
    let (exe, line) = if unc {
        (
            windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
            "powershell.exe -NoLogo -NoProfile -NoExit",
        )
    } else {
        (windows.join(r"System32\cmd.exe"), "cmd.exe /D /K")
    };
    spawn(&exe, root, line, false)
        .map(drop)
        .map_err(|e| format!("Could not open the repository console. {e}"))
}

fn spawn(exe: &Path, root: &Path, line: &str, hidden: bool) -> io::Result<OwnedHandle> {
    let exe = wide(exe.as_os_str());
    let mut line = wide(OsStr::new(line));
    // Git for Windows also returns C:/... paths. Normalize separators only.
    let cwd = wide(
        root.components()
            .collect::<std::path::PathBuf>()
            .as_os_str(),
    );
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        dwFlags: if hidden { STARTF_USESHOWWINDOW } else { 0 },
        ..Default::default()
    };
    let mut info = PROCESS_INFORMATION::default();
    // No STARTF_USESTDHANDLES and no inherited handles: Windows supplies
    // CONIN$ / CONOUT$ for this console. The path is never shell source.
    // SAFETY: buffers are NUL terminated and live through CreateProcessW;
    // the command buffer is writable. Both returned handles are owned.
    unsafe {
        if CreateProcessW(
            exe.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NEW_CONSOLE,
            null(),
            cwd.as_ptr(),
            &startup,
            &mut info,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        drop(OwnedHandle::from_raw_handle(info.hThread));
        Ok(OwnedHandle::from_raw_handle(info.hProcess))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::windows::io::AsRawHandle, thread, time::Duration};
    use windows_sys::Win32::{
        Foundation::WAIT_TIMEOUT,
        System::Threading::{TerminateProcess, WaitForSingleObject},
    };

    #[test]
    fn console_keeps_repo_cwd_and_stays_open_without_parent_stdin() {
        let root = std::env::temp_dir().join(format!("RedGit & thử (work) {}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join(r"System32\cmd.exe");
        let output = root.join("cwd.txt");
        let git_path = root.to_string_lossy().replace('\\', "/");
        let child = spawn(
            &exe,
            Path::new(&git_path),
            "cmd.exe /D /U /K cd > cwd.txt",
            true,
        )
        .unwrap();
        let handle = child.as_raw_handle();
        for _ in 0..100 {
            if fs::metadata(&output).is_ok_and(|m| m.len() > 0) {
                break;
            }
            thread::sleep(Duration::from_millis(30));
        }
        // SAFETY: handle is the child process created only for this test.
        let running = unsafe { WaitForSingleObject(handle, 500) == WAIT_TIMEOUT };
        if running {
            unsafe {
                TerminateProcess(handle, 0);
                WaitForSingleObject(handle, 2000);
            }
        }
        let bytes = fs::read(&output).unwrap();
        let cwd = String::from_utf16(
            &bytes
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let same = Path::new(cwd.trim()).canonicalize().unwrap() == root.canonicalize().unwrap();
        fs::remove_file(output).unwrap();
        fs::remove_dir(root).unwrap();
        assert!(
            same && running,
            "The console must stay open in the selected repository"
        );
    }
}
