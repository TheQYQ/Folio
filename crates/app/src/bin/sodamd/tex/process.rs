//! Minimal subprocess runner for external TeX tools.
//!
//! Output is redirected to temporary files rather than pipes so a verbose
//! tool can never deadlock on a full pipe. Commands are executed directly,
//! never through a shell.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Maximum bytes of each output stream read back into memory.
const MAX_OUTPUT_BYTES: u64 = 256 * 1024;
/// Maximum bytes read from the tail of a log file.
pub const MAX_LOG_TAIL_BYTES: u64 = 64 * 1024;

/// One external command invocation.
pub struct CommandSpec<'a> {
    pub program: &'a Path,
    pub args: &'a [OsString],
    pub cwd: &'a Path,
    pub env: &'a [(OsString, OsString)],
    pub timeout: Duration,
}

/// Result of an external command invocation.
#[derive(Clone, Debug, Default)]
pub struct ProcessOutput {
    pub code: Option<i32>,
    pub timed_out: bool,
    pub stdout: String,
    pub stderr: String,
    pub io_error: Option<String>,
}

impl ProcessOutput {
    pub fn success(&self) -> bool {
        self.io_error.is_none() && !self.timed_out && self.code == Some(0)
    }

    pub fn summary(&self) -> String {
        if let Some(error) = &self.io_error {
            return error.clone();
        }
        if self.timed_out {
            return "process timed out".to_owned();
        }
        match self.code {
            Some(code) => format!("exit status {code}"),
            None => "process terminated without a status code".to_owned(),
        }
    }
}

/// Abstract runner so TeX command tests can run without TeX installed.
pub trait Runner: Send + Sync {
    fn run(&self, spec: &CommandSpec<'_>) -> ProcessOutput;
}

/// Runs commands through the operating system.
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, spec: &CommandSpec<'_>) -> ProcessOutput {
        run_system(spec)
    }
}

fn temp_stream_path(tag: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "sodamd-tex-{tag}-{}-{}.log",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

fn run_system(spec: &CommandSpec<'_>) -> ProcessOutput {
    let stdout_path = temp_stream_path("stdout");
    let stderr_path = temp_stream_path("stderr");
    let stdout = match File::create(&stdout_path) {
        Ok(file) => file,
        Err(error) => {
            return ProcessOutput {
                io_error: Some(format!("cannot create stdout capture: {error}")),
                ..Default::default()
            };
        }
    };
    let stderr = match File::create(&stderr_path) {
        Ok(file) => file,
        Err(error) => {
            let _ = fs::remove_file(&stdout_path);
            return ProcessOutput {
                io_error: Some(format!("cannot create stderr capture: {error}")),
                ..Default::default()
            };
        }
    };
    let mut command = Command::new(spec.program);
    command
        .args(spec.args)
        .current_dir(spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));
    for (key, value) in spec.env {
        command.env(key, value);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = fs::remove_file(&stdout_path);
            let _ = fs::remove_file(&stderr_path);
            return ProcessOutput {
                io_error: Some(format!("cannot start {}: {error}", spec.program.display())),
                ..Default::default()
            };
        }
    };
    let started = Instant::now();
    let mut timed_out = false;
    let mut code = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                code = status.code();
                break;
            }
            Ok(None) => {
                if started.elapsed() >= spec.timeout {
                    timed_out = true;
                    kill_tree(&mut child);
                    if let Ok(status) = child.wait() {
                        code = status.code();
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_file(&stdout_path);
                let _ = fs::remove_file(&stderr_path);
                return ProcessOutput {
                    io_error: Some(format!(
                        "cannot wait for {}: {error}",
                        spec.program.display()
                    )),
                    ..Default::default()
                };
            }
        }
    }
    let stdout = read_tail(&stdout_path, MAX_OUTPUT_BYTES);
    let stderr = read_tail(&stderr_path, MAX_OUTPUT_BYTES);
    let _ = fs::remove_file(&stdout_path);
    let _ = fs::remove_file(&stderr_path);
    ProcessOutput {
        code,
        timed_out,
        stdout,
        stderr,
        io_error: None,
    }
}

fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        use std::ffi::OsStr;
        let mut kill = Command::new("taskkill");
        kill.args([
            OsStr::new("/PID"),
            OsStr::new(&child.id().to_string()),
            OsStr::new("/T"),
            OsStr::new("/F"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
        let _ = kill.status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Joins the last `count` lines of `text`.
pub fn tail_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(count);
    lines[start..].join(
        "
",
    )
}

/// Reads at most the last `max_bytes` of a file as lossy UTF-8.
pub fn read_tail(path: &Path, max_bytes: u64) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    if len > max_bytes {
        let _ = file.seek(SeekFrom::Start(len - max_bytes));
    }
    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec<'a>(program: &'a Path, args: &'a [OsString], cwd: &'a Path) -> CommandSpec<'a> {
        CommandSpec {
            program,
            args,
            cwd,
            env: &[],
            timeout: Duration::from_secs(2),
        }
    }

    #[test]
    fn missing_program_reports_spawn_error() {
        let out = run_system(&spec(
            Path::new("sodamd-definitely-missing-command"),
            &[],
            Path::new("."),
        ));
        assert!(out.io_error.is_some());
        assert!(!out.success());
        assert!(out.summary().contains("cannot start"));
    }

    #[test]
    fn system_runner_captures_successful_exit() {
        let (program, args) = if cfg!(windows) {
            (
                PathBuf::from("cmd"),
                vec![OsString::from("/C"), OsString::from("exit 0")],
            )
        } else {
            (
                PathBuf::from("sh"),
                vec![OsString::from("-c"), OsString::from("exit 0")],
            )
        };
        let out = run_system(&spec(&program, &args, Path::new(".")));
        assert!(out.success(), "{out:?}");
        assert_eq!(out.code, Some(0));
    }

    #[test]
    fn read_tail_keeps_the_end_of_large_files() {
        let path = temp_stream_path("tail");
        fs::write(&path, b"0123456789").unwrap();
        assert_eq!(read_tail(&path, 4), "6789");
        let _ = fs::remove_file(path);
    }
}
