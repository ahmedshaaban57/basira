//! Runs one helper program with a time limit and an output limit.
//!
//! On Windows the program starts paused, joins a job object, and only then runs.
//! Everything it starts lands in the same job, so ending the job ends all of it.

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const MAX_STDOUT: usize = 256 * 1024 * 1024;
const STDERR_TAIL: usize = 4 * 1024;

pub struct Run {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub timeout: Duration,
}

impl Run {
    pub fn new(program: impl Into<PathBuf>, timeout: Duration) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
            timeout,
        }
    }

    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn env(mut self, name: &str, value: impl Into<OsString>) -> Self {
        self.env.push((name.into(), value.into()));
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Exited(Option<i32>),
    TimedOut,
    TooMuchOutput,
}

#[derive(Debug)]
pub struct Output {
    pub end: End,
    pub stdout: Vec<u8>,
    pub stderr_tail: String,
}

impl Output {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

pub fn run(request: &Run) -> io::Result<Output> {
    // For `.cmd` files the standard library itself goes through `cmd.exe /d /c`
    // and escapes each argument, so a file called `a&b.exe` can't inject a command.
    let mut command = Command::new(&request.program);
    command
        .args(&request.args)
        .envs(request.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    tree::prepare(&mut command);
    let mut child = command.spawn()?;
    let tree = match tree::Tree::adopt(&child) {
        Ok(tree) => tree,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };

    let overflow = Arc::new(AtomicBool::new(false));
    let stdout = read_all(child.stdout.take(), overflow.clone());
    let stderr = read_tail(child.stderr.take());

    let deadline = Instant::now() + request.timeout;
    let end = loop {
        if let Some(status) = child.try_wait()? {
            break End::Exited(status.code());
        }
        if overflow.load(Ordering::Relaxed) {
            break End::TooMuchOutput;
        }
        if Instant::now() >= deadline {
            break End::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    // Also after a normal exit: a leftover helper would keep the pipes open.
    tree.end(&mut child);
    let _ = child.wait();

    let grace = Duration::from_secs(5);
    let stdout = stdout.recv_timeout(grace).unwrap_or_default();
    let stderr = stderr.recv_timeout(grace).unwrap_or_default();
    let end = match end {
        End::Exited(_) if overflow.load(Ordering::Relaxed) => End::TooMuchOutput,
        other => other,
    };
    Ok(Output {
        end,
        stdout,
        stderr_tail: String::from_utf8_lossy(&stderr).trim().to_owned(),
    })
}

fn read_all(
    pipe: Option<impl Read + Send + 'static>,
    overflow: Arc<AtomicBool>,
) -> mpsc::Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut data = Vec::new();
        if let Some(pipe) = pipe {
            let _ = pipe.take(MAX_STDOUT as u64 + 1).read_to_end(&mut data);
            if data.len() > MAX_STDOUT {
                overflow.store(true, Ordering::Relaxed);
                data.clear();
            }
        }
        let _ = send.send(data);
    });
    receive
}

fn read_tail(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut tail = Vec::new();
        if let Some(mut pipe) = pipe {
            let mut chunk = [0u8; 8192];
            while let Ok(n @ 1..) = pipe.read(&mut chunk) {
                tail.extend_from_slice(&chunk[..n]);
                if tail.len() > STDERR_TAIL {
                    tail.drain(..tail.len() - STDERR_TAIL);
                }
            }
        }
        let _ = send.send(tail);
    });
    receive
}

#[cfg(windows)]
mod tree {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
    };

    pub fn prepare(command: &mut Command) {
        command.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    }

    pub struct Tree(OwnedHandle);

    impl Tree {
        pub fn adopt(child: &Child) -> io::Result<Self> {
            // SAFETY: every handle is checked before use and owned by an
            // `OwnedHandle`; the structs are plain data sized for these calls.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = OwnedHandle::from_raw_handle(job);
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of_val(&limits) as u32,
                ) == 0
                    || AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                resume(child.id())?;
                Ok(Self(job))
            }
        }

        pub fn end(&self, _child: &mut Child) {
            // SAFETY: the job handle is open for as long as `self` lives.
            unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
        }
    }

    /// Lets a program that was started paused run.
    fn resume(process: u32) -> io::Result<()> {
        // SAFETY: as above.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let snapshot = OwnedHandle::from_raw_handle(snapshot);
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut resumed = false;
            let mut more = Thread32First(snapshot.as_raw_handle(), &mut entry);
            while more != 0 {
                if entry.th32OwnerProcessID == process {
                    let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                    if !thread.is_null() {
                        let thread = OwnedHandle::from_raw_handle(thread);
                        resumed |= ResumeThread(thread.as_raw_handle()) != u32::MAX;
                    }
                }
                more = Thread32Next(snapshot.as_raw_handle(), &mut entry);
            }
            if resumed {
                Ok(())
            } else {
                Err(io::Error::other(
                    "could not start the program's main thread",
                ))
            }
        }
    }
}

#[cfg(not(windows))]
mod tree {
    use super::*;

    pub fn prepare(_command: &mut Command) {}

    pub struct Tree;

    impl Tree {
        pub fn adopt(_child: &Child) -> io::Result<Self> {
            Ok(Self)
        }

        pub fn end(&self, child: &mut Child) {
            let _ = child.kill();
        }
    }
}
