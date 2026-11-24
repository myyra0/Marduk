//! Windows private-view primitives backed by the pinned USVFS runtime.
//!
//! A view is an independent copy of one installation exposed at its canonical
//! paths inside a hooked child. The reviewed mapping pairs every private tree
//! with the path the child expects, recursively, and redirects creation into the
//! private copy. Nothing here maps a library payload or a clean-install file as
//! a writable source: the first-experiment evidence in
//! `docs/research/2026-11-24-v02-usvfs.md` shows that such a mapping lets the
//! child rewrite the mapped payload.
//!
//! `docs/contracts/m2-deployment-and-launch.md` owns the guarantees; this module
//! owns the filesystem, ABI and process work and reports typed outcomes.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{
    CloseHandle, FreeLibrary, HMODULE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, GetExitCodeProcess, OpenProcess, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW, WaitForSingleObject,
};

/// The durable token for this private-view route.
pub const MODE: &str = "windows_usvfs";

/// The runtime this route is qualified against, by controller architecture.
#[cfg(target_arch = "x86_64")]
pub const DLL_NAME: &str = "usvfs_x64.dll";
#[cfg(target_arch = "x86")]
pub const DLL_NAME: &str = "usvfs_x86.dll";
#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
pub const DLL_NAME: &str = "";

#[cfg(target_arch = "x86_64")]
pub const PROXY_NAME: &str = "usvfs_proxy_x86.exe";
#[cfg(target_arch = "x86")]
pub const PROXY_NAME: &str = "usvfs_proxy_x64.exe";
#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
pub const PROXY_NAME: &str = "";

/// `LINKFLAG_CREATETARGET` from `usvfs.h`: creation, move and copy destinations
/// under the mapped tree are redirected into the private copy.
const LINKFLAG_CREATETARGET: u32 = 0x0000_0004;
/// `LINKFLAG_RECURSIVE` from `usvfs.h`.
const LINKFLAG_RECURSIVE: u32 = 0x0000_0008;

/// The reviewed mapping flags: every file under the destination resolves to the
/// private copy and every new object is created there.
pub const MAPPING_FLAGS: u32 = LINKFLAG_RECURSIVE | LINKFLAG_CREATETARGET;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
const FILE_ATTRIBUTE_READONLY: u32 = 0x0000_0001;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewError {
    /// The artifact directory, the DLL or the cross-architecture proxy is absent.
    RuntimeMissing,
    /// A shipped file does not match `SHA256SUMS`, or the loaded DLL is not the
    /// recorded one.
    RuntimeMismatch,
    /// `LoadLibraryW`, a required export, `usvfsCreateVFS` or `ConnectVFS` failed.
    RuntimeUnusable,
    /// A mapping call returned `FALSE`. The session is cleared and never spawned.
    MappingRefused,
    /// `usvfsCreateProcessHooked` refused the child. No plain launch is attempted.
    SpawnRefused,
    MissingExecutable,
    MissingSettings,
    /// A private path overlaps the root it is supposed to isolate.
    InvalidPath,
    /// The library payload changed between the review and the copy.
    SourceChanged,
    /// A reparse point or special object cannot be represented privately.
    UnsupportedObject,
    Io,
}

