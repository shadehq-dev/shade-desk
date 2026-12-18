//! Running a site's processes: each with its output appended to its own log, and stopped together with everything it
//! started. On Windows every process is held in a job object with *kill on job close*: stopping it ends the whole job,
//! and if the daemon itself ends (a crash included), Windows closes its handles and every process with them. A
//! `taskkill /T /F` follows a stop as a second net, as Haunt's `process.rs` does. On Linux and macOS each process
//! leads a process group of its own and the stop goes to the group.

use crate::Result;
use crate::error::Context;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

/// A log larger than this is moved to `<name>.log.1` (replacing the one before) and begun again.
const LOG_LIMIT: u64 = 5 * 1024 * 1024;
/// How long a stopped process may take to end before Desk reports it.
const STOP_WAIT: Duration = Duration::from_secs(10);

/// What to run.
#[derive(Debug, Clone)]
pub struct Spec {
    /// The process's name within its site (`api`, `admin`, `site`); also its log's.
    pub name: String,
    pub program: OsString,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    /// Set on top of the daemon's own environment.
    pub env: Vec<(String, String)>,
    pub log: PathBuf,
}

/// A process Desk started, with its job (Windows).
pub struct Running {
    pub name: String,
    pub pid: u32,
    child: Child,
    #[cfg(windows)]
    job: Option<job::Job>,
}

/// The program `bin` of the npm package `package` installed in `dir` (its `package.json`'s `bin`), to run with
/// `node`: Desk starts packages' programs directly, never through pnpm's or npm's `.cmd` shims, so a process tree is
/// node and what node starts.
pub fn node_bin(dir: &Path, package: &str, bin: &str) -> Result<PathBuf> {
    let root = dir.join("node_modules").join(package);
    let manifest = root.join("package.json");
    let text = std::fs::read_to_string(&manifest)
        .context(format!("reading {} (is `pnpm install` done?)", manifest.display()))?;
    let json: serde_json::Value = serde_json::from_str(&text).context(format!("reading {}", manifest.display()))?;
    let relative = match &json["bin"] {
        serde_json::Value::String(path) => Some(path.as_str()),
        serde_json::Value::Object(bins) => bins.get(bin).and_then(|path| path.as_str()),
        _ => None,
    };
    let relative =
        relative.ok_or_else(|| crate::Error::new(format!("{} has no program \"{bin}\"", manifest.display())))?;
    Ok(root.join(relative))
}

/// A process's log: appended to line by line, and moved to `<name>.log.1` (replacing the one before) once it grows past
/// its limit, at the start and while the process runs.
pub struct Log {
    path: PathBuf,
    file: tokio::fs::File,
    size: u64,
    limit: u64,
}

impl Log {
    /// Opens `path` for appending, moving it aside first when it is past `limit` already.
    pub async fn open(path: &Path, limit: u64) -> Result<Log> {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .context(format!("making {}", parent.display()))?;
        }
        if tokio::fs::metadata(path).await.is_ok_and(|meta| meta.len() > limit) {
            tokio::fs::rename(path, Log::previous(path))
                .await
                .context(format!("moving {} aside", path.display()))?;
        }
        let file = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .await
            .context(format!("opening {} for appending", path.display()))?;
        let size = file
            .metadata()
            .await
            .context(format!("reading {}", path.display()))?
            .len();
        Ok(Log {
            path: path.to_path_buf(),
            file,
            size,
            limit,
        })
    }

    fn previous(path: &Path) -> PathBuf {
        let mut previous = path.as_os_str().to_owned();
        previous.push(".1");
        previous.into()
    }

    /// Appends `bytes`, moving the log aside first when it is full. When the move fails (on Windows while a reader
    /// holds the file open) the line still goes into the old file, and the move is tried again at the next line.
    pub async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        if self.size > self.limit {
            let fresh = async {
                tokio::fs::rename(&self.path, Log::previous(&self.path)).await?;
                tokio::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.path)
                    .await
            };
            if let Ok(file) = fresh.await {
                self.file = file;
                self.size = 0;
            }
        }
        self.file.write_all(bytes).await?;
        // Tokio hands the write to another thread and answers before it is done: flushing waits for it, so whoever
        // reads the log next (tail_logs, a failure's last lines) sees the line.
        self.file.flush().await?;
        self.size += bytes.len() as u64;
        Ok(())
    }
}

/// Copies `pipe` into the log as it comes, line by line, so stdout's and stderr's lines never mix halfway.
fn pump(pipe: impl AsyncRead + Unpin + Send + 'static, log: Arc<Mutex<Log>>) {
    tokio::spawn(async move {
        let mut reader = BufReader::new(pipe);
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line).await.is_ok_and(|count| count > 0) {
            if !line.ends_with(b"\n") {
                line.push(b'\n');
            }
            // A full disk loses log lines, never the process: the pipe keeps being read.
            let _ = log.lock().await.write(&line).await;
            line.clear();
        }
    });
}

