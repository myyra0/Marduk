//! Windows private-view primitives backed by the pinned USVFS runtime.
//!
//! A view is a vanilla-only copy of one installation, exposed at its canonical
//! paths inside a hooked child. Mod winners are not copied into that tree: each
//! resolved library file is mapped directly over its target with
//! `usvfsVirtualLinkFile`, so a write to a deployed mod file changes the mod
//! folder in place ([ADR 0008](../../../docs/adr/0008-direct-mod-linking.md)).
//! The first-experiment evidence in `docs/research/2026-11-24-v02-usvfs.md` shows
//! that the file mapping itself redirects reads and writes to the library file;
//! the recursive directory mapping carries the vanilla copy and its
//! `LINKFLAG_CREATETARGET` role catches new files.
//!
//! `docs/contracts/m2-deployment-and-launch.md` owns the guarantees; this module
//! owns the filesystem, ABI and process work and reports typed outcomes.

use std::collections::BTreeSet;
use std::ffi::{c_void, OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{
    CloseHandle, FreeLibrary, HANDLE, HMODULE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, MoveFileExW, BY_HANDLE_FILE_INFORMATION,
    FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, SYNCHRONIZE,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, TerminateProcess, WaitForSingleObject,
    CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE, STARTUPINFOW,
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

/// The four shipped binaries and their reviewed digests
/// ([ADR 0009](../../../docs/adr/0009-bundle-pinned-usvfs.md)).
///
/// The connector trusts these constants, not the adjacent `SHA256SUMS`: that
/// list ships beside the binaries, so it cannot authenticate them.
const PINNED_RUNTIME: [(&str, &str); 4] = [
    (
        "usvfs_x64.dll",
        "1736d7ff7ff902fdf5b679094747f44a3dbc9084465281e66e52a16809fe9d21",
    ),
    (
        "usvfs_proxy_x64.exe",
        "5fa405548933c3f63f741278c07ff6d81f5a81b23bf332502415a8feea34fab9",
    ),
    (
        "usvfs_x86.dll",
        "47105d7bbe9e718ccdddd0d24e55016f275ac86b340226291e04e2478182aa5e",
    ),
    (
        "usvfs_proxy_x86.exe",
        "739360b0d8cfd3c91f6619c772d4a5f366bf74abf8c44fb60549d0423175dc69",
    ),
];

/// `LINKFLAG_CREATETARGET` from `usvfs.h`: creation, move and copy destinations
/// under the mapped tree are redirected into the private copy.
const LINKFLAG_CREATETARGET: u32 = 0x0000_0004;
/// `LINKFLAG_RECURSIVE` from `usvfs.h`.
const LINKFLAG_RECURSIVE: u32 = 0x0000_0008;

/// The reviewed mapping flags: every file under the destination resolves to the
/// private copy and every new object is created there.
pub const MAPPING_FLAGS: u32 = LINKFLAG_RECURSIVE | LINKFLAG_CREATETARGET;

/// How long the controller waits for the started child to attach before it
/// refuses the launch and terminates it.
const REGISTRATION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
const FILE_ATTRIBUTE_READONLY: u32 = 0x0000_0001;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewError {
    /// The artifact directory or one of the four shipped binaries is absent.
    RuntimeMissing,
    /// A shipped file does not match the digests fixed in this connector, or
    /// the loaded DLL is not the recorded one.
    RuntimeMismatch,
    /// `LoadLibraryExW`, a required export, `usvfsCreateVFS` or `ConnectVFS`
    /// failed.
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

/// Which installation root an overlay target resolves against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayRoot {
    Data,
    GameRoot,
    UserData,
}

/// One winner mapped directly from the library at its exact relative path.
#[derive(Clone, Debug)]
pub struct OverlayFile {
    pub root: OverlayRoot,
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
    /// The data child name, or empty when Data is the install root.
    pub data_name: String,
    pub working_directory: PathBuf,
    pub executable: PathBuf,
    pub view_root: PathBuf,
    pub output_directory: PathBuf,
    pub settings: Vec<SettingsBinding>,
    pub overlay: Vec<OverlayFile>,
    pub launch_args: Vec<String>,
}

/// Marker namespace for a prepared name that is a link to the approved library
/// file. The Linux route records these entries; capture skips one only while
/// the name still carries the recorded identity.
const MOD_LINK_PREFIX: &[u8] = b"linked/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestEntry {
    pub path: Vec<u8>,
    pub len: u64,
    pub mtime: i64,
    pub mtime_nsec: u32,
    /// Volume serial and file index of the prepared name, used to tell an
    /// unchanged recorded link from a replacement inode. Zero when unknown.
    pub dev: u64,
    pub ino: u64,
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
/// A missing or altered shipped binary, a missing cross-architecture proxy or
/// an unresolvable export is a typed refusal. Each of the four binaries is
/// compared with its reviewed digest in [`PINNED_RUNTIME`]; the adjacent
/// `SHA256SUMS` is not consulted.
pub fn probe(directory: &Path) -> Result<RuntimeProof, ViewError> {
    let proof = verify(directory)?;
    let runtime = Runtime::load(&proof, None)?;
    drop(runtime);
    Ok(proof)
}

/// Walk the shipped artifact against the digests fixed in this connector.
fn verify(directory: &Path) -> Result<RuntimeProof, ViewError> {
    if !directory.is_dir() {
        return Err(ViewError::RuntimeMissing);
    }
    let mut dll_hash = None;
    for (name, expected) in PINNED_RUNTIME {
        let bytes = fs::read(directory.join(name)).map_err(|_| ViewError::RuntimeMissing)?;
        let digest = Sha256::digest(&bytes);
        if hex(digest.as_slice()) != expected {
            return Err(ViewError::RuntimeMismatch);
        }
        if name == DLL_NAME {
            let mut sha256 = [0u8; 32];
            sha256.copy_from_slice(&digest);
            dll_hash = Some(sha256);
        }
    }
    // The controller injects the opposite-architecture proxy for a 32-bit child
    // in the same directory; it must be present and match for the route to be
    // qualified.
    let Some(dll_sha256) = dll_hash else {
        return Err(ViewError::RuntimeMissing);
    };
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
type InitLogging = unsafe extern "system" fn(i32);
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
type BlacklistExecutable = unsafe extern "system" fn(*const u16);

// The runtime documents that the process-list buffer is released with the C
// runtime's `free`; the pinned build links the shared CRT (`VCRUNTIME140.dll`,
// `api-ms-win-crt-heap`), so the process heap owns the allocation.
unsafe extern "C" {
    fn free(pointer: *mut c_void);
}

/// Process handles kept for the children this client started.
///
/// Windows destroys a process object when its last handle closes, so a later
/// observation of an exited child can only be `Gone` without a retained handle.
/// Holding it for the client's lifetime is what makes `observe_process` report
/// `Exited`, the exit evidence cleanup requires; a restarted client holds no
/// handle and therefore has no evidence.
static CHILDREN: std::sync::Mutex<Vec<(u32, isize)>> = std::sync::Mutex::new(Vec::new());

fn retained_child(pid: u32) -> Option<HANDLE> {
    let children = CHILDREN.lock().unwrap_or_else(|poison| poison.into_inner());
    children
        .iter()
        .find(|(other, _)| *other == pid)
        .map(|(_, handle)| *handle as HANDLE)
}

fn retain_child(pid: u32, handle: HANDLE) {
    let mut children = CHILDREN.lock().unwrap_or_else(|poison| poison.into_inner());
    children.push((pid, handle as isize));
}

fn release_child(pid: u32) {
    let mut children = CHILDREN.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some(index) = children.iter().position(|(other, _)| *other == pid) {
        let (_, handle) = children.remove(index);
        unsafe { CloseHandle(handle as HANDLE) };
    }
}

struct Api {
    /// The runtime module, loaded once and deliberately never freed: it holds
    /// process-global state (the shared log queue that a later
    /// cross-architecture injection needs) and it installs hooks in this
    /// process. Unloading it between launches breaks the next proxy.
    _module: HMODULE,
    create_parameters: CreateParameters,
    free_parameters: FreeParameters,
    set_instance_name: SetInstanceName,
    init_logging: InitLogging,
    create_vfs: CreateVfs,
    connect_vfs: CreateVfs,
    disconnect_vfs: VoidCall,
    clear_mappings: VoidCall,
    link_file: Link,
    link_directory: Link,
    create_process: CreateProcess,
    process_list: ProcessList,
    dump: Dump,
    blacklist: BlacklistExecutable,
    clear_blacklist: VoidCall,
}

impl Api {
    fn load(directory: &Path) -> Result<Api, ViewError> {
        // Resolve the controller DLL only from its own directory and system32.
        // The default search order (current directory, PATH, the application
        // directory) would let an adjacent replacement be picked up; the digests
        // were already checked against `PINNED_RUNTIME`.
        let path = canonical(&directory.join(DLL_NAME)).map_err(|_| ViewError::RuntimeUnusable)?;
        let wide = wide(path.as_os_str());
        let module = unsafe {
            LoadLibraryExW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            return Err(ViewError::RuntimeUnusable);
        }
        let api = unsafe {
            Ok::<Api, ViewError>(Api {
                _module: module,
                create_parameters: symbol(module, b"usvfsCreateParameters\0")?,
                free_parameters: symbol(module, b"usvfsFreeParameters\0")?,
                set_instance_name: symbol(module, b"usvfsSetInstanceName\0")?,
                init_logging: symbol(module, b"usvfsInitLogging\0")?,
                create_vfs: symbol(module, b"usvfsCreateVFS\0")?,
                connect_vfs: symbol(module, b"usvfsConnectVFS\0")?,
                disconnect_vfs: symbol(module, b"usvfsDisconnectVFS\0")?,
                clear_mappings: symbol(module, b"usvfsClearVirtualMappings\0")?,
                link_file: symbol(module, b"usvfsVirtualLinkFile\0")?,
                link_directory: symbol(module, b"usvfsVirtualLinkDirectoryStatic\0")?,
                create_process: symbol(module, b"usvfsCreateProcessHooked\0")?,
                process_list: symbol(module, b"usvfsGetVFSProcessList2\0")?,
                dump: symbol(module, b"usvfsCreateVFSDump\0")?,
                blacklist: symbol(module, b"usvfsBlacklistExecutable\0")?,
                clear_blacklist: symbol(module, b"usvfsClearExecutableBlacklist\0")?,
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
        // A cross-architecture child is injected through `usvfs_proxy_<arch>`,
        // and that helper opens the runtime's shared log queue before it does
        // anything. Without this the queue does not exist, the proxy throws and
        // shows a modal dialog, and the hook waits out its own timeout before
        // killing the proxy.
        static LOGGING: std::sync::Once = std::sync::Once::new();
        LOGGING.call_once(|| unsafe { (self.api.init_logging)(0) });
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
///
/// The runtime keeps one process-global context and `usvfsConnectVFS` deletes
/// the previous one, so a process may hold only one `Session` at a time. The
/// route opens a session for the spawn and a fresh attached session for each
/// observation, never both.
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

    /// Map one library file directly over one target path.
    ///
    /// This is the shipped publication for a mod winner: the destination resolves
    /// to the library file, so a read returns the mod bytes and a write changes
    /// that mod file in place, as [ADR 0008] requires. The destination's parent
    /// directory must exist in the mapped view; `prepare` creates it.
    ///
    /// [ADR 0008]: ../../../docs/adr/0008-direct-mod-linking.md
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
        let mut command_line = build_windows_command_line(&executable, &plan.launch_args)?;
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
        let environment_flags = if environment.is_empty() {
            0
        } else {
            CREATE_UNICODE_ENVIRONMENT
        };
        self.start(
            &application,
            &mut command_line,
            environment_pointer,
            environment_flags,
            &directory,
        )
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
        self.start(
            &application,
            &mut command_line,
            std::ptr::null(),
            0,
            &directory,
        )
    }

    /// Proof-lane only: make the runtime start the named executable without
    /// injecting it, so [`Self::spawn`] can be driven into the attach refusal.
    #[doc(hidden)]
    pub fn blacklist_proof(&self, executable: &Path) -> Result<(), ViewError> {
        let executable = canonical(executable)?;
        let Some(name) = executable.file_name() else {
            return Err(ViewError::InvalidPath);
        };
        let wide = wide(name);
        unsafe { (self.api.blacklist)(wide.as_ptr()) };
        Ok(())
    }

    /// Undo [`Self::blacklist_proof`].
    #[doc(hidden)]
    pub fn clear_blacklist_proof(&self) {
        unsafe { (self.api.clear_blacklist)() };
    }

    /// Start one hooked child and gate the spawn receipt on the attach proof.
    ///
    /// The pinned runtime always creates the child suspended, patches its entry
    /// point so the injected stub loads the hook library and calls `InitHooks`,
    /// and resumes it. `InitHooks` registers the pid in the shared process list
    /// before the original entry point runs. Passing `CREATE_SUSPENDED` here
    /// would therefore deadlock: the stub cannot run while the thread is
    /// suspended, so the child could never register. This route instead keeps
    /// the controller connected until the runtime reports the registration, and
    /// refuses a child that is never registered (see [`Self::registered`]).
    fn start(
        &mut self,
        application: &[u16],
        command_line: &mut [u16],
        environment: *const c_void,
        environment_flags: u32,
        directory: &[u16],
    ) -> Result<u32, ViewError> {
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
                environment_flags,
                environment,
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
        unsafe { CloseHandle(process.hThread) };
        // The retained handle is the only way to tell an exited child from a
        // pid this client never owned, so it is also the exit evidence a later
        // cleanup needs.
        retain_child(pid, process.hProcess);
        if let Err(error) = self.registered(pid) {
            release_child(pid);
            return Err(error);
        }
        // The child owns the shared mapping tree from here; the controller must
        // not clear it on the way out.
        self.spawned = true;
        self.clear_on_drop = false;
        Ok(pid)
    }

    /// Wait until the runtime reports the started child as a participant of
    /// this VFS.
    ///
    /// Registration is the activation proof: the runtime's injected stub calls
    /// `InitHooks`, which registers the pid, before the child's original entry
    /// point runs. The controller's mapping tree must stay alive until then,
    /// because disconnecting first destroys the tree the child is about to read.
    /// A child that exits or disappears before registration is refused rather
    /// than recorded as a launch, and one that never registers while running is
    /// terminated at the deadline.
    fn registered(&self, pid: u32) -> Result<(), ViewError> {
        let deadline = std::time::Instant::now() + REGISTRATION_TIMEOUT;
        loop {
            if self
                .participants()
                .is_ok_and(|participants| participants.contains(&pid))
            {
                return Ok(());
            }
            if observe_process(pid) != ExitObservation::Running {
                // It never joined the view. Even a dead child is not accepted:
                // no activation was proven for it.
                terminate(pid);
                return Err(ViewError::SpawnRefused);
            }
            if std::time::Instant::now() >= deadline {
                terminate(pid);
                return Err(ViewError::SpawnRefused);
            }
            // Registration takes about 16-25 ms on the reference VM. Poll finely
            // enough that a short-lived child is observed while it is a
            // participant instead of after it has unregistered.
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// The hooked processes the runtime still reports for this instance.
    pub fn participants(&self) -> Result<Vec<u32>, ViewError> {
        let mut count = 0usize;
        let mut buffer: *mut u32 = std::ptr::null_mut();
        let listed = unsafe { (self.api.process_list)(&mut count, &mut buffer) };
        if !buffer.is_null() {
            let pids = unsafe { std::slice::from_raw_parts(buffer, count) }.to_vec();
            unsafe { free(buffer.cast()) };
            if listed == 0 {
                return Err(ViewError::RuntimeUnusable);
            }
            return Ok(pids);
        }
        if listed == 0 {
            return Err(ViewError::RuntimeUnusable);
        }
        Ok(Vec::new())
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

/// Observe a recorded child without spawning. `participants` is `None` when the
/// runtime or its process list could not be read: that is an absent proof, not
/// an empty participant set, so the caller must treat cleanup as uncertain.
pub struct Observation {
    pub exit: ExitObservation,
    pub exit_code: Option<u32>,
    pub participants: Option<Vec<u32>>,
}

/// A runtime that can no longer be loaded leaves the recorded pid as the only
/// participant evidence; it never reports a live child as exited.
pub fn observe(directory: &Path, instance: &str, pid: u32) -> Observation {
    let participants = match Runtime::open(directory, None) {
        Ok(runtime) => match runtime.connect(instance) {
            Ok(session) => session.participants().ok(),
            Err(_) => None,
        },
        Err(_) => None,
    };
    Observation {
        exit: observe_process(pid),
        exit_code: exit_code(pid),
        participants,
    }
}

/// Terminate a child that never joined the VFS, so it cannot keep running with
/// an unvirtualized view.
fn terminate(pid: u32) {
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if handle.is_null() {
        return;
    }
    unsafe {
        TerminateProcess(handle, 1);
        WaitForSingleObject(handle, 5_000);
        CloseHandle(handle);
    }
}

fn observe_process(pid: u32) -> ExitObservation {
    // A handle this client kept at spawn proves the exit; no handle (a restart
    // or a foreign pid) leaves only the gone/not-gone probe below.
    if let Some(handle) = retained_child(pid) {
        return match unsafe { WaitForSingleObject(handle, 0) } {
            WAIT_OBJECT_0 => ExitObservation::Exited,
            WAIT_TIMEOUT => ExitObservation::Running,
            // An error is not evidence of exit.
            _ => ExitObservation::Running,
        };
    }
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
    let retained = retained_child(pid);
    let handle = match retained {
        Some(handle) => handle,
        None => unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) },
    };
    if handle.is_null() {
        return None;
    }
    let mut code = 0u32;
    let read = unsafe { GetExitCodeProcess(handle, &mut code) };
    if retained.is_none() {
        unsafe { CloseHandle(handle) };
    }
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

/// Copy the bound installation's vanilla payload and its settings roles into the
/// private view, excluding every mod winner target.
///
/// A winner is never copied: its library file is verified here and mapped
/// directly by the spawn. The excluded path keeps the directory mapping from
/// shadowing or writing through to a vanilla copy of the mod file.
pub fn prepare(plan: &ViewPlan) -> Result<Vec<ManifestEntry>, ViewError> {
    prepare_with_executable(plan, false)
}

pub fn prepare_with_executable(
    plan: &ViewPlan,
    reviewed_tool: bool,
) -> Result<Vec<ManifestEntry>, ViewError> {
    prepare_with_overwrite(plan, reviewed_tool, &[])
}

/// Captured output belongs in the writable tree rather than direct mappings.
pub fn prepare_with_overwrite(
    plan: &ViewPlan,
    reviewed_tool: bool,
    overwrite: &[OverlayFile],
) -> Result<Vec<ManifestEntry>, ViewError> {
    if overlaps(&plan.game_root, &plan.view_root) {
        return Err(ViewError::InvalidPath);
    }
    let data = plan.game_root.join(&plan.data_name);
    match fs::symlink_metadata(&data) {
        Ok(metadata) if metadata.is_dir() && !is_reparse(&metadata) => {}
        _ => return Err(ViewError::InvalidPath),
    }
    if !plan.executable.is_absolute()
        || (!reviewed_tool && !plan.executable.starts_with(&plan.game_root))
    {
        return Err(ViewError::MissingExecutable);
    }
    match fs::symlink_metadata(&plan.executable) {
        Ok(metadata) if metadata.is_file() && !is_reparse(&metadata) => {}
        _ => return Err(ViewError::MissingExecutable),
    }

    // Validate every winner path and prove the reviewed library bytes before a
    // single view file is written.
    let mut excluded = BTreeSet::new();
    let mut user_excluded = BTreeSet::new();
    for overlay in plan.overlay.iter().chain(overwrite) {
        let (target_base, target_prefix) = match overlay.root {
            OverlayRoot::Data => (&data, plan.data_name.as_str()),
            OverlayRoot::GameRoot => (&plan.game_root, ""),
            OverlayRoot::UserData => (&user_data(plan)?.source, ""),
        };
        join_relative(target_base, &overlay.relative)?;
        verify_source(overlay)?;
        if overlay.root == OverlayRoot::UserData {
            user_excluded.insert(target_key("", &overlay.relative));
        } else {
            excluded.insert(target_key(target_prefix, &overlay.relative));
        }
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

    let mut relative = Vec::new();
    copy_tree_excluding(&plan.game_root, &root, &mut relative, &excluded)?;
    for setting in &plan.settings {
        if !setting.source.is_dir() {
            return Err(ViewError::MissingSettings);
        }
        fs::create_dir_all(&setting.view).map_err(|_| ViewError::Io)?;
        let mut relative = Vec::new();
        let empty = BTreeSet::new();
        let omitted = if setting.role == "UserData" {
            &user_excluded
        } else {
            &empty
        };
        copy_tree_excluding(&setting.source, &setting.view, &mut relative, omitted)?;
    }

    // A mod-only winner has no vanilla parent directory. The direct file
    // mapping's destination parent must still exist in the view tree.
    let data_view = root.join(&plan.data_name);
    for overlay in &plan.overlay {
        let base_view = match overlay.root {
            OverlayRoot::Data => &data_view,
            OverlayRoot::GameRoot => &root,
            OverlayRoot::UserData => &user_data(plan)?.view,
        };
        let destination = join_relative(base_view, &overlay.relative)?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|_| ViewError::Io)?;
        }
    }

    for file in overwrite {
        let destination = join_relative(&data_view, &file.relative)?;
        let parent = destination.parent().ok_or(ViewError::InvalidPath)?;
        fs::create_dir_all(parent).map_err(|_| ViewError::Io)?;
        let (len, digest) = copy_file(&file.source, &destination)?;
        if len != file.len || digest != file.sha256 {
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

/// The install destination a direct file mapping targets.
pub fn overlay_target(plan: &ViewPlan, overlay: &OverlayFile) -> Result<PathBuf, ViewError> {
    let base = match overlay.root {
        OverlayRoot::Data => plan.game_root.join(&plan.data_name),
        OverlayRoot::GameRoot => plan.game_root.clone(),
        OverlayRoot::UserData => user_data(plan)?.source.clone(),
    };
    join_relative(&base, &overlay.relative)
}

fn user_data(plan: &ViewPlan) -> Result<&SettingsBinding, ViewError> {
    plan.settings
        .iter()
        .find(|setting| setting.role == "UserData")
        .ok_or(ViewError::MissingSettings)
}

/// Lowercase path key for a winner target below the given root prefix.
/// Windows compares names case-insensitively, so exclusion uses the same
/// spelling rule.
fn target_key(prefix: &str, relative: &str) -> Vec<u8> {
    let mut key = prefix.as_bytes().to_vec();
    if !key.is_empty() {
        key.push(b'/');
    }
    key.extend_from_slice(relative.as_bytes());
    key.make_ascii_lowercase();
    key
}

/// Verify the reviewed library bytes without copying them.
fn verify_source(overlay: &OverlayFile) -> Result<(), ViewError> {
    let metadata = fs::symlink_metadata(&overlay.source).map_err(|_| ViewError::SourceChanged)?;
    if !metadata.is_file() || is_reparse(&metadata) || metadata.file_type().is_symlink() {
        return Err(ViewError::SourceChanged);
    }
    let mut input = fs::File::open(&overlay.source).map_err(|_| ViewError::Io)?;
    let mut hasher = Sha256::new();
    let mut len = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = input.read(&mut buffer).map_err(|_| ViewError::Io)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        len += read as u64;
    }
    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&hasher.finalize());
    if len != overlay.len || sha256 != overlay.sha256 {
        return Err(ViewError::SourceChanged);
    }
    Ok(())
}

/// Copy files that are new or differ from the prepared manifest into the
/// recorded output role, preserving their relative paths. Repeat capture writes
/// the same bytes to the same names.
///
/// Only the prepared vanilla tree and settings copies are inspected. A mod
/// winner target is not in that tree: `prepare` excludes it and the direct file
/// mapping sends the write to the library, so a mod edit is never captured as a
/// new file. If a manifest entry records a link identity (the Linux-shaped
/// `linked/` namespace), the name is skipped only while that identity still
/// holds; a replacement inode is captured.
///
/// Every output file is replaced atomically: the bytes are written and flushed
/// to a new temporary name in the output directory first, and the destination
/// changes only after that name is complete. A reparse-point destination or
/// ancestor is refused, never followed.
pub fn capture(plan: &ViewPlan, manifest: &[ManifestEntry]) -> Result<Vec<Vec<u8>>, ViewError> {
    let known: std::collections::BTreeMap<&[u8], (u64, i64, u32)> = manifest
        .iter()
        .filter(|entry| !is_mod_link(&entry.path))
        .map(|entry| {
            (
                entry.path.as_slice(),
                (entry.len, entry.mtime, entry.mtime_nsec),
            )
        })
        .collect();
    let mut mod_links = std::collections::BTreeMap::new();
    for entry in manifest {
        if let Some(key) = entry.path.strip_prefix(MOD_LINK_PREFIX) {
            mod_links.insert(key.to_vec(), (entry.dev, entry.ino));
        }
    }
    let mut captured = Vec::new();
    let data_view = plan.view_root.join("root").join(&plan.data_name);
    capture_area(
        &data_view,
        crate::private_view_data_prefix(&plan.data_name).as_bytes(),
        &plan.output_directory.join(&plan.data_name),
        &plan.output_directory,
        &known,
        &mod_links,
        &mut captured,
    )?;
    for setting in &plan.settings {
        capture_area(
            &setting.view,
            format!("settings/{}/", setting.role).as_bytes(),
            &plan.output_directory.join(&setting.role),
            &plan.output_directory,
            &known,
            &mod_links,
            &mut captured,
        )?;
    }
    Ok(captured)
}

fn is_mod_link(path: &[u8]) -> bool {
    path.starts_with(MOD_LINK_PREFIX)
}

fn capture_area(
    source_root: &Path,
    key_prefix: &[u8],
    output_root: &Path,
    output_boundary: &Path,
    known: &std::collections::BTreeMap<&[u8], (u64, i64, u32)>,
    mod_links: &std::collections::BTreeMap<Vec<u8>, (u64, u64)>,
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
        if let Some(recorded) = mod_links.get(&key) {
            // The identity is read only for a recorded link, so an ordinary
            // capture does not open each prepared file a second time.
            if *recorded == file_identity(&source)? {
                continue;
            }
        }
        let changed =
            known
                .get(key.as_slice())
                .map_or(true, |(known_len, known_mtime, known_nsec)| {
                    *known_len != len || *known_mtime != mtime || *known_nsec != mtime_nsec
                });
        if !changed {
            continue;
        }
        let relative = String::from_utf8_lossy(&relative);
        let requested = output_root.join(relative.as_ref());
        // Check the chain before looking up its stored spelling or creating a
        // missing parent.
        refuse_reparse_chain(&requested, output_boundary)?;
        let destination = if key_prefix.starts_with(b"root/") {
            let (destination, spelling) = crate::effects::capture_spelling(output_root, &relative)
                .map_err(|_| ViewError::InvalidPath)?;
            key.truncate(key_prefix.len());
            key.extend_from_slice(spelling.as_bytes());
            destination
        } else {
            requested
        };
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|_| ViewError::Io)?;
        }
        replace_capture(&source, &destination, output_boundary)?;
        captured.push(key);
    }
    Ok(())
}

/// Write `source` to a new temporary name under `output_root`, flush it, then
/// replace `destination`. A reparse point anywhere in the output chain is a
/// refusal, so capture neither truncates through a link nor writes outside the
/// output role.
fn replace_capture(source: &Path, destination: &Path, output_root: &Path) -> Result<(), ViewError> {
    let input = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(source)
        .map_err(|_| ViewError::Io)?;
    let metadata = input.metadata().map_err(|_| ViewError::Io)?;
    if !metadata.is_file() || is_reparse(&metadata) || metadata.file_type().is_symlink() {
        return Err(ViewError::UnsupportedObject);
    }
    refuse_reparse_chain(destination, output_root)?;
    make_writable(destination)?;

    let parent = destination.parent().ok_or(ViewError::InvalidPath)?;
    let temporary = parent.join(format!(".marduk-capture-{}.tmp", std::process::id()));
    // A stale temporary from an interrupted capture is not an artifact; remove
    // it before the exclusive create.
    let _ = fs::remove_file(&temporary);
    let mut output =
        crate::effects::create_private_document(&temporary).map_err(|_| ViewError::Io)?;
    let result = (|| {
        let mut buffer = [0u8; 64 * 1024];
        let mut input = input;
        loop {
            let read = input.read(&mut buffer).map_err(|_| ViewError::Io)?;
            if read == 0 {
                break;
            }
            output
                .write_all(&buffer[..read])
                .map_err(|_| ViewError::Io)?;
        }
        output.flush().map_err(|_| ViewError::Io)?;
        output.sync_all().map_err(|_| ViewError::Io)
    })();
    drop(output);
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
        return result;
    }
    let moved = unsafe {
        MoveFileExW(
            wide(temporary.as_os_str()).as_ptr(),
            wide(destination.as_os_str()).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved == 0 {
        let _ = fs::remove_file(&temporary);
        return Err(ViewError::Io);
    }
    Ok(())
}

/// Refuse any reparse point from `destination` up to and including
/// `output_root`. A missing ancestor cannot be followed and is skipped.
fn refuse_reparse_chain(destination: &Path, output_root: &Path) -> Result<(), ViewError> {
    for ancestor in destination.ancestors() {
        if !ancestor.starts_with(output_root) {
            break;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if is_reparse(&metadata) || metadata.file_type().is_symlink() => {
                return Err(ViewError::UnsupportedObject);
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(ViewError::Io),
        }
        if ancestor == output_root {
            break;
        }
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

/// Volume serial and file index, the Windows identity a prepared name keeps
/// across a restart. `std`'s `MetadataExt` equivalents are still unstable, so
/// this reads the identity from a handle.
fn file_identity(path: &Path) -> Result<(u64, u64), ViewError> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| ViewError::Io)?;
    let handle = file.as_raw_handle() as HANDLE;
    let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let read = unsafe { GetFileInformationByHandle(handle, &mut information) };
    if read == 0 {
        return Err(ViewError::Io);
    }
    Ok((
        u64::from(information.dwVolumeSerialNumber),
        (u64::from(information.nFileIndexHigh) << 32) | u64::from(information.nFileIndexLow),
    ))
}

/// Proof-lane helper: the volume serial and file index of a prepared name, as
/// `capture` records and compares them.
#[doc(hidden)]
pub fn proof_file_identity(path: &Path) -> Result<(u64, u64), ViewError> {
    file_identity(path)
}

fn remove_if_present(path: &Path) -> Result<(), ViewError> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ViewError::Io),
    }
}

/// Copy a tree, skipping every regular file whose root-relative path is in
/// `excluded` (lowercase, `/`-separated). Directories are always copied so the
/// direct file mapping has a real destination parent.
fn copy_tree_excluding(
    root: &Path,
    destination: &Path,
    relative: &mut Vec<u8>,
    excluded: &BTreeSet<Vec<u8>>,
) -> Result<(), ViewError> {
    let metadata = fs::symlink_metadata(root).map_err(|_| ViewError::Io)?;
    if is_reparse(&metadata) || metadata.file_type().is_symlink() {
        return Err(ViewError::UnsupportedObject);
    }
    if !metadata.is_dir() {
        return Err(ViewError::UnsupportedObject);
    }
    let mut entries: Vec<_> = fs::read_dir(root)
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
        let saved = relative.len();
        if !relative.is_empty() {
            relative.push(b'/');
        }
        relative.extend_from_slice(
            &entry
                .file_name()
                .to_string_lossy()
                .into_owned()
                .into_bytes(),
        );
        if metadata.is_dir() {
            fs::create_dir(&to).map_err(|_| ViewError::Io)?;
            copy_tree_excluding(&from, &to, relative, excluded)?;
        } else if metadata.is_file() {
            let mut key = relative.clone();
            key.make_ascii_lowercase();
            if !excluded.contains(&key) {
                copy_file(&from, &to)?;
            }
        } else {
            relative.truncate(saved);
            return Err(ViewError::UnsupportedObject);
        }
        relative.truncate(saved);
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
            dev: 0,
            ino: 0,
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

fn build_windows_command_line(executable: &Path, args: &[String]) -> Result<Vec<u16>, ViewError> {
    let mut out: Vec<u16> = Vec::new();
    quote_windows_arg(&mut out, executable.as_os_str())?;
    for arg in args {
        out.push(b' ' as u16);
        quote_windows_arg(&mut out, OsStr::new(arg))?;
    }
    out.push(0);
    Ok(out)
}

fn quote_windows_arg(out: &mut Vec<u16>, argument: &OsStr) -> Result<(), ViewError> {
    let units: Vec<u16> = argument.encode_wide().collect();
    if units.contains(&0) {
        return Err(ViewError::InvalidPath);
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

    /// Native diagnostic: does the runtime report a live hooked child?
    ///
    /// Run with `MARDUK_USVFS_ARTIFACTS=<packaged runtime>` and
    /// `--ignored --nocapture`.
    #[test]
    #[ignore = "requires the packaged USVFS runtime"]
    fn live_child_is_listed_as_a_participant() {
        let directory = std::env::var_os("MARDUK_USVFS_ARTIFACTS")
            .map(PathBuf::from)
            .expect("MARDUK_USVFS_ARTIFACTS");
        let scratch =
            PathBuf::from(std::env::var_os("TEMP").expect("TEMP")).join("marduk-usvfs-list");
        let _ = fs::remove_dir_all(&scratch);
        fs::create_dir_all(scratch.join("install/Data")).unwrap();
        fs::create_dir_all(scratch.join("view")).unwrap();
        fs::write(scratch.join("install/Data/a.txt"), b"a\n").unwrap();
        let runtime = Runtime::open(&directory, None).unwrap();
        let mut session = runtime.create("marduk-list-probe").unwrap();
        session
            .map_directory(&scratch.join("view"), &scratch.join("install/Data"))
            .unwrap();
        let mut plan = ViewPlan {
            game_root: scratch.join("install"),
            data_name: "Data".to_owned(),
            working_directory: scratch.join("install"),
            executable: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
            view_root: scratch.join("view"),
            output_directory: scratch.join("out"),
            settings: Vec::new(),
            overlay: Vec::new(),
            launch_args: Vec::new(),
        };
        plan.executable = PathBuf::from(r"C:\Windows\System32\cmd.exe");
        // Candidate issue: `test_file_operations_x86.exe` crashes with
        // STATUS_ACCESS_VIOLATION under the runtime even with no arguments, so
        // it is not a probe here. The x86 command probes still cover a live
        // hooked child of each architecture.
        for (arch, program) in [
            ("x64-cmd", PathBuf::from(r"C:\Windows\System32\cmd.exe")),
            ("x86-cmd", PathBuf::from(r"C:\Windows\SysWOW64\cmd.exe")),
            ("x86-ping", PathBuf::from(r"C:\Windows\SysWOW64\ping.exe")),
        ] {
            let mut session = runtime
                .create(&format!("marduk-list-probe-{arch}"))
                .unwrap();
            session
                .map_directory(&scratch.join("view"), &scratch.join("install/Data"))
                .unwrap();
            let started = std::time::Instant::now();
            let arguments: &[&str] = match arch {
                "x86-ping" => &["-n", "6", "127.0.0.1"],
                _ => &["/d", "/s", "/c", "ping -n 6 127.0.0.1 > nul"],
            };
            let pid = match session.spawn_proof(&program, arguments, &plan.working_directory) {
                Ok(pid) => pid,
                Err(error) => {
                    println!(
                        "{arch}: spawn refused after {:?}: {error:?}",
                        started.elapsed()
                    );
                    continue;
                }
            };
            println!("{arch}: pid={pid} registered after {:?}", started.elapsed());
            for attempt in 0..20 {
                let listed = session.participants().unwrap();
                println!("{arch} attempt {attempt}: participants={listed:?}");
                if listed.contains(&pid) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            drop(session);
        }
    }

    #[test]
    fn environment_block_is_double_terminated() {
        let block = environment_block(&[]);
        assert!(block.len() >= 2);
        assert_eq!(&block[block.len() - 2..], &[0, 0]);
    }

    #[test]
    fn overlay_target_resolves_data_and_game_root() {
        let plan = ViewPlan {
            game_root: PathBuf::from(r"C:\Games\Skyrim"),
            data_name: "Data".to_owned(),
            working_directory: PathBuf::from(r"C:\Games\Skyrim"),
            executable: PathBuf::from(r"C:\Games\Skyrim\SkyrimSE.exe"),
            view_root: PathBuf::from(r"C:\views\1"),
            output_directory: PathBuf::from(r"C:\out"),
            settings: Vec::new(),
            overlay: Vec::new(),
            launch_args: Vec::new(),
        };
        let data_overlay = OverlayFile {
            root: OverlayRoot::Data,
            source: PathBuf::from(r"C:\mods\1\example.esp"),
            relative: "example.esp".to_owned(),
            len: 1,
            sha256: [0; 32],
        };
        let game_overlay = OverlayFile {
            root: OverlayRoot::GameRoot,
            source: PathBuf::from(r"C:\mods\1\dinput8.dll"),
            relative: "dinput8.dll".to_owned(),
            len: 1,
            sha256: [0; 32],
        };
        assert_eq!(
            overlay_target(&plan, &data_overlay).unwrap(),
            PathBuf::from(r"C:\Games\Skyrim")
                .join("Data")
                .join("example.esp")
        );
        assert_eq!(
            overlay_target(&plan, &game_overlay).unwrap(),
            PathBuf::from(r"C:\Games\Skyrim").join("dinput8.dll")
        );
        assert_eq!(target_key("", "DInput8.dll"), b"dinput8.dll");
        assert_eq!(target_key("Data", "Example.esp"), b"data/example.esp");
    }
}