impl ViewError {
    pub fn reason(self) -> &'static str {
        match self {
            Self::RuntimeMissing => "the bundled USVFS runtime is incomplete",
            Self::RuntimeMismatch => "the bundled USVFS runtime does not match its recorded hash",
            Self::RuntimeUnusable => "the bundled USVFS runtime could not be loaded",
            Self::MappingRefused => "the private mapping was refused",
            Self::SpawnRefused => "the hook did not start the child",
            Self::MissingExecutable => "the launch executable is missing",
            Self::MissingSettings => "a required settings role is unavailable",
            Self::InvalidPath => "the view path is not independent of the game root",
            Self::SourceChanged => "the library payload changed before preparation",
            Self::UnsupportedObject => "the game tree holds a link or special object",
            Self::Io => "a private view operation failed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SettingsBinding {
    pub role: String,
    pub source: PathBuf,
    pub view: PathBuf,
}

/// One winner materialised at its exact relative path inside the private copy.
#[derive(Clone, Debug)]
pub struct OverlayFile {
    pub source: PathBuf,
    pub relative: String,
    pub len: u64,
    pub sha256: [u8; 32],
}

/// Everything preparation needs. The caller has already bound the installation
/// and resolved the winners against one profile revision.
#[derive(Clone, Debug)]
pub struct ViewPlan {
    pub game_root: PathBuf,
    pub data_name: String,
    pub working_directory: PathBuf,
    pub executable: PathBuf,
    pub view_root: PathBuf,
    pub output_directory: PathBuf,
    pub settings: Vec<SettingsBinding>,
    pub overlay: Vec<OverlayFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestEntry {
    pub path: Vec<u8>,
    pub len: u64,
    pub mtime: i64,
    pub mtime_nsec: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitObservation {
    Running,
    Exited,
    /// The recorded pid is no longer openable: this process is not the waiter
    /// (a restart) or the child already exited and the pid was reused.
    Gone,
}

/// The verified artifact this route loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeProof {
    pub directory: PathBuf,
    pub dll_sha256: [u8; 32],
}

impl RuntimeProof {
    /// Lowercase hex of the loaded DLL's digest, as recorded in the catalog.
    pub fn hash(&self) -> String {
        let mut out = String::with_capacity(64);
        for byte in self.dll_sha256 {
            let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{byte:02x}"));
        }
        out
    }
}

/// Verify the shipped artifact and load it once to prove every export resolves.
///
/// A missing file, a hash that differs from `SHA256SUMS`, a missing
/// cross-architecture proxy or an unresolvable export is a typed refusal.
pub fn probe(directory: &Path) -> Result<RuntimeProof, ViewError> {
    let proof = verify(directory)?;
    let runtime = Runtime::load(&proof, None)?;
    drop(runtime);
    Ok(proof)
}

/// Walk the shipped artifact against `SHA256SUMS`.
fn verify(directory: &Path) -> Result<RuntimeProof, ViewError> {
    if !directory.is_dir() {
        return Err(ViewError::RuntimeMissing);
    }
    let sums =
        fs::read_to_string(directory.join("SHA256SUMS")).map_err(|_| ViewError::RuntimeMissing)?;
    let mut dll_hash = None;
    for line in sums.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((hash, name)) = line.split_once(char::is_whitespace) else {
            return Err(ViewError::RuntimeMismatch);
        };
        let name = name.trim();
        let path = directory.join(name);
        let bytes = fs::read(&path).map_err(|_| ViewError::RuntimeMissing)?;
        let digest = Sha256::digest(&bytes);
        if hex(digest.as_slice()) != hash.to_ascii_lowercase() {
            return Err(ViewError::RuntimeMismatch);
        }
        if name == DLL_NAME {
            let mut sha256 = [0u8; 32];
            sha256.copy_from_slice(&digest);
            dll_hash = Some(sha256);
        }
    }
    let Some(dll_sha256) = dll_hash else {
        return Err(ViewError::RuntimeMissing);
    };
    // The controller injects the opposite-architecture proxy for a 32-bit child
    // in the same directory; it must be present for the route to be qualified.
    if PROXY_NAME.is_empty() || !directory.join(PROXY_NAME).is_file() {
        return Err(ViewError::RuntimeMissing);
    }
    Ok(RuntimeProof {
        directory: directory.to_path_buf(),
        dll_sha256,
    })
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{byte:02x}"));
    }
    out
}

type Parameters = *mut c_void;
type CreateParameters = unsafe extern "system" fn() -> Parameters;
type FreeParameters = unsafe extern "system" fn(Parameters);
type SetInstanceName = unsafe extern "system" fn(Parameters, *const u8);
type CreateVfs = unsafe extern "system" fn(*const c_void) -> i32;
type VoidCall = unsafe extern "system" fn();
type Link = unsafe extern "system" fn(*const u16, *const u16, u32) -> i32;
type CreateProcess = unsafe extern "system" fn(
    *const u16,
    *mut u16,
    *const c_void,
    *const c_void,
    i32,
    u32,
    *const c_void,
    *const u16,
    *const STARTUPINFOW,
    *mut PROCESS_INFORMATION,
) -> i32;
type ProcessList = unsafe extern "system" fn(*mut usize, *mut *mut u32) -> i32;
type Dump = unsafe extern "system" fn(*mut i8, *mut usize) -> i32;

// The runtime documents that the process-list buffer is released with the C
// runtime's `free`; the pinned build links the shared CRT (`VCRUNTIME140.dll`,
// `api-ms-win-crt-heap`), so the process heap owns the allocation.
unsafe extern "C" {
    fn free(pointer: *mut c_void);
}

