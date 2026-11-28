use crate::model::WorkState;
use anyhow::{anyhow, Result};
use egui::Context as EguiCtx;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::Sender as StdSender;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::mpsc::UnboundedSender;

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn AttachConsole(dwProcessId: u32) -> i32;
    fn FreeConsole() -> i32;
    fn GetConsoleWindow() -> *mut std::ffi::c_void;
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn ShowWindow(hWnd: *mut std::ffi::c_void, nCmdShow: i32) -> i32;
}

/// opencode allocates its own console even with CREATE_NO_WINDOW.
/// Attach to it briefly and hide the window so no cmd popup is visible.
#[cfg(windows)]
fn hide_child_console(pid: u32) {
    unsafe {
        FreeConsole();
        for _ in 0..50 {
            if AttachConsole(pid) != 0 {
                let hwnd = GetConsoleWindow();
                if !hwnd.is_null() {
                    ShowWindow(hwnd, 0); // SW_HIDE
                    FreeConsole();
                    return;
                }
                FreeConsole();
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    }
}

/// A file handed to OpenCode together with the prompt (image, PDF, text, ...).
#[derive(Clone, Debug)]
pub struct Attachment {
    pub path: PathBuf,
    pub name: String,
}

impl Attachment {
    pub fn new(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        Self { path, name }
    }

    fn uri(&self) -> String {
        file_uri(&self.path)
    }
}

/// Absolute local path as a `file:///` URL the OpenCode server can read.
pub fn file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file:///");
    for ch in raw.chars() {
        match ch {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' | '/' | ':' => out.push(ch),
            _ => {
                let mut buf = [0u8; 4];
                for b in ch.encode_utf8(&mut buf).bytes() {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
        }
    }
    out
}

#[derive(Debug)]
pub enum Cmd {
    Start {
        dir: PathBuf,
        config: Option<PathBuf>,
    },
    NewSession {
        cat_id: String,
        agent: String,
        model: Option<(String, String)>,
    },
    Prompt {
        session_id: String,
        text: String,
        files: Vec<Attachment>,
    },
    ReplyPermission {
        session_id: String,
        request_id: String,
        decision: String,
    },
    Interrupt {
        session_id: String,
    },
    FetchModels,
    FetchCustomModels {
        url: String,
        key: String,
    },
}

#[derive(Clone, Debug)]
pub struct ModelInfo {
    pub id: String,
    pub image: bool,
}

#[derive(Debug)]
pub enum Ev {
    Log(String),
    Ready,
    Models(Vec<ModelInfo>),
    CustomModels(Vec<String>),
    Session {
        cat_id: String,
        session_id: String,
    },
    State {
        session_id: String,
        state: WorkState,
    },
    Action {
        session_id: String,
        text: String,
    },
    Bubble {
        session_id: String,
        text: String,
    },
    FinalText {
        session_id: String,
        text: String,
    },
    Usage {
        session_id: String,
        tokens: u64,
        cost: f64,
    },
    Permission {
        session_id: String,
        request_id: String,
        action: String,
        resources: Vec<String>,
        message: String,
    },
    Done {
        session_id: String,
    },
    Error {
        session_id: Option<String>,
        message: String,
    },
}

pub struct Bridge {
    pub tx: UnboundedSender<Cmd>,
}

impl Bridge {
    pub fn spawn(events: StdSender<Ev>, ctx: EguiCtx) -> Self {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Cmd>();

        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = events.send(Ev::Error {
                        session_id: None,
                        message: format!("runtime: {e}"),
                    });
                    return;
                }
            };
            rt.block_on(async move {
                let mut state = ClientState {
                    events,
                    ctx,
                    http: None,
                    base: String::new(),
                    dir: None,
                    child: None,
                    sse: None,
                };
                while let Some(cmd) = rx.recv().await {
                    state.handle(cmd).await;
                    state.ctx.request_repaint();
                }
            });
        });

        Self { tx }
    }

    pub fn send(&self, cmd: Cmd) {
        if self.tx.send(cmd).is_err() {
            // bridge thread stopped; UI shows the log from the earlier error
        }
    }
}

