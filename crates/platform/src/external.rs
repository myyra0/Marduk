//! Starting one reviewed external program directly.
//!
//! The caller supplies an absolute executable, its argument vector including
//! `argv[0]`, and the working directory. There is no shell, batch interpreter
//! or PATH lookup: Linux receives `execve` and Windows receives
//! `CreateProcessW` with the exact application path. A file that the kernel
//! would reinterpret through an interpreter is therefore judged as itself.
//!
//! The started program is detached from Marduk's process tree. On Linux a
//! double fork reparents it away from Marduk and the intermediate child is
//! reaped before the call returns, so Marduk accumulates no zombie and never
//! learns the program's exit status. On Windows the process and thread handles
//! are closed as soon as the start is reported.
//!
//! A start the operating system refuses, including `ENOEXEC` on Linux, is
//! [`RootError::Io`]. The call returns as soon as the program has started; it
//! never waits for the program to finish.

use std::ffi::OsString;
use std::path::Path;

use marduk_core::root_identity::RootError;

/// Whether the effective user may start `path` as a native program now.
///
/// Linux asks the kernel with `faccessat2(AT_EACCESS, X_OK)`, so an execute bit
/// that belongs only to another user, group or ACL entry does not count.
/// Windows has one native program form, so the name must end in `.exe` and the
/// exact path must open with execute access. This is the review check; the start
/// itself still asks the operating system.
pub fn native_program_executable(path: &Path) -> Result<bool, RootError> {
    #[cfg(target_os = "linux")]
    {
        linux::can_execute(path)
    }
    #[cfg(windows)]
    {
        windows::native_executable(path)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = path;
        Err(RootError::UnsupportedTarget(
            marduk_core::root_identity::UnsupportedReason::Configuration,
        ))
    }
}

