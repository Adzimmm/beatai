//! The Agent: the panel and brain the family of apps shares (`adzim-agent`), and this app as its MCP server.
//!
//! The brain starts `BeatAI --mcp`, a second copy of this program without a window. It passes each message on to the
//! open window over a local connection, whose port and password are in the Agent's folder (connection.json).

use crate::app::App;
use crate::io::Wake;
use crate::tools;
use serde_json::{Value, json};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Result, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, channel, sync_channel};
use std::time::Duration;

const FILE: &str = "connection.json";

/// One tool to run, and where its answer goes.
struct Ask {
    tool: String,
    args: Value,
    answer: SyncSender<std::result::Result<Value, String>>,
    /// nobody waits for the answer any more: it must not be run late, the Agent may have asked again
    dropped: Arc<AtomicBool>,
}

pub struct Link {
    asks: Receiver<Ask>,
    next: Vec<Ask>,
    out: PathBuf,
    attached: PathBuf,
    /// held while this window has the Agent's folder
    _lock: std::fs::File,
}

impl Link {
    /// `None` when the connection could not be opened: the app then has no Agent.
    pub fn open(wake: Wake) -> Option<Link> {
        let made = Self::start(&dirs::data_dir()?.join("BeatAI"), wake);
        made.inspect_err(|e| eprintln!("agent: {e}")).ok()
    }

    fn start(home: &Path, wake: Wake) -> Result<Link> {
        // each window has its own chat: the first the lasting one, others one that goes with them
        let first = home.join("agent");
        std::fs::create_dir_all(&first)?;
        let others = home.join("agent-windows");
        clear_old(&others);
        let lock = std::fs::File::create(first.join("lock"))?;
        let (dir, lock) = if lock.try_lock().is_ok() {
            // a chat left by a crash
            for f in ["state.json", "sessions.json"] {
                let _ = std::fs::remove_file(first.join(f));
            }
            (first, lock)
        } else {
            let dir = others.join(std::process::id().to_string());
            std::fs::create_dir_all(&dir)?;
            let _ = std::fs::copy(first.join("settings.json"), dir.join("settings.json"));
            let lock = std::fs::File::create(dir.join("lock"))?;
            let _ = lock.try_lock();
            (dir, lock)
        };
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let password = password();
        let about = json!({"port": listener.local_addr()?.port(), "password": password}).to_string();
        write_private(&dir.join(FILE), &about)?;
        let (tx, asks) = channel::<Ask>();
        std::thread::Builder::new().name("agent".into()).spawn(move || {
            for c in listener.incoming().flatten() {
                let (tx, wake, password) = (tx.clone(), wake.clone(), password.clone());
                std::thread::spawn(move || {
                    let _ = serve(c, &password, |tool, args| {
                        let (answer, got) = sync_channel(1);
                        let dropped = Arc::new(AtomicBool::new(false));
                        tx.send(Ask { tool, args, answer, dropped: dropped.clone() }).map_err(|_| "BeatAI is closing.".to_owned())?;
                        wake();
                        // a dialog of the system may hold the window for a while
                        got.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|_| {
                            dropped.store(true, Ordering::SeqCst);
                            Err("BeatAI is busy. Nothing was changed.".to_owned())
                        })
                    });
                });
            }
        })?;
        let out = dirs::audio_dir().or_else(dirs::home_dir).unwrap_or_default().join("BeatAI");
        let attached = dir.join("work").join("attached");
        adzim_agent::set_host(adzim_agent::Host { dir, cli: std::env::current_exe()?, out: out.clone(), path: search_path() });
        Ok(Link { asks, next: Vec::new(), out, attached, _lock: lock })
    }

    /// Runs what the Agent asked for. While a hand holds something in the song, it waits.
    pub fn tick(&mut self, app: &mut App) {
        self.next.extend(self.asks.try_iter());
        if app.pressed.is_some() {
            return;
        }
        for Ask { tool, args, answer, dropped } in std::mem::take(&mut self.next) {
            if !dropped.load(Ordering::SeqCst) {
                let _ = answer.send(tools::call(app, &tool, &args, &self.out, &self.attached));
            }
        }
    }
}

