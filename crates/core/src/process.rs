//! Runs a program so that stopping it also stops everything it started.

use crate::{Error, Result};
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::watch;
use tokio::time::Instant;

const STDERR_KEPT: usize = 64 * 1024;
const STOP_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Run,
    Pause,
    Cancel,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Exit {
    Success,
    /// The last 64 KiB written to stderr.
    Failed(String),
    /// `control` changed to this, and the whole process tree is gone.
    Stopped(Control),
}

/// Calls `on_line` for each stdout line. Opens no console window. Dropping the future also ends the process tree.
/// A dropped `control` sender counts as `Cancel`.
pub async fn run(
    program: &Path,
    args: &[OsString],
    control: &mut watch::Receiver<Control>,
    on_line: &mut (dyn FnMut(&str) + Send),
) -> Result<Exit> {
    tokio::select! {
        biased;
        stop = stop_requested(control) => return Ok(Exit::Stopped(stop)),
        () = std::future::ready(()) => {}
    }

    let file_error = |e: io::Error| Error::file(program, e);
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let (mut child, tree) = Tree::spawn(&mut command).map_err(|e| spawn_error(program, e))?;
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");

    let finished = async {
        let exited = async {
            let status = child.wait().await;
            // A leftover process would hold the pipes open and keep the reads below waiting.
            tree.kill();
            status
        };
        tokio::join!(read_lines(stdout, on_line), read_end(stderr), exited)
    };
    let stop = tokio::select! {
        biased;
        stop = stop_requested(control) => stop,
        (lines, stderr, status) = finished => {
            let status = status.map_err(file_error)?;
            if !status.success() {
                return Ok(Exit::Failed(stderr));
            }
            lines.map_err(file_error)?;
            return Ok(Exit::Success);
        }
    };

    let deadline = Instant::now() + STOP_TIMEOUT;
    loop {
        tree.kill();
        if child.try_wait().map_err(file_error)?.is_some() && tree.is_gone() {
            return Ok(Exit::Stopped(stop));
        }
        if Instant::now() > deadline {
            return Err(Error::file(
                program,
                "it didn't stop. End it yourself, then try again.",
            ));
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn stop_requested(control: &mut watch::Receiver<Control>) -> Control {
    control
        .wait_for(|c| *c != Control::Run)
        .await
        .map_or(Control::Cancel, |c| *c)
}

fn spawn_error(program: &Path, error: io::Error) -> Error {
    if error.kind() == io::ErrorKind::NotFound {
        let name = program.file_stem().unwrap_or_default();
        if let Some(tool) = ["yt-dlp", "ffmpeg"].into_iter().find(|tool| name == *tool) {
            return Error::MissingTool {
                tool,
                fix: "Restart Sona to install it again.".into(),
            };
        }
        return Error::file(
            program,
            "the program wasn't found. Check that it is installed.",
        );
    }
    Error::file(program, error)
}

async fn read_lines(
    stdout: impl AsyncRead + Unpin,
    on_line: &mut (dyn FnMut(&str) + Send),
) -> io::Result<()> {
    let mut stdout = BufReader::new(stdout);
    let mut line = Vec::new();
    while stdout.read_until(b'\n', &mut line).await? > 0 {
        let text = line.strip_suffix(b"\n").unwrap_or(&line);
        let text = text.strip_suffix(b"\r").unwrap_or(text);
        on_line(&String::from_utf8_lossy(text));
        line.clear();
    }
    Ok(())
}

async fn read_end(mut stderr: impl AsyncRead + Unpin) -> String {
    let mut kept = Vec::new();
    let mut chunk = [0; 4096];
    while let Ok(read @ 1..) = stderr.read(&mut chunk).await {
        kept.extend_from_slice(&chunk[..read]);
        if kept.len() > 2 * STDERR_KEPT {
            kept.drain(..kept.len() - STDERR_KEPT);
        }
    }
    let start = kept.len().saturating_sub(STDERR_KEPT);
    String::from_utf8_lossy(&kept[start..]).into_owned()
}

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

/// The process group led by the child.
#[cfg(unix)]
struct Tree(i32);

#[cfg(unix)]
impl Tree {
    fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        let child = command.process_group(0).spawn()?;
        let pid = child.id().expect("the child hasn't been waited for");
        Ok((child, Self(pid as i32)))
    }

    fn kill(&self) {
        const SIGKILL: i32 = 9;
        // SAFETY: kill takes no pointers.
        unsafe { kill(-self.0, SIGKILL) };
    }

    fn is_gone(&self) -> bool {
        // SAFETY: as above. Signal 0 only checks that the group exists.
        unsafe { kill(-self.0, 0) != 0 }
    }
}

#[cfg(unix)]
impl Drop for Tree {
    fn drop(&mut self) {
        self.kill();
    }
}

/// A job object holding the child and everything it starts. Closing it, even by a crash, ends them all.
#[cfg(windows)]
struct Tree(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl Tree {
    fn spawn(command: &mut Command) -> io::Result<(Child, Self)> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let tree = Self(job::create()?);
        let mut child = command.creation_flags(CREATE_NO_WINDOW).spawn()?;
        // The child is still loading here, so it can't have started anything outside the job.
        if let Some(process) = child.raw_handle()
            && let Err(e) = job::assign(&tree.0, process)
            && child.try_wait()?.is_none()
        {
            return Err(e);
        }
        Ok((child, tree))
    }

    fn kill(&self) {
        job::terminate(&self.0);
    }

    fn is_gone(&self) -> bool {
        job::active_processes(&self.0).is_ok_and(|count| count == 0)
    }
}

#[cfg(windows)]
mod job {
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
    use std::ptr::{null, null_mut};

    const BASIC_ACCOUNTING: i32 = 1;
    const EXTENDED_LIMITS: i32 = 9;
    const KILL_ON_JOB_CLOSE: u32 = 0x2000;

    /// JOBOBJECT_EXTENDED_LIMIT_INFORMATION
    #[repr(C)]
    #[derive(Default)]
    struct ExtendedLimits {
        process_time: i64,
        job_time: i64,
        flags: u32,
        min_working_set: usize,
        max_working_set: usize,
        active_processes: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
        io_counters: [u64; 6],
        memory: [usize; 4],
    }

    /// JOBOBJECT_BASIC_ACCOUNTING_INFORMATION
    #[repr(C)]
    #[derive(Default)]
    struct Accounting {
        times: [i64; 4],
        page_faults: u32,
        total_processes: u32,
        active_processes: u32,
        terminated_processes: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> RawHandle;
        fn SetInformationJobObject(
            job: RawHandle,
            class: i32,
            info: *const c_void,
            size: u32,
        ) -> i32;
        fn QueryInformationJobObject(
            job: RawHandle,
            class: i32,
            info: *mut c_void,
            size: u32,
            returned: *mut u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: RawHandle, process: RawHandle) -> i32;
        fn TerminateJobObject(job: RawHandle, exit_code: u32) -> i32;
    }

    fn check(ok: i32) -> io::Result<()> {
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub fn create() -> io::Result<OwnedHandle> {
        // SAFETY: both pointers may be null. A non-null result is a handle only we own.
        let job = unsafe {
            let job = CreateJobObjectW(null(), null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            OwnedHandle::from_raw_handle(job)
        };
        let limits = ExtendedLimits {
            flags: KILL_ON_JOB_CLOSE,
            ..Default::default()
        };
        // SAFETY: `limits` has the layout this class expects, and the size is its own.
        check(unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                EXTENDED_LIMITS,
                (&raw const limits).cast(),
                size_of::<ExtendedLimits>() as u32,
            )
        })?;
        Ok(job)
    }

    pub fn assign(job: &OwnedHandle, process: RawHandle) -> io::Result<()> {
        // SAFETY: the caller's child keeps `process` open.
        check(unsafe { AssignProcessToJobObject(job.as_raw_handle(), process) })
    }

    pub fn terminate(job: &OwnedHandle) {
        // SAFETY: `job` is open.
        unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
    }

    pub fn active_processes(job: &OwnedHandle) -> io::Result<u32> {
        let mut info = Accounting::default();
        // SAFETY: `info` has the layout this class writes, and the size is its own.
        check(unsafe {
            QueryInformationJobObject(
                job.as_raw_handle(),
                BASIC_ACCOUNTING,
                (&raw mut info).cast(),
                size_of::<Accounting>() as u32,
                null_mut(),
            )
        })?;
        Ok(info.active_processes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A script in its own folder, deleted afterwards.
    struct Script(PathBuf);

    impl Script {
        fn new(windows: &str, unix: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("sona process {} {id}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            let script = Self(dir);
            let text = if cfg!(windows) {
                format!("@echo off\r\n{}\r\n", windows.replace('\n', "\r\n"))
            } else {
                unix.to_owned()
            };
            fs::write(script.path(), text).unwrap();
            script
        }

        /// Starts a background process that outlives its parent, says "ready", then waits.
        fn with_grandchild() -> Self {
            Self::new(
                "start /b ping -n 30 127.0.0.1 > \"%~dp0held\"\necho ready\nping -n 30 127.0.0.1 >nul",
                "sleep 30 &\necho $! > \"$(dirname \"$0\")/held\"\necho ready\nwait\n",
            )
        }

        fn path(&self) -> PathBuf {
            self.0.join("script.bat")
        }

        async fn run(
            &self,
            control: &mut watch::Receiver<Control>,
            on_line: &mut (dyn FnMut(&str) + Send),
        ) -> Exit {
            let path = self.path();
            let result = if cfg!(windows) {
                run(&path, &[], control, on_line).await
            } else {
                run(Path::new("/bin/sh"), &[path.into()], control, on_line).await
            };
            result.unwrap()
        }

        /// Windows refuses to delete the file while the grandchild has it open.
        #[cfg(windows)]
        fn grandchild_is_running(&self) -> bool {
            fs::remove_file(self.0.join("held")).is_err()
        }

        #[cfg(unix)]
        fn grandchild_is_running(&self) -> bool {
            let pid = fs::read_to_string(self.0.join("held"))
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            // SAFETY: kill takes no pointers.
            unsafe { kill(pid, 0) == 0 }
        }
    }

    impl Drop for Script {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn reads_lines_with_any_ending() {
        let mut lines = Vec::new();
        let input: &[u8] = b"one\r\n\ntw\xffo\nlast";
        read_lines(input, &mut |line| lines.push(line.to_owned()))
            .await
            .unwrap();
        assert_eq!(lines, ["one", "", "tw\u{fffd}o", "last"]);
    }

    #[tokio::test]
    async fn success_reports_lines() {
        let script = Script::new("echo one\necho two", "echo one; echo two");
        let (_sender, mut control) = watch::channel(Control::Run);
        let mut lines = Vec::new();
        let exit = script
            .run(&mut control, &mut |line| lines.push(line.to_owned()))
            .await;
        assert_eq!(
            (exit, lines),
            (Exit::Success, vec!["one".into(), "two".into()])
        );
    }

    #[tokio::test]
    async fn stopping_ends_grandchildren() {
        for stop in [Control::Cancel, Control::Pause] {
            let script = Script::with_grandchild();
            let (sender, mut control) = watch::channel(Control::Run);
            let mut was_running = false;
            let exit = script
                .run(&mut control, &mut |_| {
                    was_running = script.grandchild_is_running();
                    sender.send_replace(stop);
                })
                .await;
            assert_eq!(exit, Exit::Stopped(stop));
            assert!(was_running);
            assert!(!script.grandchild_is_running());
        }
    }

    #[tokio::test]
    async fn dropping_the_sender_cancels() {
        let script = Script::with_grandchild();
        let (sender, mut control) = watch::channel(Control::Run);
        let mut sender = Some(sender);
        let exit = script.run(&mut control, &mut |_| drop(sender.take())).await;
        assert_eq!(exit, Exit::Stopped(Control::Cancel));
        assert!(!script.grandchild_is_running());
    }

    #[tokio::test]
    async fn dropping_the_future_ends_grandchildren() {
        let script = Script::with_grandchild();
        let (_sender, mut control) = watch::channel(Control::Run);
        let ready = tokio::sync::Notify::new();
        let mut on_line = |_: &str| ready.notify_one();
        tokio::select! {
            exit = script.run(&mut control, &mut on_line) => panic!("{exit:?}"),
            () = ready.notified() => {}
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while script.grandchild_is_running() {
            assert!(Instant::now() < deadline, "the grandchild is still running");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn a_leftover_process_does_not_hold_up_the_result() {
        let script = Script::new("start /b ping -n 30 127.0.0.1", "sleep 30 &");
        let (_sender, mut control) = watch::channel(Control::Run);
        let started = Instant::now();
        assert_eq!(script.run(&mut control, &mut |_| {}).await, Exit::Success);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn already_stopped_starts_nothing() {
        for stop in [Control::Cancel, Control::Pause] {
            let script = Script::new("echo ran", "echo ran");
            let (_sender, mut control) = watch::channel(stop);
            let exit = script.run(&mut control, &mut |line| panic!("{line}")).await;
            assert_eq!(exit, Exit::Stopped(stop));
        }
    }

    #[tokio::test]
    async fn large_stderr_keeps_the_end() {
        let filler = "x".repeat(200);
        let script = Script::new(
            &format!(
                "for /L %%i in (1,1,1500) do echo {filler} 1>&2\necho the end 1>&2\nexit /b 3"
            ),
            &format!(
                "i=0\nwhile [ $i -lt 1500 ]; do echo {filler} >&2; i=$((i+1)); done\necho the end >&2\nexit 3"
            ),
        );
        let (_sender, mut control) = watch::channel(Control::Run);
        let Exit::Failed(stderr) = script.run(&mut control, &mut |_| {}).await else {
            panic!("the script should fail")
        };
        assert_eq!(stderr.len(), STDERR_KEPT);
        assert!(stderr.trim_end().ends_with("the end"));
    }

    #[tokio::test]
    async fn a_missing_program_is_named() {
        let (_sender, mut control) = watch::channel(Control::Run);
        for (name, is_tool) in [("yt-dlp.exe", true), ("ffmpeg", true), ("other", false)] {
            let path = Path::new("no such folder").join(name);
            match run(&path, &[], &mut control, &mut |_| {}).await {
                Err(Error::MissingTool { tool, .. }) => assert!(is_tool && name.starts_with(tool)),
                Err(Error::File { path, .. }) => assert!(!is_tool && path.ends_with(name)),
                other => panic!("{other:?}"),
            }
        }
    }
}