struct Api {
    module: HMODULE,
    create_parameters: CreateParameters,
    free_parameters: FreeParameters,
    set_instance_name: SetInstanceName,
    create_vfs: CreateVfs,
    connect_vfs: CreateVfs,
    disconnect_vfs: VoidCall,
    clear_mappings: VoidCall,
    link_file: Link,
    link_directory: Link,
    create_process: CreateProcess,
    process_list: ProcessList,
    dump: Dump,
}

impl Api {
    fn load(directory: &Path) -> Result<Api, ViewError> {
        let path = directory.join(DLL_NAME);
        let wide = wide(path.as_os_str());
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if module.is_null() {
            return Err(ViewError::RuntimeUnusable);
        }
        let api = unsafe {
            Ok::<Api, ViewError>(Api {
                module,
                create_parameters: symbol(module, b"usvfsCreateParameters\0")?,
                free_parameters: symbol(module, b"usvfsFreeParameters\0")?,
                set_instance_name: symbol(module, b"usvfsSetInstanceName\0")?,
                create_vfs: symbol(module, b"usvfsCreateVFS\0")?,
                connect_vfs: symbol(module, b"usvfsConnectVFS\0")?,
                disconnect_vfs: symbol(module, b"usvfsDisconnectVFS\0")?,
                clear_mappings: symbol(module, b"usvfsClearVirtualMappings\0")?,
                link_file: symbol(module, b"usvfsVirtualLinkFile\0")?,
                link_directory: symbol(module, b"usvfsVirtualLinkDirectoryStatic\0")?,
                create_process: symbol(module, b"usvfsCreateProcessHooked\0")?,
                process_list: symbol(module, b"usvfsGetVFSProcessList2\0")?,
                dump: symbol(module, b"usvfsCreateVFSDump\0")?,
            })
        };
        match api {
            Ok(api) => Ok(api),
            Err(error) => {
                unsafe { FreeLibrary(module) };
                Err(error)
            }
        }
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.module) };
    }
}

unsafe fn symbol<T>(module: HMODULE, name: &'static [u8]) -> Result<T, ViewError> {
    let address = unsafe { GetProcAddress(module, name.as_ptr()) };
    let Some(address) = address else {
        return Err(ViewError::RuntimeUnusable);
    };
    Ok(unsafe { std::mem::transmute_copy(&address) })
}

/// The loaded runtime. Held only for one operation: mappings and the spawn share
/// one connected VFS, then the controller disconnects.
pub struct Runtime {
    api: Api,
    proof: RuntimeProof,
}

impl Runtime {
    /// Load the shipped runtime, refusing a directory or hash that differs from
    /// the reviewed artifact.
    pub fn open(directory: &Path, expected: Option<&[u8; 32]>) -> Result<Self, ViewError> {
        let proof = verify(directory)?;
        Self::load(&proof, expected)
    }

    fn load(proof: &RuntimeProof, expected: Option<&[u8; 32]>) -> Result<Self, ViewError> {
        if expected.is_some_and(|hash| *hash != proof.dll_sha256) {
            return Err(ViewError::RuntimeMismatch);
        }
        Ok(Self {
            api: Api::load(&proof.directory)?,
            proof: proof.clone(),
        })
    }

    pub fn proof(&self) -> &RuntimeProof {
        &self.proof
    }

    /// Create a fresh VFS under a new instance name. Any previous instance with
    /// that name is reset first.
    pub fn create(&self, instance: &str) -> Result<Session<'_>, ViewError> {
        self.connect_with(instance, true)
    }

    /// Attach to an existing VFS without resetting its mappings; used to read the
    /// participant list and to prove that a failed session left no mappings.
    pub fn connect(&self, instance: &str) -> Result<Session<'_>, ViewError> {
        self.connect_with(instance, false)
    }

    fn connect_with(&self, instance: &str, reset: bool) -> Result<Session<'_>, ViewError> {
        let mut name = instance.as_bytes().to_vec();
        name.push(0);
        let parameters = unsafe { (self.api.create_parameters)() };
        if parameters.is_null() {
            return Err(ViewError::RuntimeUnusable);
        }
        unsafe { (self.api.set_instance_name)(parameters, name.as_ptr()) };
        let connected = unsafe {
            if reset {
                (self.api.create_vfs)(parameters)
            } else {
                (self.api.connect_vfs)(parameters)
            }
        };
        unsafe { (self.api.free_parameters)(parameters) };
        if connected == 0 {
            return Err(ViewError::RuntimeUnusable);
        }
        Ok(Session {
            api: &self.api,
            failed: false,
            spawned: false,
            clear_on_drop: reset,
        })
    }
}