/// The app may be started from Finder or the Start menu, where PATH may hold only the system's folders.
fn search_path() -> std::ffi::OsString {
    let home = dirs::home_dir().unwrap_or_default();
    let mut v: Vec<PathBuf> = vec![];
    // the tools that came with the app, or in AI Suite those all its apps share, beside their folders
    if let Some(app) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        v.extend([Some(app), app.parent()].into_iter().flatten().map(|p| p.join("tools")).find(|t| t.join("uv.exe").is_file()));
    }
    v.push(home.join(".local/bin"));
    if cfg!(windows) {
        for (k, d) in [("LOCALAPPDATA", "Programs/claude"), ("LOCALAPPDATA", "Microsoft/WinGet/Links"), ("APPDATA", "npm")] {
            v.extend(std::env::var_os(k).map(|f| PathBuf::from(f).join(d)));
        }
    } else {
        v.extend(["/opt/homebrew/bin".into(), "/usr/local/bin".into(), home.join(".npm-global/bin")]);
    }
    v.push(home.join(".bun/bin"));
    v.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).filter(|p| p.is_absolute()));
    if !cfg!(windows) {
        v.extend(["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from));
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|p| seen.insert(p.clone()));
    std::env::join_paths(v).unwrap_or_default()
}

/// Folders of second windows that are gone.
fn clear_old(folder: &Path) {
    for d in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
        let free = std::fs::File::open(d.join("lock")).map_or(true, |f| f.try_lock().is_ok());
        if free {
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}

/// Not to be guessed: the hasher's keys come from the system's own random numbers.
fn password() -> String {
    (0..4).map(|_| format!("{:016x}", RandomState::new().build_hasher().finish())).collect()
}

fn write_private(path: &Path, text: &str) -> Result<()> {
    let _ = std::fs::remove_file(path);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path)?.write_all(text.as_bytes())
}

/// One connection: the password, then a JSON-RPC message on each line.
fn serve(c: TcpStream, password: &str, run: impl Fn(String, Value) -> std::result::Result<Value, String>) -> Result<()> {
    let mut out = c.try_clone()?;
    let mut lines = BufReader::new(c).lines();
    if lines.next().transpose()?.as_deref() != Some(password) {
        return Ok(());
    }
    for line in lines {
        if let Some(a) = reply(&line?, &run) {
            out.write_all(format!("{a}\n").as_bytes())?;
        }
    }
    Ok(())
}

fn reply(line: &str, run: &impl Fn(String, Value) -> std::result::Result<Value, String>) -> Option<Value> {
    let m: Value = serde_json::from_str(line).ok()?;
    // without an id it is news, not a question
    let id = m.get("id")?.clone();
    let p = &m["params"];
    let result = match m["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": p["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "BeatAI", "version": env!("CARGO_PKG_VERSION")},
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools::list()}),
        "tools/call" => {
            let (text, bad) = match run(p["name"].as_str().unwrap_or_default().into(), p["arguments"].clone()) {
                Ok(v) => (v.to_string(), false),
                Err(e) => (e, true),
            };
            json!({"content": [{"type": "text", "text": text}], "isError": bad})
        }
        _ => return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Unknown method"}})),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// `BeatAI --mcp`: between the brain (stdin, stdout) and the open window.
pub fn mcp() -> Result<()> {
    let dir = PathBuf::from(std::env::var_os("ADZIM_DIR").unwrap_or_default());
    let about: Value = serde_json::from_slice(&std::fs::read(dir.join(FILE))?)?;
    let port = about["port"].as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(0);
    let mut c = TcpStream::connect(("127.0.0.1", port))?;
    c.write_all(format!("{}\n", about["password"].as_str().unwrap_or_default()).as_bytes())?;
    let from = BufReader::new(c.try_clone()?);
    let back = std::thread::spawn(move || {
        let mut out = std::io::stdout();
        for l in from.lines().map_while(Result::ok) {
            if out.write_all(format!("{l}\n").as_bytes()).and_then(|()| out.flush()).is_err() {
                return;
            }
        }
    });
    for l in std::io::stdin().lock().lines() {
        c.write_all(format!("{}\n", l?).as_bytes())?;
    }
    // answers still on their way
    let _ = c.shutdown(std::net::Shutdown::Write);
    let _ = back.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_goes_through_the_connection_and_a_stranger_does_not() {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let _ = serve(c, "right", |name, _| if name == "x" { Ok(json!({"a": 1})) } else { Err("no".into()) });
            }
        });
        let ask = |password: &str| {
            let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let lines = [json!({"method": "notifications/initialized"}), json!({"id": 1, "method": "tools/list"}), json!({"id": 2, "method": "tools/call", "params": {"name": "x"}})];
            let _ = c.write_all(format!("{password}\n{}\n{}\n{}\n", lines[0], lines[1], lines[2]).as_bytes());
            let _ = c.shutdown(std::net::Shutdown::Write);
            BufReader::new(c).lines().map_while(Result::ok).collect::<Vec<_>>()
        };
        let got = ask("right");
        assert_eq!(got.len(), 2);
        assert!(got[0].contains("get_song") && got[1].contains(r#"{\"a\":1}"#));
        assert!(ask("wrong").is_empty());
        assert_ne!(password(), password());
    }
}
