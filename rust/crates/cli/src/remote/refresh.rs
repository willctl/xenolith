//! Keep the app's stdio pipes open across client updates. Until the installed
//! file changes the router runs in this process. Afterwards it runs in one
//! replaceable child. Only the MCP handshake crosses a version boundary.
use super::{Messages, Remote, projects::claude};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use xenolith_core::{paths::AppPaths, sys::file_identity, text::hash_text};

const RESUME: &str = "XENOLITH_RESUME_PAIRING";

struct Client {
    process: Child,
    output: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Client {
    fn drop(&mut self) {
        // EOF lets the router finish any accepted calls and release its leases.
        if self.output.is_none() {
            // A candidate that never completed initialize has seen no tools.
            let _ = self.process.kill();
        }
        drop(self.process.stdin.take());
        let _ = self.process.wait();
        if let Some(output) = self.output.take() {
            let _ = output.join();
        }
    }
}

impl Client {
    fn send(&mut self, msg: &Value) -> Option<()> {
        let line = format!("{msg}\n");
        self.process.stdin.as_mut()?.write_all(line.as_bytes()).ok()
    }

    fn start(path: &Path, pairing: &str, hooks: bool, hello: &Value, initialized: bool) -> Option<Self> {
        let mut cmd = Command::new(path);
        cmd.args(["remote", "serve"]).env(RESUME, pairing);
        if hooks {
            cmd.arg("--claude-hooks");
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let process = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
        let mut client = Self { process, output: None };
        let mut input = client.process.stdin.take()?;
        let request = format!("{hello}\n");
        let mut reader = BufReader::new(client.process.stdout.take()?);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut line = String::new();
            if input.write_all(request.as_bytes()).is_ok() && reader.read_line(&mut line).is_ok() {
                let _ = tx.send((line, input, reader));
            }
        });
        // Claude Code's local hook has a two second deadline. Leave most
        // of that time for the current client if the replacement stalls.
        let timeout = if hello["params"]["clientInfo"]["name"] == "claude-code" { Duration::from_millis(400) } else { Duration::from_secs(2) };
        let (line, input, mut reader) = rx.recv_timeout(timeout).ok()?;
        client.process.stdin = Some(input);
        let reply: Value = serde_json::from_str(&line).ok()?;
        if reply["id"] != hello["id"] || reply["result"]["serverInfo"]["name"] != "xenolith" || reply["result"]["protocolVersion"] != hello["params"]["protocolVersion"] {
            return None;
        }
        if initialized {
            client.send(&serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        }
        client.output = Some(std::thread::spawn(move || {
            let _ = io::copy(&mut reader, &mut io::stdout());
        }));
        Some(client)
    }
}

fn installed() -> Option<PathBuf> {
    let name = format!("xenolith{}", std::env::consts::EXE_SUFFIX);
    let path = AppPaths::current().runtime_dir().join(name);
    // Never follow a project executable or look up a replacement on PATH.
    if !path.is_absolute() || path.is_symlink() {
        return None;
    }
    let path = path.canonicalize().ok()?;
    (path == std::env::current_exe().ok()?.canonicalize().ok()?).then_some(path)
}

#[derive(Default)]
struct Handshake {
    hello: Option<Value>,
    initialized: bool,
    // Track only the interval between a hook and its call. The router
    // alone verifies roles and consumes the one-use grant.
    pending: HashMap<String, Instant>,
}

impl Handshake {
    fn observe(&mut self, msg: &Value) {
        match msg["method"].as_str() {
            Some("initialize") if self.hello.is_none() && msg.get("id").is_some() => self.hello = Some(msg.clone()),
            Some("notifications/initialized") => self.initialized = true,
            Some("tools/call") if msg["params"]["name"] == claude::HOOK => {
                if let Some(id) = msg["params"]["arguments"]["tool_use_id"].as_str().filter(|s| s.len() <= 256)
                    && self.pending.len() < claude::MAX_PENDING
                {
                    self.pending.insert(id.to_owned(), Instant::now());
                }
            }
            Some("tools/call") => {
                if let Some(id) = msg["params"]["_meta"]["claudecode/toolUseId"].as_str() {
                    self.pending.remove(id);
                }
            }
            _ => {}
        }
    }
}

pub(super) struct Watch {
    file: Option<(PathBuf, (u64, u64))>,
    hooks: bool,
    retry: Option<((u64, u64), Instant)>,
}

impl Watch {
    pub(super) fn new(hooks: bool) -> Self {
        let file = installed().and_then(|path| file_identity(&path).map(|id| (path, id)));
        Self { file, hooks, retry: None }
    }

    fn replacement(&mut self, session: &mut Handshake, pairing: &str) -> Option<Client> {
        let (path, current) = self.file.as_mut()?;
        let hello = session.hello.as_ref()?;
        session.pending.retain(|_, at| at.elapsed() < claude::TTL);
        if !session.pending.is_empty() {
            return None;
        }
        let id = file_identity(path)?;
        if *current == id || path.is_symlink() || self.retry.is_some_and(|(failed, at)| failed == id && at > Instant::now()) {
            return None;
        }
        let next = Client::start(path, pairing, self.hooks, hello, session.initialized);
        if next.is_some() {
            *current = id;
            // Once replaced, a failed candidate's inode can be reused.
            self.retry = None;
        } else {
            eprintln!("xenolith: could not load the updated client. Keeping this connection.");
            self.retry = Some((id, Instant::now() + Duration::from_secs(15)));
        }
        next
    }

    pub(super) fn serve(mut self, remote: Remote, lines: Messages, run: impl FnOnce(Remote, Messages) -> Option<()>) -> Option<()> {
        // A changed pairing or a switch between automatic and app access
        // requires a reconnect. Keep credentials off the command line.
        let pairing = hash_text(&format!("{}:{}:{}", remote.projects, remote.url, remote.token), 64);
        if let Some(expected) = std::env::var_os(RESUME) {
            return (expected == pairing.as_str()).then(|| run(remote, lines))?;
        }
        if self.file.is_none() {
            return run(remote, lines);
        }
        let mut session = Handshake::default();
        let mut lines = lines.peekable();
        let mut child: Option<Client> = None;
        let mut original = Some((run, remote));
        loop {
            let mut replacement = None;
            // Leave the first request for the new version in the input buffer.
            let mut batch = std::iter::from_fn(|| {
                lines.next_if(|msg| {
                    replacement = self.replacement(&mut session, &pairing);
                    if replacement.is_some() {
                        return false;
                    }
                    session.observe(msg);
                    true
                })
            });
            if let Some((first, remote)) = original.take() {
                first(remote, &mut batch)?;
            } else if let Some(mut active) = child.take() {
                for msg in batch {
                    active.send(&msg)?;
                }
            }
            if replacement.is_none() {
                return Some(());
            }
            child = replacement;
        }
    }
}