/// One connected VFS. Disconnecting clears the mappings and releases the
/// controller's connection; a live child keeps its own connection.
pub struct Session<'a> {
    api: &'a Api,
    failed: bool,
    spawned: bool,
    /// A created session owns the mappings until a child takes them over; an
    /// attached session never clears them, because a live child may be using
    /// them.
    clear_on_drop: bool,
}

impl Session<'_> {
    /// Map one complete private tree over the path the child expects.
    ///
    /// A refused mapping clears every mapping of this session and poisons it: a
    /// later [`Self::spawn`] refuses instead of running a partially prepared
    /// view.
    pub fn map_directory(&mut self, source: &Path, destination: &Path) -> Result<(), ViewError> {
        let source = canonical(source)?;
        let destination = canonical(destination)?;
        let source = wide(source.as_os_str());
        let destination = wide(destination.as_os_str());
        let mapped = unsafe {
            (self.api.link_directory)(source.as_ptr(), destination.as_ptr(), MAPPING_FLAGS) != 0
        };
        self.finish_mapping(mapped)
    }

    /// Map one file over one destination path. It is used by the mapping-failure
    /// proof and never by the shipped route: a mapped library payload is
    /// writable by the child (experiment row S3).
    pub fn map_file(&mut self, source: &Path, destination: &Path) -> Result<(), ViewError> {
        let source = canonical(source)?;
        let destination = canonical(destination)?;
        let source = wide(source.as_os_str());
        let destination = wide(destination.as_os_str());
        let mapped = unsafe { (self.api.link_file)(source.as_ptr(), destination.as_ptr(), 0) != 0 };
        self.finish_mapping(mapped)
    }

    fn finish_mapping(&mut self, mapped: bool) -> Result<(), ViewError> {
        if mapped {
            return Ok(());
        }
        self.failed = true;
        unsafe { (self.api.clear_mappings)() };
        Err(ViewError::MappingRefused)
    }

    /// Start the reviewed child through the hook. No environment override is
    /// passed, so the child inherits the client's environment.
    pub fn spawn(&mut self, plan: &ViewPlan) -> Result<u32, ViewError> {
        self.spawn_with(plan, &[])
    }

    /// Start the reviewed child with extra environment entries. The proof lane
    /// uses this to hand its child a role; the shipped route passes none.
    pub fn spawn_with(
        &mut self,
        plan: &ViewPlan,
        variables: &[(&str, &str)],
    ) -> Result<u32, ViewError> {
        if self.failed {
            return Err(ViewError::MappingRefused);
        }
        let executable = canonical(&plan.executable)?;
        let working_directory = canonical(&plan.working_directory)?;
        if !executable.is_file() {
            return Err(ViewError::MissingExecutable);
        }
        let mut command_line: Vec<u16> = OsString::from(format!("\"{}\"", executable.display()))
            .encode_wide()
            .chain([0])
            .collect();
        let application = wide(executable.as_os_str());
        let directory = wide(working_directory.as_os_str());
        let environment = if variables.is_empty() {
            Vec::new()
        } else {
            environment_block(variables)
        };
        let environment_pointer = if environment.is_empty() {
            std::ptr::null()
        } else {
            environment.as_ptr().cast()
        };
        let startup = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let spawned = unsafe {
            (self.api.create_process)(
                application.as_ptr(),
                command_line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_UNICODE_ENVIRONMENT,
                environment_pointer,
                directory.as_ptr(),
                &startup,
                &mut process,
            )
        };
        if spawned == 0 {
            // The hook terminates a child whose injection failed and reports
            // FALSE; an uncertain outcome is never retried.
            return Err(ViewError::SpawnRefused);
        }
        let pid = process.dwProcessId;
        unsafe {
            CloseHandle(process.hThread);
            CloseHandle(process.hProcess);
        }
        // The child owns the shared mapping tree from here; the controller must
        // not clear it on the way out.
        self.spawned = true;
        self.clear_on_drop = false;
        Ok(pid)
    }

    /// The runtime's own rendering of the mapping tree, for the proof lane.
    ///
    /// It is diagnostic only: activation is proven by the child's file
    /// visibility, never by this string.
    #[doc(hidden)]
    pub fn proof_mappings(&self) -> String {
        let mut size = 0usize;
        unsafe { (self.api.dump)(std::ptr::null_mut(), &mut size) };
        let mut buffer = vec![0i8; size.saturating_add(1)];
        let mut capacity = size;
        let rendered = unsafe { (self.api.dump)(buffer.as_mut_ptr(), &mut capacity) } != 0;
        if !rendered {
            return String::new();
        }
        let bytes: Vec<u8> = buffer
            .iter()
            .take_while(|unit| **unit != 0)
            .map(|unit| *unit as u8)
            .collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Spawn an arbitrary program inside this session. The proof lane drives a
    /// 32-bit child this way; the shipped route always launches the recorded
    /// executable through [`Self::spawn`].
    #[doc(hidden)]
    pub fn spawn_proof(
        &mut self,
        program: &Path,
        arguments: &[&str],
        working_directory: &Path,
    ) -> Result<u32, ViewError> {
        if self.failed {
            return Err(ViewError::MappingRefused);
        }
        let program = canonical(program)?;
        let mut command = format!("\"{}\"", program.display());
        for argument in arguments {
            command.push(' ');
            command.push_str(argument);
        }
        let mut command_line: Vec<u16> = OsString::from(command).encode_wide().chain([0]).collect();
        let application = wide(program.as_os_str());
        let directory = wide(canonical(working_directory)?.as_os_str());
        let startup = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let spawned = unsafe {
            (self.api.create_process)(
                application.as_ptr(),
                command_line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_UNICODE_ENVIRONMENT,
                std::ptr::null(),
                directory.as_ptr(),
                &startup,
                &mut process,
            )
        };
        if spawned == 0 {
            return Err(ViewError::SpawnRefused);
        }
        let pid = process.dwProcessId;
        unsafe {
            CloseHandle(process.hThread);
            CloseHandle(process.hProcess);
        }
        self.spawned = true;
        self.clear_on_drop = false;
        Ok(pid)
    }

    /// How many hooked processes the runtime still reports for this instance.
    pub fn participants(&self) -> Result<usize, ViewError> {
        let mut count = 0usize;
        let mut buffer: *mut u32 = std::ptr::null_mut();
        let listed = unsafe { (self.api.process_list)(&mut count, &mut buffer) };
        if listed == 0 {
            if !buffer.is_null() {
                unsafe { free(buffer.cast()) };
            }
            return Err(ViewError::RuntimeUnusable);
        }
        if !buffer.is_null() {
            unsafe { free(buffer.cast()) };
        }
        Ok(count)
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        unsafe {
            if self.clear_on_drop && !self.spawned {
                (self.api.clear_mappings)();
            }
            (self.api.disconnect_vfs)();
        }
    }
}