/// Starts `spec`, its output going to its log.
pub async fn start(spec: &Spec) -> Result<Running> {
    let mut log = Log::open(&spec.log, LOG_LIMIT).await?;
    let header = format!(
        "[shade-desk] {} starts: {} {}\n",
        spec.name,
        spec.program.to_string_lossy(),
        spec.args
            .iter()
            .map(|arg| arg.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    );
    log.write(header.as_bytes()).await?;
    let log = Arc::new(Mutex::new(log));

    let mut command = Command::new(&spec.program);
    command
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .envs(spec.env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    command.process_group(0);

    let mut child = command
        .spawn()
        .context(format!("starting {} ({})", spec.name, spec.program.to_string_lossy()))?;
    let pid = child.id().unwrap_or_default();
    // Right after the start, before the program has had time to start others.
    #[cfg(windows)]
    let job = child.raw_handle().and_then(job::Job::holding);
    if let Some(stdout) = child.stdout.take() {
        pump(stdout, log.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        pump(stderr, log);
    }
    Ok(Running {
        name: spec.name.clone(),
        pid,
        child,
        #[cfg(windows)]
        job,
    })
}

impl Running {
    /// The exit status, once the process has ended.
    pub fn exited(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// Waits until the process ends by itself.
    pub async fn wait(&mut self) -> Result<ExitStatus> {
        Ok(self.child.wait().await?)
    }

    /// Stops the process and everything it started, and waits for it to end.
    pub async fn stop(&mut self) -> Result<()> {
        if self.exited().is_some() {
            // Its own children may live on in its job (Windows) or group: stop those too.
            self.stop_tree();
            return Ok(());
        }
        self.stop_tree();
        match tokio::time::timeout(STOP_WAIT, self.child.wait()).await {
            Ok(status) => {
                status?;
                Ok(())
            }
            Err(_) => {
                let _ = self.child.start_kill();
                Err(crate::Error::new(format!(
                    "{} (pid {}) did not end within {}s of being stopped",
                    self.name,
                    self.pid,
                    STOP_WAIT.as_secs()
                )))
            }
        }
    }

    #[cfg(windows)]
    fn stop_tree(&self) {
        if let Some(job) = &self.job {
            job.stop();
        }
        let mut kill = std::process::Command::new("taskkill");
        kill.args(["/T", "/F", "/PID", &self.pid.to_string()]);
        kill.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        std::os::windows::process::CommandExt::creation_flags(&mut kill, 0x0800_0000);
        let _ = kill.status();
    }

    /// On Unix the signal goes to the group directly, not through the `kill` program (Haunt found procps' `kill`
    /// reading `-<group>` as an option).
    #[cfg(unix)]
    fn stop_tree(&self) {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        const TERM: i32 = 15;
        // Never 0 or 1: group 0 is Desk's own, and -1 is every process Desk may signal.
        if let Ok(group) = i32::try_from(self.pid)
            && group > 1
        {
            // SAFETY: kill(2) only sends a signal; it touches no memory of Desk's.
            unsafe { kill(-group, TERM) };
        }
    }
}

/// A Windows job object with *kill on job close*: every process started from one in it is in it too.
#[cfg(windows)]
pub(crate) mod job {
    use std::ffi::c_void;

    /// JobObjectExtendedLimitInformation.
    const EXTENDED_LIMIT_INFORMATION: i32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;

    #[repr(C)]
    #[derive(Default)]
    struct BasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        counts: [u64; 6],
    }

    #[repr(C)]
    #[derive(Default)]
    struct ExtendedLimitInformation {
        basic: BasicLimitInformation,
        io: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(job: *mut c_void, class: i32, information: *const c_void, length: u32) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn TerminateJobObject(job: *mut c_void, exit_code: u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    pub struct Job(*mut c_void);

    // A job handle may be used and closed from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        /// A new job holding `process` (and what it starts from now on); None when Windows refuses.
        pub fn holding(process: *mut c_void) -> Option<Job> {
            // SAFETY: a new unnamed job with default security; the handle is owned by the Job and closed on drop.
            let job = Job(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) });
            if job.0.is_null() {
                return None;
            }
            let mut limits = ExtendedLimitInformation::default();
            limits.basic.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: the structure is ExtendedLimitInformation's documented layout, alive for the call.
            let set = unsafe {
                SetInformationJobObject(
                    job.0,
                    EXTENDED_LIMIT_INFORMATION,
                    (&raw const limits).cast(),
                    size_of::<ExtendedLimitInformation>() as u32,
                )
            };
            // SAFETY: both handles are open: the job's is owned here, the process's by its Child, alive for this call.
            let assigned = set != 0 && unsafe { AssignProcessToJobObject(job.0, process) } != 0;
            assigned.then_some(job)
        }

        /// Stops every process in the job.
        pub fn stop(&self) -> bool {
            // SAFETY: the handle is open until the Job is dropped.
            unsafe { TerminateJobObject(self.0, 1) != 0 }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is owned here and closed once. With kill on job close, this ends what is left in it.
            unsafe { CloseHandle(self.0) };
        }
    }
}
