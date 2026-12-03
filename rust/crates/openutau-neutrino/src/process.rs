//! C# `Util/ProcessRunner.cs` and `NeutrinoServerLauncher`.

use std::collections::HashMap;
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use parking_lot::Mutex;

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
pub const NEUTRINO_SERVER_PORT: u16 = 12345;
pub const VOCODER_SERVER_PORT: u16 = 23456;

fn thread_number() -> String {
    let id = format!("{:?}", thread::current().id());
    id.chars().filter(char::is_ascii_digit).collect()
}

#[cfg(windows)]
fn configure(command: &mut Command, args: &str, hide: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if !args.is_empty() {
        command.raw_arg(args);
    }
    if hide {
        command.creation_flags(CREATE_NO_WINDOW);
    }
}

#[cfg(not(windows))]
fn configure(command: &mut Command, args: &str, _hide: bool) {
    command.args(split_args(args));
}

/// Splits a command line the way .NET does on Unix: whitespace separates, double quotes group.
#[cfg_attr(windows, allow(dead_code))]
pub fn split_args(args: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    for c in args.chars() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    result.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        result.push(current);
    }
    result
}

/// `ProcessRunner.Run`: stdout and stderr, then `Exit code N` or `Killed due to timeout.`.
pub fn run(file: &Path, args: &str) -> anyhow::Result<String> {
    if !file.is_file() {
        anyhow::bail!("Executable {} not found.", file.display());
    }
    let mut command = Command::new(file);
    configure(&mut command, args, true);
    command.env("LANG", "ja_JP.utf8").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let mut stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let out_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let err_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let thread = thread_number();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if started.elapsed() >= DEFAULT_TIMEOUT {
            log::warn!("ProcessRunner >>> [thread-{thread}] Timeout, killing...");
            match child.kill() {
                Ok(()) => log::warn!("ProcessRunner >>> [thread-{thread}] Killed."),
                Err(e) => log::error!("ProcessRunner >>> [thread-{thread}] Failed to kill\n{e}"),
            }
            let _ = child.wait();
            break None;
        }
        thread::sleep(Duration::from_millis(5));
    };
    let mut output = out_reader.join().unwrap_or_default();
    let errors = err_reader.join().unwrap_or_default();
    for line in errors.lines() {
        log::error!("ProcessRunner >>> [thread-{thread}] {line}");
    }
    output.push_str(&errors);
    match status {
        Some(status) => output.push_str(&format!("Exit code {}", status.code().unwrap_or(-1))),
        None => output.push_str("Killed due to timeout.\n"),
    }
    Ok(output)
}

/// Runs the client when it exists, else the standalone executable.
pub fn run_neutrino(client: &Path, exe: &Path, args: &str) -> anyhow::Result<String> {
    log::info!("NEUTRINO args: {args}");
    if client.is_file() {
        run(client, args)
    } else {
        run(exe, args)
    }
}

static SERVERS: Lazy<Mutex<HashMap<PathBuf, Child>>> = Lazy::new(Default::default);

fn is_server_ready(port: Option<u16>) -> bool {
    let Some(port) = port else {
        return false;
    };
    TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(50)).is_ok()
}

fn wait_for_server_ready(port: Option<u16>) {
    if port.is_none() {
        return;
    }
    for _ in 0..50 {
        if is_server_ready(port) {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// `NeutrinoServerLauncher.EnsureStarted`: starts the server once, unless something already
/// listens on its port. C# also skips when a process of the same name runs; only the port and
/// the servers started here are checked.
pub fn ensure_server_started(server_exe: &Path, port: Option<u16>) {
    if server_exe.as_os_str().is_empty() || !server_exe.is_file() {
        return;
    }
    let server_exe = std::path::absolute(server_exe).unwrap_or_else(|_| server_exe.to_path_buf());
    if is_server_ready(port) {
        log::info!("Background server already running: {}", server_exe.display());
        return;
    }
    let mut servers = SERVERS.lock();
    if let Some(child) = servers.get_mut(&server_exe) {
        if matches!(child.try_wait(), Ok(None)) {
            return;
        }
        servers.remove(&server_exe);
    }
    if is_server_ready(port) {
        return;
    }
    let mut command = Command::new(&server_exe);
    configure(&mut command, "", false);
    command.env("LANG", "ja_JP.utf8").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(dir) = server_exe.parent() {
        command.current_dir(dir);
    }
    match command.spawn() {
        Ok(child) => {
            servers.insert(server_exe.clone(), child);
            wait_for_server_ready(port);
            log::info!("Started background server: {}", server_exe.display());
        }
        Err(e) => log::error!("Failed to start {}: {e}", server_exe.display()),
    }
}

/// Stops the servers started here, as C# does when the process exits.
pub fn stop_all_servers() {
    let servers: Vec<Child> = SERVERS.lock().drain().map(|(_, child)| child).collect();
    for mut child in servers {
        if matches!(child.try_wait(), Ok(Some(_))) {
            continue;
        }
        if let Err(e) = child.kill() {
            log::warn!("Failed to stop background server process. {e}");
        }
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_executables_fail_like_csharp() {
        let error = run(Path::new("missing/NEUTRINO.exe"), "").unwrap_err().to_string();

        assert_eq!(error, format!("Executable {} not found.", Path::new("missing/NEUTRINO.exe").display()));
        ensure_server_started(Path::new("missing/neutrino_server.exe"), Some(NEUTRINO_SERVER_PORT));
        assert!(SERVERS.lock().is_empty());
    }

    #[test]
    fn split_args_keeps_quoted_spaces() {
        assert_eq!(split_args(r#""a b.lab" c.lab -k 0 -m -t"#), vec!["a b.lab", "c.lab", "-k", "0", "-m", "-t"]);
    }
}