/// Observe a recorded child without spawning. A missing handle is `Gone`; the
/// participant count is what blocks cleanup under a still-connected child.
pub struct Observation {
    pub exit: ExitObservation,
    pub participants: usize,
}

pub fn observe(directory: &Path, instance: &str, pid: u32) -> Result<Observation, ViewError> {
    let runtime = Runtime::open(directory, None)?;
    let participants = match runtime.connect(instance) {
        Ok(session) => session.participants().unwrap_or(0),
        // A VFS that no longer exists has no participants; the recorded pid
        // decides the launch state.
        Err(_) => 0,
    };
    Ok(Observation {
        exit: observe_process(pid),
        participants,
    })
}

fn observe_process(pid: u32) -> ExitObservation {
    let handle = unsafe { OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return ExitObservation::Gone;
    }
    let observed = unsafe {
        match WaitForSingleObject(handle, 0) {
            WAIT_OBJECT_0 => ExitObservation::Exited,
            WAIT_TIMEOUT => ExitObservation::Running,
            // An error is not evidence of exit.
            _ => ExitObservation::Running,
        }
    };
    unsafe { CloseHandle(handle) };
    observed
}

/// The child's exit code, when the process object still exists.
pub fn exit_code(pid: u32) -> Option<u32> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut code = 0u32;
    let read = unsafe { GetExitCodeProcess(handle, &mut code) };
    unsafe { CloseHandle(handle) };
    (read != 0).then_some(code)
}