/// Start `executable` with `argv` in `working_directory` and return its pid.
pub fn spawn_external(
    executable: &Path,
    argv: &[OsString],
    working_directory: &Path,
) -> Result<u32, RootError> {
    #[cfg(target_os = "linux")]
    {
        linux::spawn(executable, argv, working_directory)
    }
    #[cfg(windows)]
    {
        windows::spawn(executable, argv, working_directory)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (executable, argv, working_directory);
        Err(RootError::UnsupportedTarget(
            marduk_core::root_identity::UnsupportedReason::Configuration,
        ))
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::{CStr, CString, OsString};
    use std::io;
    use std::mem::size_of;
    use std::os::raw::c_int;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use marduk_core::root_identity::RootError;

    /// `AT_EACCESS` is the effective-id bit of the access flags; the libc crate
    /// does not export it for Linux.
    const AT_EACCESS: c_int = 0x200;

    unsafe extern "C" {
        fn faccessat(
            dirfd: c_int,
            pathname: *const libc::c_char,
            mode: c_int,
            flags: c_int,
        ) -> c_int;
        static mut environ: *mut *mut libc::c_char;
    }

    pub(super) fn can_execute(path: &Path) -> Result<bool, RootError> {
        let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| RootError::Io)?;
        let mut result = unsafe {
            libc::syscall(
                libc::SYS_faccessat2,
                libc::AT_FDCWD,
                path.as_ptr(),
                libc::X_OK,
                AT_EACCESS,
            ) as c_int
        };
        if result < 0 && errno() == libc::ENOSYS {
            // Kernels before 5.8 have no faccessat2; the C library implements
            // the same effective-id check.
            result = unsafe { faccessat(libc::AT_FDCWD, path.as_ptr(), libc::X_OK, AT_EACCESS) };
        }
        if result == 0 {
            return Ok(true);
        }
        match errno() {
            libc::EACCES | libc::ENOENT | libc::ENOTDIR | libc::ELOOP => Ok(false),
            _ => Err(RootError::Io),
        }
    }

    pub(super) fn spawn(
        executable: &Path,
        argv: &[OsString],
        working_directory: &Path,
    ) -> Result<u32, RootError> {
        let executable =
            CString::new(executable.as_os_str().as_bytes()).map_err(|_| RootError::Io)?;
        let working_directory =
            CString::new(working_directory.as_os_str().as_bytes()).map_err(|_| RootError::Io)?;
        let mut arguments = argv
            .iter()
            .map(|argument| {
                CString::new(argument.as_os_str().as_bytes()).map_err(|_| RootError::Io)
            })
            .collect::<Result<Vec<_>, _>>()?;
        if arguments.is_empty() {
            arguments.push(executable.clone());
        }
        let mut argument_pointers: Vec<*const libc::c_char> =
            arguments.iter().map(|argument| argument.as_ptr()).collect();
        argument_pointers.push(std::ptr::null());

        let (pid_reader, pid_writer) = pipe()?;
        let (status_reader, status_writer) = match pipe() {
            Ok(pipe) => pipe,
            Err(error) => {
                close(pid_reader);
                close(pid_writer);
                return Err(error);
            }
        };

        let intermediate = unsafe { libc::fork() };
        if intermediate < 0 {
            for descriptor in [pid_reader, pid_writer, status_reader, status_writer] {
                close(descriptor);
            }
            return Err(RootError::Io);
        }
        if intermediate == 0 {
            close(pid_reader);
            close(status_reader);
            unsafe {
                detached_exec(
                    &executable,
                    &argument_pointers,
                    &working_directory,
                    pid_writer,
                    status_writer,
                )
            }
        }

        close(pid_writer);
        close(status_writer);
        let mut pid_bytes = [0u8; size_of::<u32>()];
        let pid_reported = read_full(pid_reader, &mut pid_bytes).is_ok();
        close(pid_reader);
        // The intermediate exits immediately after the second fork. Reaping it
        // here is bounded by that exit, not by the started program's lifetime.
        reap(intermediate);
        let mut status = [0u8; size_of::<c_int>()];
        let refused = read_until_eof(status_reader, &mut status).is_ok_and(|len| len > 0);
        close(status_reader);

        if !pid_reported || refused {
            return Err(RootError::Io);
        }
        let pid = u32::from_ne_bytes(pid_bytes);
        if pid == 0 {
            return Err(RootError::Io);
        }
        Ok(pid)
    }

    /// `execve` without a return into Marduk. The called program is the
    /// grandchild: the intermediate reports its pid and exits, so the program
    /// is reparented instead of becoming Marduk's child to reap.
    ///
    /// Only async-signal-safe calls run between the fork and the exec.
    unsafe fn detached_exec(
        executable: &CStr,
        argument_pointers: &[*const libc::c_char],
        working_directory: &CStr,
        pid_writer: c_int,
        status_writer: c_int,
    ) -> ! {
        // Own session, so the program is also outside Marduk's terminal and
        // process group. Failure leaves the start usable.
        unsafe { libc::setsid() };
        let program = unsafe { libc::fork() };
        if program < 0 {
            // A zero pid tells the parent that no program was started.
            unsafe { write_bytes(pid_writer, &0u32.to_ne_bytes()) };
            unsafe { libc::_exit(1) };
        }
        if program > 0 {
            unsafe { write_bytes(pid_writer, &(program as u32).to_ne_bytes()) };
            close(pid_writer);
            close(status_writer);
            unsafe { libc::_exit(0) };
        }

        close(pid_writer);
        if unsafe { libc::chdir(working_directory.as_ptr()) } != 0 {
            refuse(status_writer);
        }
        unsafe {
            libc::execve(
                executable.as_ptr(),
                argument_pointers.as_ptr(),
                environ as *const *const libc::c_char,
            );
        }
        refuse(status_writer);
    }

    /// Report the current `errno` and leave. The errno is captured before the
    /// write, since the write itself may change it.
    fn refuse(status_writer: c_int) -> ! {
        let error = errno();
        unsafe { write_bytes(status_writer, &error.to_ne_bytes()) };
        unsafe { libc::_exit(127) };
    }

    fn pipe() -> Result<(c_int, c_int), RootError> {
        let mut descriptors = [0 as c_int; 2];
        if unsafe { libc::pipe2(descriptors.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            return Err(RootError::Io);
        }
        Ok((descriptors[0], descriptors[1]))
    }

    fn close(descriptor: c_int) {
        unsafe { libc::close(descriptor) };
    }

    fn reap(process: c_int) {
        loop {
            let result = unsafe { libc::waitpid(process, std::ptr::null_mut(), 0) };
            if result >= 0 || errno() != libc::EINTR {
                return;
            }
        }
    }

    fn read_full(descriptor: c_int, buffer: &mut [u8]) -> io::Result<()> {
        let mut filled = 0;
        while filled < buffer.len() {
            let read = unsafe {
                libc::read(
                    descriptor,
                    buffer[filled..].as_mut_ptr().cast(),
                    buffer.len() - filled,
                )
            };
            if read > 0 {
                filled += read as usize;
            } else if read == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            } else if errno() == libc::EINTR {
                continue;
            } else {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    /// Read until the writer closes or the buffer fills. The report is one
    /// `errno`, so filling the buffer ends the read.
    fn read_until_eof(descriptor: c_int, buffer: &mut [u8]) -> io::Result<usize> {
        let mut filled = 0;
        while filled < buffer.len() {
            let read = unsafe {
                libc::read(
                    descriptor,
                    buffer[filled..].as_mut_ptr().cast(),
                    buffer.len() - filled,
                )
            };
            if read > 0 {
                filled += read as usize;
            } else if read == 0 {
                break;
            } else if errno() == libc::EINTR {
                continue;
            } else {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(filled)
    }

    unsafe fn write_bytes(descriptor: c_int, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let written = unsafe { libc::write(descriptor, bytes.as_ptr().cast(), bytes.len()) };
            if written > 0 {
                bytes = &bytes[written as usize..];
            } else if written < 0 && errno() == libc::EINTR {
                continue;
            } else {
                return;
            }
        }
    }

    fn errno() -> c_int {
        unsafe { *libc::__errno_location() }
    }
}

#[cfg(windows)]
mod windows {
    use std::ffi::{OsStr, OsString};
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use marduk_core::root_identity::RootError;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, GetLastError,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_EXECUTE, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW,
    };

    /// Execute is an access right in the NTFS ACL, not a file attribute: a
    /// readable program with execute denied otherwise passes a suffix check and
    /// fails only at `CreateProcessW`.
    const EXECUTE_ACCESS: u32 = FILE_EXECUTE | FILE_READ_ATTRIBUTES;
    // The check must not take the file away from an ordinary read or save.
    const EXECUTE_SHARE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

    /// Whether the effective token may start the exact `path` as a native
    /// program. The suffix is the native program form and the open asks the ACL
    /// for execute access; the handle is closed before returning.
    pub(super) fn native_executable(path: &Path) -> Result<bool, RootError> {
        if !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
        {
            return Ok(false);
        }
        let application = wide_null(path.as_os_str())?;
        let handle = unsafe {
            CreateFileW(
                application.as_ptr(),
                EXECUTE_ACCESS,
                EXECUTE_SHARE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return match unsafe { GetLastError() } {
                // A path that vanished after the caller's metadata check or a
                // token without execute is "not executable", not a native fault.
                ERROR_ACCESS_DENIED | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
                _ => Err(RootError::Io),
            };
        }
        unsafe { CloseHandle(handle) };
        Ok(true)
    }

    pub(super) fn spawn(
        executable: &Path,
        argv: &[OsString],
        working_directory: &Path,
    ) -> Result<u32, RootError> {
        let application = wide_null(executable.as_os_str())?;
        let directory = wide_null(working_directory.as_os_str())?;
        let mut command_line = Vec::new();
        for (index, argument) in argv.iter().enumerate() {
            if index > 0 {
                command_line.push(b' ' as u16);
            }
            quote(&mut command_line, argument.as_os_str())?;
        }
        if argv.is_empty() {
            quote(&mut command_line, executable.as_os_str())?;
        }
        command_line.push(0);

        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        let started = unsafe {
            CreateProcessW(
                application.as_ptr(),
                command_line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
                std::ptr::null(),
                directory.as_ptr(),
                &startup,
                &mut process,
            )
        };
        if started == 0 {
            return Err(RootError::Io);
        }
        unsafe { CloseHandle(process.hThread) };
        unsafe { CloseHandle(process.hProcess) };
        Ok(process.dwProcessId)
    }

    fn wide_null(value: &OsStr) -> Result<Vec<u16>, RootError> {
        let mut units: Vec<u16> = value.encode_wide().collect();
        if units.contains(&0) {
            return Err(RootError::Io);
        }
        units.push(0);
        Ok(units)
    }

    /// Quote one argument by the rules `CommandLineToArgvW` reverses, so an
    /// argument with spaces, quotes or trailing backslashes stays one argument.
    fn quote(out: &mut Vec<u16>, argument: &OsStr) -> Result<(), RootError> {
        let units: Vec<u16> = argument.encode_wide().collect();
        if units.contains(&0) {
            return Err(RootError::Io);
        }
        out.push(b'"' as u16);
        let mut backslashes = 0;
        for unit in units {
            if unit == b'\\' as u16 {
                backslashes += 1;
                continue;
            }
            if unit == b'"' as u16 {
                for _ in 0..backslashes * 2 + 1 {
                    out.push(b'\\' as u16);
                }
            } else {
                for _ in 0..backslashes {
                    out.push(b'\\' as u16);
                }
            }
            out.push(unit);
            backslashes = 0;
        }
        for _ in 0..backslashes * 2 {
            out.push(b'\\' as u16);
        }
        out.push(b'"' as u16);
        Ok(())
    }
}