struct ClientState {
    events: StdSender<Ev>,
    ctx: EguiCtx,
    http: Option<reqwest::Client>,
    base: String,
    dir: Option<PathBuf>,
    child: Option<Child>,
    sse: Option<tokio::task::JoinHandle<()>>,
}

impl ClientState {
    fn emit(&self, ev: Ev) {
        let _ = self.events.send(ev);
    }

    async fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Start { dir, config } => self.start(dir, config).await,
            Cmd::NewSession {
                cat_id,
                agent,
                model,
            } => self.new_session(cat_id, agent, model).await,
            Cmd::Prompt {
                session_id,
                text,
                files,
            } => {
                let mut body = json!({ "text": text });
                if !files.is_empty() {
                    let list: Vec<Value> = files
                        .iter()
                        .map(|f| json!({ "uri": f.uri(), "name": f.name }))
                        .collect();
                    body["files"] = Value::Array(list);
                }
                self.post(
                    &format!("/api/session/{session_id}/prompt"),
                    body,
                    Some(session_id),
                )
                .await;
            }
            Cmd::ReplyPermission {
                session_id,
                request_id,
                decision,
            } => {
                self.post(
                    &format!("/api/session/{session_id}/permission/{request_id}/reply"),
                    json!({ "decision": decision }),
                    Some(session_id),
                )
                .await;
            }
            Cmd::Interrupt { session_id } => {
                self.post(
                    &format!("/api/session/{session_id}/interrupt"),
                    json!({}),
                    Some(session_id),
                )
                .await;
            }
            Cmd::FetchModels => self.fetch_models().await,
            Cmd::FetchCustomModels { url, key } => self.fetch_custom_models(url, key).await,
        }
    }

    fn opencode_command() -> Command {
        // Explicit override wins on every platform.
        if let Ok(p) = std::env::var("MEOWFICE_OPENCODE") {
            if !p.trim().is_empty() {
                return Command::new(p);
            }
        }

        #[cfg(not(windows))]
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_default();
        let mut candidates: Vec<PathBuf> = Vec::new();

        #[cfg(windows)]
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(
                PathBuf::from(local)
                    .join("Programs")
                    .join("OpenCode")
                    .join("opencode.exe"),
            );
        }

        #[cfg(target_os = "macos")]
        {
            candidates.push(PathBuf::from(&home).join(".opencode/bin/opencode"));
            candidates.push(PathBuf::from("/opt/homebrew/bin/opencode")); // Apple Silicon
            candidates.push(PathBuf::from("/usr/local/bin/opencode")); // Intel / Homebrew
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        candidates.push(PathBuf::from(&home).join(".local/bin/opencode"));

        if let Some(exe) = candidates.into_iter().find(|p| p.is_file()) {
            return Command::new(exe);
        }
        // Last resort: whatever `opencode` resolves to on PATH.
        Command::new("opencode")
    }

    async fn start(&mut self, dir: PathBuf, config: Option<PathBuf>) {
        self.emit(Ev::Log("stopping previous OpenCode server".into()));
        if let Some(mut child) = self.child.take() {
            let _ = child.kill().await;
        }
        if let Some(sse) = self.sse.take() {
            sse.abort();
        }
        self.http = None;
        self.base.clear();
        self.dir = Some(dir.clone());

        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .ok()
            .and_then(|l| l.local_addr().ok())
            .map(|a| a.port())
            .unwrap_or(4876);

        let mut cmd = Self::opencode_command();
        cmd.kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console popup
        cmd.args([
            "serve",
            "--port",
            &port.to_string(),
            "--hostname",
            "127.0.0.1",
            "--print-logs",
        ])
        .current_dir(&dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        if let Some(cfg) = config {
            cmd.env("OPENCODE_CONFIG", cfg);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                self.emit(Ev::Error {
                    session_id: None,
                    message: format!("cannot start opencode: {e}"),
                });
                return;
            }
        };
        #[cfg(windows)]
        if let Some(pid) = child.id() {
            std::thread::spawn(move || hide_child_console(pid));
        }
        let stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                self.emit(Ev::Error {
                    session_id: None,
                    message: "opencode stdout unavailable".into(),
                });
                return;
            }
        };

        let mut lines = BufReader::new(stdout).lines();
        let mut password = String::new();
        let mut base = String::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(25);
        loop {
            let line = match tokio::time::timeout_at(deadline, lines.next_line()).await {
                Ok(Ok(Some(l))) => l,
                _ => break,
            };
            if line.contains("server password") {
                password = line.split_whitespace().last().unwrap_or("").trim().to_string();
            }
            if line.contains("server listening on") {
                if let Some(url) = line.split_whitespace().last() {
                    base = url.trim_end_matches('/').to_string();
                }
            }
            if !password.is_empty() && !base.is_empty() {
                break;
            }
        }

        if password.is_empty() || base.is_empty() {
            self.emit(Ev::Error {
                session_id: None,
                message: "opencode server did not report url/password".into(),
            });
            let _ = child.kill().await;
            return;
        }

        let auth_value = format!(
            "Basic {}",
            base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                format!("opencode:{password}")
            )
        );
        let mut headers = reqwest::header::HeaderMap::new();
        if let Ok(value) = reqwest::header::HeaderValue::from_str(&auth_value) {
            headers.insert(reqwest::header::AUTHORIZATION, value);
        }
        let http = match reqwest::Client::builder().default_headers(headers).build() {
            Ok(c) => c,
            Err(e) => {
                self.emit(Ev::Error {
                    session_id: None,
                    message: format!("http client: {e}"),
                });
                return;
            }
        };

        self.http = Some(http.clone());
        self.base = base.clone();
        self.child = Some(child);
        self.emit(Ev::Ready);
        self.emit(Ev::Log(format!("OpenCode ready at {base}")));

        let events = self.events.clone();
        let ctx = self.ctx.clone();
        self.sse = Some(tokio::spawn(async move {
            sse_loop(http, base, events, ctx).await;
        }));
    }

    async fn post(&self, path: &str, body: Value, sid: Option<String>) {
        let Some(http) = &self.http else {
            self.emit(Ev::Error {
                session_id: sid,
                message: "server not started".into(),
            });
            return;
        };
        match http
            .post(format!("{}{path}", self.base))
            .json(&body)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(v) = resp.json::<Value>().await {
                    if let Some(err) = v.get("error") {
                        self.emit(Ev::Error {
                            session_id: sid,
                            message: err.to_string(),
                        });
                    }
                }
            }
            Ok(resp) => {
                let code = resp.status();
                let text = resp.text().await.unwrap_or_default();
                self.emit(Ev::Error {
                    session_id: sid,
                    message: format!("HTTP {code}: {}", truncate(&text, 200)),
                });
            }
            Err(e) => self.emit(Ev::Error {
                session_id: sid,
                message: format!("request: {e}"),
            }),
        }
    }

    async fn new_session(&self, cat_id: String, agent: String, model: Option<(String, String)>) {
        let Some(dir) = &self.dir else {
            self.emit(Ev::Error {
                session_id: None,
                message: "open a project folder first".into(),
            });
            return;
        };
        let mut body = json!({
            "title": format!("MeowFice - {cat_id}"),
            "location": { "directory": dir.to_string_lossy() },
            "agent": agent
        });
        if let Some((provider, id)) = model {
            body["model"] = json!({ "providerID": provider, "id": id });
        }
        let Some(http) = &self.http else {
            self.emit(Ev::Error {
                session_id: None,
                message: "server not started".into(),
            });
            return;
        };
        match http
            .post(format!("{}/api/session", self.base))
            .json(&body)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(v) = resp.json::<Value>().await {
                    let data = v.get("data").unwrap_or(&v);
                    if let Some(id) = data["id"].as_str() {
                        self.emit(Ev::Session {
                            cat_id,
                            session_id: id.to_string(),
                        });
                    }
                }
            }
            Ok(resp) => {
                let code = resp.status();
                let text = resp.text().await.unwrap_or_default();
                self.emit(Ev::Error {
                    session_id: None,
                    message: format!("session HTTP {code}: {}", truncate(&text, 240)),
                });
            }
            Err(e) => self.emit(Ev::Error {
                session_id: None,
                message: format!("session: {e}"),
            }),
        }
    }

    async fn fetch_models(&self) {
        let Some(http) = &self.http else { return };
        if let Ok(resp) = http.get(format!("{}/api/model", self.base)).send().await {
            if let Ok(v) = resp.json::<Value>().await {
                let data = v.get("data").unwrap_or(&v);
                let mut out = Vec::new();
                if let Some(arr) = data.as_array() {
                    for m in arr {
                        let p = m["providerID"].as_str().unwrap_or("");
                        let id = m["id"].as_str().unwrap_or("");
                        if p.is_empty() || id.is_empty() {
                            continue;
                        }
                        let image = m["capabilities"]["input"]
                            .as_array()
                            .map(|a| a.iter().any(|v| v.as_str() == Some("image")))
                            .unwrap_or(false);
                        out.push(ModelInfo {
                            id: format!("{p}/{id}"),
                            image,
                        });
                    }
                }
                self.emit(Ev::Models(out));
            }
        }
    }

    async fn fetch_custom_models(&self, url: String, key: String) {
        let url = format!("{}/models", url.trim_end_matches('/'));
        let client = match reqwest::Client::builder().build() {
            Ok(c) => c,
            Err(e) => {
                self.emit(Ev::Error {
                    session_id: None,
                    message: format!("client: {e}"),
                });
                return;
            }
        };
        let mut req = client.get(url);
        if !key.is_empty() {
            req = req.bearer_auth(key);
        }
        match req.send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(v) = resp.json::<Value>().await {
                    let mut out = Vec::new();
                    if let Some(arr) = v["data"].as_array() {
                        for m in arr {
                            if let Some(id) = m["id"].as_str() {
                                out.push(id.to_string());
                            }
                        }
                    }
                    self.emit(Ev::CustomModels(out));
                }
            }
            Ok(resp) => self.emit(Ev::Error {
                session_id: None,
                message: format!("models HTTP {}", resp.status()),
            }),
            Err(e) => self.emit(Ev::Error {
                session_id: None,
                message: format!("models: {e}"),
            }),
        }
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "..."
    }
}