/// Whether the recorded process still runs. A pid that no longer opens is not
/// running.
pub fn running(pid: u32) -> bool {
    observe_process(pid) == ExitObservation::Running
}

/// Build a UTF-16 environment block: the client's environment plus `variables`.
fn environment_block(variables: &[(&str, &str)]) -> Vec<u16> {
    let mut entries: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(key, value)| {
            let key = key.into_string().ok()?;
            if key.starts_with('=') {
                return None;
            }
            Some((key, value.to_string_lossy().into_owned()))
        })
        .collect();
    for (key, value) in variables {
        entries.retain(|(name, _)| !name.eq_ignore_ascii_case(key));
        entries.push(((*key).to_owned(), (*value).to_owned()));
    }
    entries.sort_by(|left, right| {
        left.0
            .to_ascii_uppercase()
            .cmp(&right.0.to_ascii_uppercase())
    });
    let mut block = Vec::new();
    for (key, value) in entries {
        for unit in OsString::from(format!("{key}={value}")).encode_wide() {
            block.push(unit);
        }
        block.push(0);
    }
    block.push(0);
    block
}

/// The private copy that is mapped over `plan.game_root`.
pub fn mapped_root(plan: &ViewPlan) -> PathBuf {
    plan.view_root.join("root")
}

/// Copy the bound installation and its settings roles into the private view,
/// then overlay the resolved winners.
pub fn prepare(plan: &ViewPlan) -> Result<Vec<ManifestEntry>, ViewError> {
    if overlaps(&plan.game_root, &plan.view_root) {
        return Err(ViewError::InvalidPath);
    }
    let data = plan.game_root.join(&plan.data_name);
    match fs::symlink_metadata(&data) {
        Ok(metadata) if metadata.is_dir() && !is_reparse(&metadata) => {}
        _ => return Err(ViewError::InvalidPath),
    }
    if !plan.executable.starts_with(&plan.game_root) {
        return Err(ViewError::MissingExecutable);
    }
    match fs::symlink_metadata(&plan.executable) {
        Ok(metadata) if metadata.is_file() && !is_reparse(&metadata) => {}
        _ => return Err(ViewError::MissingExecutable),
    }

    // Create and prove the app-owned view root before writing beneath it.
    let handle =
        crate::open_private_directory(&plan.view_root).map_err(|_| ViewError::InvalidPath)?;
    drop(handle);

    let root = plan.view_root.join("root");
    let settings_root = plan.view_root.join("settings");
    remove_if_present(&root)?;
    remove_if_present(&settings_root)?;
    fs::create_dir(&root).map_err(|_| ViewError::Io)?;
    fs::create_dir(&settings_root).map_err(|_| ViewError::Io)?;

    copy_tree(&plan.game_root, &root)?;
    for setting in &plan.settings {
        if !setting.source.is_dir() {
            return Err(ViewError::MissingSettings);
        }
        fs::create_dir_all(&setting.view).map_err(|_| ViewError::Io)?;
        copy_tree(&setting.source, &setting.view)?;
    }

    let data_view = root.join(&plan.data_name);
    for overlay in &plan.overlay {
        let destination = join_relative(&data_view, &overlay.relative)?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|_| ViewError::Io)?;
        }
        make_writable(&destination)?;
        let (len, sha256) = copy_file(&overlay.source, &destination)?;
        if len != overlay.len || sha256 != overlay.sha256 {
            let _ = fs::remove_file(&destination);
            return Err(ViewError::SourceChanged);
        }
    }

    let mut manifest = Vec::new();
    walk_files(&root, b"root/", &mut manifest)?;
    for setting in &plan.settings {
        let prefix = format!("settings/{}/", setting.role);
        walk_files(&setting.view, prefix.as_bytes(), &mut manifest)?;
    }
    manifest.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(manifest)
}

