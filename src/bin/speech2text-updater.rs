//! Installed Windows helper. Run from a temporary copy so Inno can replace bin/.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    windows::run();
}

#[cfg(windows)]
mod windows {
    use std::{io, os::windows::ffi::OsStrExt, path::Path, ptr};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            Threading::{
                GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
            },
        },
        UI::{
            Shell::{
                SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL},
        },
    };

    const INSTALLER: &str = "speech2text-setup.exe";

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: this wrapper owns one valid Windows handle.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub(super) fn run() {
        if let Err(error) = update() {
            let caption = wide("Speech2Text update");
            let message = wide(&format!(
                "{error}\n\nYou can reopen Speech2Text or update manually from the GitHub release page."
            ));
            // SAFETY: both UTF-16 strings are NUL-terminated and live through the call.
            unsafe {
                MessageBoxW(
                    ptr::null_mut(),
                    message.as_ptr(),
                    caption.as_ptr(),
                    MB_OK | MB_ICONERROR,
                )
            };
            std::process::exit(1);
        }
    }

    fn update() -> Result<(), String> {
        let pid = std::env::args()
            .nth(1)
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|&value| value != 0 && value != std::process::id())
            .ok_or("Missing Speech2Text process ID.")?;
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let installer = executable.with_file_name(INSTALLER);
        if !installer.is_file() {
            return Err("The staged installer could not be found.".into());
        }
        let result = wait_for_app(pid).and_then(|()| run_setup(&installer));
        // This helper still has an image lock on itself, but the larger setup
        // and its Internet-zone stream can be removed after the installer exits.
        let _ = std::fs::remove_file(installer);
        result
    }

    fn wait_for_app(pid: u32) -> Result<(), String> {
        // SAFETY: requests only permission to wait, not to change the process.
        let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        if raw.is_null() {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
                // The caller started the helper, but had already exited by the
                // time Windows scheduled us and the PID was no longer valid.
                Ok(())
            } else {
                Err(format!(
                    "Could not check that Speech2Text has exited: {error}"
                ))
            };
        }
        let parent = Handle(raw);
        // SAFETY: `parent` owns the handle for the duration of this call.
        match unsafe { WaitForSingleObject(parent.0, 120_000) } {
            WAIT_OBJECT_0 => Ok(()),
            WAIT_TIMEOUT => Err("Speech2Text did not exit. The installer was not started.".into()),
            _ => Err(format!(
                "Could not wait for Speech2Text to exit: {}",
                io::Error::last_os_error()
            )),
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn run_setup(installer: &Path) -> Result<(), String> {
        let file: Vec<_> = installer.as_os_str().encode_wide().chain([0]).collect();
        let verb = wide("open");
        let parameters = wide(
            "/SP- /SILENT /NORESTART /NOCLOSEAPPLICATIONS /NORESTARTAPPLICATIONS /RESTARTEXITCODE=10",
        );
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            lpParameters: parameters.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        // SAFETY: initialize the helper's only thread for the shell operation.
        let com = unsafe { CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) };
        if com < 0 {
            return Err(format!(
                "Could not initialize the Windows shell (0x{com:08x})."
            ));
        }
        // SAFETY: `info` and its string pointers remain valid for the call.
        // Use the shell with default security checks, not a direct process spawn.
        let started = unsafe { ShellExecuteExW(&mut info) } != 0;
        let launch_error = (!started).then(io::Error::last_os_error);
        // SAFETY: balance this thread's successful CoInitializeEx, even on failure.
        unsafe { CoUninitialize() };
        if let Some(error) = launch_error {
            return Err(format!("Windows did not start the installer: {error}"));
        }
        if info.hProcess.is_null() {
            return Err("Windows did not provide an installer process handle.".into());
        }
        let setup = Handle(info.hProcess);
        let mut code = 0;
        // SAFETY: valid process handle and writable exit code; no UI on this thread.
        if unsafe { WaitForSingleObject(setup.0, INFINITE) } != WAIT_OBJECT_0
            || unsafe { GetExitCodeProcess(setup.0, &mut code) } == 0
        {
            return Err(format!(
                "Could not determine whether the update finished: {}",
                io::Error::last_os_error()
            ));
        }
        match code {
            0 => Ok(()),
            10 => Err("The installer finished and Windows requires a restart. No restart was started automatically.".into()),
            _ => Err(format!("The installer did not complete (exit code {code}).")),
        }
    }
}