async fn sse_loop(http: reqwest::Client, base: String, events: StdSender<Ev>, ctx: EguiCtx) {
    let mut texts: HashMap<String, String> = HashMap::new();
    let mut tool_names: HashMap<String, String> = HashMap::new();
    loop {
        let result = http.get(format!("{base}/api/event")).send().await;
        let Ok(resp) = result else {
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        };
        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        while let Some(Ok(chunk)) = stream.next().await {
            buf.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(idx) = buf.find("\n\n") {
                let block: String = buf.drain(..idx + 2).collect();
                handle_block(&block, &events, &ctx, &mut texts, &mut tool_names);
            }
        }
        tokio::time::sleep(Duration::from_millis(800)).await;
    }
}

fn handle_block(
    block: &str,
    events: &StdSender<Ev>,
    ctx: &EguiCtx,
    texts: &mut HashMap<String, String>,
    tool_names: &mut HashMap<String, String>,
) {
    let mut data = None;
    for line in block.lines() {
        if let Some(rest) = line.strip_prefix("data:") {
            data = Some(rest.trim().to_string());
        }
    }
    let Some(data) = data else { return };
    if data.is_empty() || data == "[DONE]" {
        return;
    }
    let Ok(v) = serde_json::from_str::<Value>(&data) else {
        return;
    };
    let Some(ty) = v["type"].as_str() else { return };
    let d = &v["data"];
    let sid = d["sessionID"].as_str().unwrap_or("").to_string();
    let send = |ev: Ev| {
        let _ = events.send(ev);
        ctx.request_repaint();
    };

    match ty {
        "session.execution.started" => send(Ev::State {
            session_id: sid,
            state: WorkState::Working,
        }),
        "session.step.first-token" => send(Ev::State {
            session_id: sid,
            state: WorkState::Thinking,
        }),
        "session.tool.input.started" => {
            let call = d["id"].as_str().unwrap_or("").to_string();
            let name = d["name"].as_str().unwrap_or("tool").to_string();
            tool_names.insert(call, name.clone());
            send(Ev::Action {
                session_id: sid,
                text: name,
            });
        }
        "session.tool.called" => {
            let detail = describe_input(&d["input"]);
            if !detail.is_empty() {
                send(Ev::Action {
                    session_id: sid,
                    text: detail,
                });
            }
        }
        "session.tool.success" => send(Ev::Action {
            session_id: sid,
            text: "tool ok".into(),
        }),
        "session.tool.failed" => send(Ev::Action {
            session_id: sid,
            text: "tool failed".into(),
        }),
        "session.text.delta" => {
            if let Some(delta) = d["delta"].as_str() {
                let entry = texts.entry(sid.clone()).or_default();
                entry.push_str(delta);
                if entry.len() > 4000 {
                    entry.drain(..2000);
                }
                send(Ev::Bubble {
                    session_id: sid,
                    text: truncate(entry, 110),
                });
            }
        }
        "session.text.ended" => {
            if let Some(text) = d["text"].as_str() {
                texts.remove(&sid);
                send(Ev::FinalText {
                    session_id: sid,
                    text: text.to_string(),
                });
            }
        }
        "session.step.ended" => {
            let tokens = d["tokens"]["input"].as_u64().unwrap_or(0)
                + d["tokens"]["output"].as_u64().unwrap_or(0);
            let cost = d["cost"].as_f64().unwrap_or(0.0);
            if tokens > 0 || cost > 0.0 {
                send(Ev::Usage {
                    session_id: sid,
                    tokens,
                    cost,
                });
            }
        }
        "session.execution.succeeded" => send(Ev::Done { session_id: sid }),
        "session.execution.interrupted" => send(Ev::State {
            session_id: sid,
            state: WorkState::Idle,
        }),
        "session.execution.failed" => {
            let msg = d["error"]
                .as_str()
                .or_else(|| d["message"].as_str())
                .unwrap_or("execution failed");
            send(Ev::Error {
                session_id: Some(sid),
                message: msg.to_string(),
            });
        }
        "permission.asked" => {
            let resources = d["resources"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            send(Ev::Permission {
                session_id: sid,
                request_id: d["id"].as_str().unwrap_or("").to_string(),
                action: d["action"].as_str().unwrap_or("tool").to_string(),
                resources,
                message: d["message"].as_str().unwrap_or("").to_string(),
            });
        }
        "session.idle" => send(Ev::State {
            session_id: sid,
            state: WorkState::Idle,
        }),
        _ => {}
    }
}

fn describe_input(input: &Value) -> String {
    let mut parts = Vec::new();
    for key in ["command", "filePath", "path", "pattern", "url", "query", "description"] {
        if let Some(s) = input[key].as_str() {
            parts.push(truncate(s, 80));
        }
    }
    parts.join(" ")
}

// keep anyhow referenced so the dependency stays honest for future error mapping
#[allow(dead_code)]
fn _assert_anyhow() -> Result<()> {
    Err(anyhow!("unused"))
}