/// Copy files that are new or differ from the prepared manifest into the
/// recorded output role, preserving their relative paths. Repeat capture writes
/// the same bytes to the same names.
pub fn capture(plan: &ViewPlan, manifest: &[ManifestEntry]) -> Result<Vec<Vec<u8>>, ViewError> {
    let known: std::collections::BTreeMap<&[u8], (u64, i64, u32)> = manifest
        .iter()
        .map(|entry| {
            (
                entry.path.as_slice(),
                (entry.len, entry.mtime, entry.mtime_nsec),
            )
        })
        .collect();
    let mut captured = Vec::new();
    let data_view = plan.view_root.join("root").join(&plan.data_name);
    capture_area(
        &data_view,
        format!("root/{}/", plan.data_name).as_bytes(),
        &plan.output_directory.join(&plan.data_name),
        &known,
        &mut captured,
    )?;
    for setting in &plan.settings {
        capture_area(
            &setting.view,
            format!("settings/{}/", setting.role).as_bytes(),
            &plan.output_directory.join(&setting.role),
            &known,
            &mut captured,
        )?;
    }
    Ok(captured)
}

fn capture_area(
    source_root: &Path,
    key_prefix: &[u8],
    output_root: &Path,
    known: &std::collections::BTreeMap<&[u8], (u64, i64, u32)>,
    captured: &mut Vec<Vec<u8>>,
) -> Result<(), ViewError> {
    let mut entries = Vec::new();
    walk_regular(source_root, |relative, path, metadata| {
        entries.push((
            relative.to_vec(),
            path.to_path_buf(),
            metadata.len(),
            modified(metadata),
        ));
    })?;
    for (relative, source, len, (mtime, mtime_nsec)) in entries {
        let mut key = key_prefix.to_vec();
        key.extend_from_slice(&relative);
        let changed =
            known
                .get(key.as_slice())
                .map_or(true, |(known_len, known_mtime, known_nsec)| {
                    *known_len != len || *known_mtime != mtime || *known_nsec != mtime_nsec
                });
        if !changed {
            continue;
        }
        let destination = output_root.join(OsString::from(
            String::from_utf8_lossy(&relative).into_owned(),
        ));
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|_| ViewError::Io)?;
        }
        make_writable(&destination)?;
        copy_file(&source, &destination)?;
        captured.push(key);
    }
    Ok(())
}

/// Remove the private view tree. The caller has proved no child participates.
pub fn remove_view(view_root: &Path) -> Result<(), ViewError> {
    match fs::remove_dir_all(view_root) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ViewError::Io),
    }
}

fn overlaps(left: &Path, right: &Path) -> bool {
    left == right || left.starts_with(right) || right.starts_with(left)
}

/// USVFS matches destination spellings exactly, so every path handed to the ABI
/// is absolute and `..`-free. `\\?\` prefixes are removed because the hook's
/// own canonical form does not carry them.
fn canonical(path: &Path) -> Result<PathBuf, ViewError> {
    let absolute = std::path::absolute(path).map_err(|_| ViewError::InvalidPath)?;
    let text = absolute.to_string_lossy();
    let trimmed = text.strip_prefix(r"\\?\").unwrap_or(&text);
    Ok(PathBuf::from(trimmed))
}

fn join_relative(root: &Path, relative: &str) -> Result<PathBuf, ViewError> {
    let mut path = root.to_path_buf();
    for component in relative.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(ViewError::InvalidPath);
        }
        path.push(component);
    }
    Ok(path)
}

fn is_reparse(metadata: &fs::Metadata) -> bool {
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

fn modified(metadata: &fs::Metadata) -> (i64, u32) {
    match metadata.modified() {
        Ok(time) => match time.duration_since(UNIX_EPOCH) {
            Ok(duration) => (duration.as_secs() as i64, duration.subsec_nanos()),
            Err(_) => (0, 0),
        },
        Err(_) => (0, 0),
    }
}

fn remove_if_present(path: &Path) -> Result<(), ViewError> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ViewError::Io),
    }
}

fn copy_tree(source: &Path, destination: &Path) -> Result<(), ViewError> {
    let metadata = fs::symlink_metadata(source).map_err(|_| ViewError::Io)?;
    if is_reparse(&metadata) || metadata.file_type().is_symlink() {
        return Err(ViewError::UnsupportedObject);
    }
    if !metadata.is_dir() {
        return Err(ViewError::UnsupportedObject);
    }
    let mut entries: Vec<_> = fs::read_dir(source)
        .map_err(|_| ViewError::Io)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| ViewError::Io)?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let metadata = fs::symlink_metadata(&from).map_err(|_| ViewError::Io)?;
        if is_reparse(&metadata) || metadata.file_type().is_symlink() {
            return Err(ViewError::UnsupportedObject);
        }
        if metadata.is_dir() {
            fs::create_dir(&to).map_err(|_| ViewError::Io)?;
            copy_tree(&from, &to)?;
            continue;
        }
        if !metadata.is_file() {
            return Err(ViewError::UnsupportedObject);
        }
        copy_file(&from, &to)?;
    }
    Ok(())
}

