//! Starting the programs the plugin works with (node, ffmpeg, python3, git) and waiting for
//! them. A program's output goes to files, so that a long one can be left running between two
//! calls and read when it is done.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use otake_plugin_sdk::{host, Error, Result};

use crate::paths;

/// Otake stops a plugin that stays silent for a minute. A line in its log says the plugin is
/// still at work.
const SIGN_OF_LIFE: Duration = Duration::from_secs(20);

/// Where programs are looked for: the folders the admin named, what Otake was started with,
/// and where they usually are when a server was started without a shell.
pub fn search_path() -> String {
    let named = host::setting("tools_path")
        .ok()
        .flatten()
        .unwrap_or_default();
    let inherited = std::env::var("PATH").unwrap_or_default();
    [
        named.trim(),
        inherited.trim(),
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(":")
}

/// A program, with the plugin's own home folder and nothing asked on a terminal.
pub fn command(program: impl AsRef<OsStr>) -> Result<Command> {
    let mut command = Command::new(program);
    command
        .env("PATH", search_path())
        .env("HOME", paths::home()?)
        .env("HYPERFRAMES_SKIP_SKILLS", "1")
        .env("HYPERFRAMES_NO_TELEMETRY", "1")
        .env("HYPERFRAMES_NO_UPDATE_CHECK", "1")
        .env("DO_NOT_TRACK", "1")
        .env("NPM_CONFIG_UPDATE_NOTIFIER", "false")
        .env("NPM_CONFIG_FUND", "false")
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null());
    Ok(command)
}

/// What a program left behind when it ended.
#[derive(Debug, Clone)]
pub struct Done {
    /// Its exit code; -1 when a signal ended it.
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Done {
    pub fn ok(&self) -> bool {
        self.code == 0
    }

    /// The end of what it said, for an error message: its error output, or its output when
    /// it wrote no errors.
    pub fn said(&self) -> String {
        let text = if self.err.trim().is_empty() {
            self.out.trim()
        } else {
            self.err.trim()
        };
        tail(text, 1200)
    }

    /// `Ok` with what it wrote, or what went wrong in `doing`.
    pub fn checked(self, doing: &str) -> Result<Done> {
        if self.ok() {
            Ok(self)
        } else {
            Err(Error::unavailable(format!(
                "{doing} failed (exit {}): {}",
                self.code,
                self.said()
            )))
        }
    }
}

/// The last `most` characters of `text`, on a character boundary.
pub fn tail(text: &str, most: usize) -> String {
    let count = text.chars().count();
    if count <= most {
        return text.to_owned();
    }
    let kept: String = text.chars().skip(count - most).collect();
    format!("…{kept}")
}

/// A program that was started.
pub struct Running {
    child: Child,
    out: PathBuf,
    err: PathBuf,
    started: Instant,
}

impl Running {
    pub fn start(mut command: Command) -> Result<Running> {
        let scratch = paths::scratch()?;
        let stamp = format!("{:x}-{:x}", host::now(), std::process::id());
        let name = |end: &str| scratch.join(format!("run-{stamp}-{}.{end}", unique()));
        let (out, err) = (name("out"), name("err"));
        let file = |path: &PathBuf| {
            std::fs::File::create(path)
                .map_err(|e| Error::internal(format!("cannot write {}: {e}", path.display())))
        };
        let program = command.get_program().to_string_lossy().into_owned();
        let child = command
            .stdout(file(&out)?)
            .stderr(file(&err)?)
            .spawn()
            .map_err(|e| {
                Error::unavailable(format!(
                    "`{program}` does not start: {e}. Is it installed, and in a folder Otake looks in?"
                ))
            })?;
        Ok(Running {
            child,
            out,
            err,
            started: Instant::now(),
        })
    }

    /// How long it has been running, in seconds.
    pub fn seconds(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    /// The last line it wrote so far: where a long job says how far it is.
    pub fn saying(&self) -> Option<String> {
        [&self.err, &self.out].into_iter().find_map(|path| {
            let bytes = std::fs::read(path).ok()?;
            let from = bytes.len().saturating_sub(4096);
            let text = String::from_utf8_lossy(&bytes[from..]).into_owned();
            // A progress line is drawn over itself with carriage returns.
            text.split(['\n', '\r'])
                .map(str::trim)
                .rfind(|line| !line.is_empty())
                .map(|line| tail(line, 160))
        })
    }

    /// Waits up to `most` for it to end. `None`: it is still running.
    pub fn wait(&mut self, most: Duration) -> Result<Option<Done>> {
        let until = Instant::now() + most;
        let mut told = Instant::now();
        loop {
            let ended = self
                .child
                .try_wait()
                .map_err(|e| Error::internal(format!("cannot wait for the program: {e}")))?;
            if let Some(status) = ended {
                let read = |path: &PathBuf| {
                    let text = std::fs::read(path)
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                        .unwrap_or_default();
                    let _ = std::fs::remove_file(path);
                    text
                };
                return Ok(Some(Done {
                    code: status.code().unwrap_or(-1),
                    out: read(&self.out),
                    err: read(&self.err),
                }));
            }
            if Instant::now() >= until {
                return Ok(None);
            }
            if told.elapsed() >= SIGN_OF_LIFE {
                host::log(format!("still working, {} s", self.seconds()));
                told = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    /// Ends it, and forgets what it wrote.
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.out);
        let _ = std::fs::remove_file(&self.err);
    }
}

fn unique() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Runs a program to its end, for at most `most`.
pub fn run(command: Command, most: Duration) -> Result<Done> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut running = Running::start(command)?;
    match running.wait(most)? {
        Some(done) => Ok(done),
        None => {
            running.stop();
            Err(Error::unavailable(format!(
                "`{program}` did not finish in {} s and was stopped",
                most.as_secs()
            )))
        }
    }
}

/// `text` as one word of a shell command.
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_quoted_for_the_shell() {
        assert_eq!(quoted("/a b/c"), "'/a b/c'");
        assert_eq!(quoted("it's"), r"'it'\''s'");
    }

    #[test]
    fn the_end_of_a_long_text_is_kept() {
        assert_eq!(tail("short", 10), "short");
        assert_eq!(tail("abcdefgh", 3), "…fgh");
    }
}