/// Copy one regular file and return the digest of the bytes that landed.
fn copy_file(source: &Path, destination: &Path) -> Result<(u64, [u8; 32]), ViewError> {
    let mut input = fs::File::open(source).map_err(|_| ViewError::Io)?;
    let metadata = input.metadata().map_err(|_| ViewError::Io)?;
    if !metadata.is_file() {
        return Err(ViewError::UnsupportedObject);
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(destination)
        .map_err(|_| ViewError::Io)?;
    let mut hasher = Sha256::new();
    let mut len = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = input.read(&mut buffer).map_err(|_| ViewError::Io)?;
        if read == 0 {
            break;
        }
        output
            .write_all(&buffer[..read])
            .map_err(|_| ViewError::Io)?;
        hasher.update(&buffer[..read]);
        len += read as u64;
    }
    output.sync_all().map_err(|_| ViewError::Io)?;
    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&hasher.finalize());
    Ok((len, sha256))
}

/// Clear a read-only attribute so an overlay or capture replaces the file it
/// must own. A missing destination is not an error.
fn make_writable(path: &Path) -> Result<(), ViewError> {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if metadata.file_attributes() & FILE_ATTRIBUTE_READONLY == 0 {
        return Ok(());
    }
    let mut permissions = metadata.permissions();
    permissions.set_readonly(false);
    fs::set_permissions(path, permissions).map_err(|_| ViewError::Io)
}

fn walk_files(root: &Path, prefix: &[u8], out: &mut Vec<ManifestEntry>) -> Result<(), ViewError> {
    walk_regular(root, |relative, _path, metadata| {
        let mut path = prefix.to_vec();
        path.extend_from_slice(relative);
        let (mtime, mtime_nsec) = modified(metadata);
        out.push(ManifestEntry {
            path,
            len: metadata.len(),
            mtime,
            mtime_nsec,
        });
    })
}

/// Visit every regular file beneath `root` in a stable order. A link or special
/// object is refused rather than followed or captured.
fn walk_regular(
    root: &Path,
    mut visit: impl FnMut(&[u8], &Path, &fs::Metadata),
) -> Result<(), ViewError> {
    fn walk(
        directory: &Path,
        relative: &mut Vec<u8>,
        visit: &mut impl FnMut(&[u8], &Path, &fs::Metadata),
    ) -> Result<(), ViewError> {
        let mut entries: Vec<_> = fs::read_dir(directory)
            .map_err(|_| ViewError::Io)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| ViewError::Io)?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(|_| ViewError::Io)?;
            if is_reparse(&metadata) || metadata.file_type().is_symlink() {
                return Err(ViewError::UnsupportedObject);
            }
            let name = entry
                .file_name()
                .to_string_lossy()
                .into_owned()
                .into_bytes();
            let saved = relative.len();
            if !relative.is_empty() {
                relative.push(b'/');
            }
            relative.extend_from_slice(&name);
            if metadata.is_dir() {
                walk(&path, relative, visit)?;
            } else if metadata.is_file() {
                visit(relative, &path, &metadata);
            } else {
                return Err(ViewError::UnsupportedObject);
            }
            relative.truncate(saved);
        }
        Ok(())
    }
    if !root.is_dir() {
        return Ok(());
    }
    let mut relative = Vec::new();
    walk(root, &mut relative, &mut visit)
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_join_rejects_escapes() {
        let root = Path::new(r"C:\view\root\Data");
        assert!(join_relative(root, "textures/a.dds").is_ok());
        for bad in ["", "../a", "/abs", "a//b", "a/./b"] {
            assert!(join_relative(root, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn canonical_paths_have_no_parent_components() {
        let path = canonical(Path::new(r"C:\view\..\view\root")).unwrap();
        assert_eq!(path, PathBuf::from(r"C:\view\root"));
    }

    #[test]
    fn environment_block_is_double_terminated() {
        let block = environment_block(&[]);
        assert!(block.len() >= 2);
        assert_eq!(&block[block.len() - 2..], &[0, 0]);
    }
}
