use crate::bridge::{Attachment, Bridge, Cmd, Ev, ModelInfo};
use crate::model::{
    default_office, load_settings, save_settings, write_opencode_config, CatMood, ChatKind,
    ChatLine, Human, OfficeCat, Settings, Spot, Task, TaskStatus, WorkState,
};
use crate::scene::{self, Camera};
use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

/// An @-note is delivered once. The recipient's reply stays in the office chat
/// instead of starting another agent turn, so "done" notes cannot bounce
/// between agents forever.
const MAX_RELAY_HOPS: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selected {
    Human(usize),
    Cat(usize),
}

#[derive(Clone, Debug)]
struct QueuedPrompt {
    text: String,
    files: Vec<Attachment>,
}

#[derive(Clone, Debug)]
struct PermissionAsk {
    session_id: String,
    request_id: String,
    action: String,
    resources: Vec<String>,
    message: String,
}

pub struct MeowFice {
    humans: Vec<Human>,
    cats: Vec<OfficeCat>,
    tasks: Vec<Task>,
    chat: Vec<ChatLine>,
    settings: Settings,
    bridge: Bridge,
    rx: Receiver<Ev>,
    room: Option<PathBuf>,
    selected: Selected,
    task_input: String,
    all_input: String,
    files: Vec<Attachment>,
    order_files: Vec<Attachment>,
    prompt_focused: bool,
    paste_key_down: bool,
    show_settings: bool,
    pending: Vec<PermissionAsk>,
    models: Vec<ModelInfo>,
    camera: Camera,
    log: Vec<String>,
    queued: HashMap<String, Vec<QueuedPrompt>>,
    next_task: u64,
    status: String,
    last_time: f64,
    rng: u32,
    boot_room: Option<PathBuf>,
    boot_order: Option<String>,
}

impl MeowFice {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = mpsc::channel();
        let bridge = Bridge::spawn(tx, cc.egui_ctx.clone());
        let (humans, cats) = default_office();
        Self {
            humans,
            cats,
            tasks: Vec::new(),
            chat: vec![ChatLine {
                who: "office".into(),
                text: "Welcome to MeowFice. Give the manager an order; Dana will delegate to the humans. Cats carry notes and keep an eye on everyone.".into(),
                kind: ChatKind::System,
            }],
            settings: load_settings(),
            bridge,
            rx,
            room: None,
            selected: Selected::Human(0),
            task_input: String::new(),
            all_input: String::new(),
            files: Vec::new(),
            order_files: Vec::new(),
            prompt_focused: false,
            paste_key_down: false,
            show_settings: false,
            pending: Vec::new(),
            models: Vec::new(),
            camera: Camera::default(),
            log: Vec::new(),
            queued: HashMap::new(),
            next_task: 1,
            status: "no project".into(),
            last_time: 0.0,
            rng: 0x9E37_79B9,
            boot_room: std::env::var("MEOWFICE_ROOM")
                .ok()
                .map(PathBuf::from)
                .filter(|p| p.is_dir()),
            boot_order: std::env::var("MEOWFICE_ORDER").ok().filter(|s| !s.trim().is_empty()),
        }
    }

    fn log_line(&mut self, s: impl Into<String>) {
        let s = s.into();
        self.log.push(s.clone());
        if self.log.len() > 200 {
            self.log.remove(0);
        }
        self.chat.push(ChatLine {
            who: "office".into(),
            text: s,
            kind: ChatKind::System,
        });
    }

    fn human_for_session(&mut self, sid: &str) -> Option<&mut Human> {
        self.humans.iter_mut().find(|h| h.session_id.as_deref() == Some(sid))
    }

    /// Model the human's session will be created with, if one is pinned.
    fn staff_model(&self, id: &str) -> Option<String> {
        self.settings
            .staff_models
            .get(id)
            .filter(|s| !s.is_empty())
            .cloned()
            .or_else(|| {
                if self.settings.base_url.is_empty() {
                    None
                } else {
                    Some(format!("meowcustom/{}", self.settings.model_name))
                }
            })
    }

    /// `Some(false)` when the pinned model is known to reject image input.
    fn staff_sees_images(&self, id: &str) -> Option<bool> {
        let model = self.staff_model(id)?;
        self.models.iter().find(|m| m.id == model).map(|m| m.image)
    }

    fn human_index(&self, id: &str) -> Option<usize> {
        self.humans
            .iter()
            .position(|h| h.id == id)
            .or_else(|| self.humans.iter().position(|h| h.name.to_lowercase() == id))
    }

    fn drain(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Ev::Log(s) => self.log.push(s),
                Ev::Ready => {
                    self.status = "server ready".into();
                    // a (re)started server has no sessions yet: drop stale ids
                    for h in &mut self.humans {
                        h.session_id = None;
                        h.state = WorkState::Idle;
                    }
                    self.pending.clear();
                    self.log_line("OpenCode server ready");
                }
                Ev::Models(v) => {
                    self.models = v;
                    self.log_line(format!("loaded {} models", self.models.len()));
                }
                Ev::CustomModels(v) => {
                    self.settings.models = v;
                    save_settings(&self.settings);
                    self.log_line(format!("custom endpoint: {} models", self.settings.models.len()));
                }
                Ev::Session { cat_id, session_id } => {
                    let short = session_id.chars().take(16).collect::<String>();
                    let name = self
                        .humans
                        .iter_mut()
                        .find(|h| h.id == cat_id)
                        .map(|h| {
                            h.session_id = Some(session_id.clone());
                            h.state = WorkState::Idle;
                            h.name.clone()
                        });
                    if let Some(name) = name {
                        self.log_line(format!("{name} clocked in ({short})"));
                    }
                    if let Some(prompts) = self.queued.remove(&cat_id) {
                        for p in prompts {
                            self.bridge.send(Cmd::Prompt {
                                session_id: session_id.clone(),
                                text: p.text,
                                files: p.files,
                            });
                        }
                    }
                }
                Ev::State { session_id, state } => {
                    if let Some(h) = self.human_for_session(&session_id) {
                        h.state = state;
                        if matches!(state, WorkState::Working | WorkState::Thinking | WorkState::Tool) {
                            h.bubble = if h.action.is_empty() { "on it...".into() } else { h.action.clone() };
                        }
                    }
                }
                Ev::Action { session_id, text } => {
                    if let Some(h) = self.human_for_session(&session_id) {
                        h.action = text.clone();
                        h.bubble = text;
                        h.state = WorkState::Tool;
                    }
                }
                Ev::Bubble { session_id, text } => {
                    if let Some(h) = self.human_for_session(&session_id) {
                        h.bubble = text;
                    }
                }
                Ev::FinalText { session_id, text } => {
                    let from = self
                        .humans
                        .iter()
                        .find(|h| h.session_id.as_deref() == Some(&session_id))
                        .map(|h| h.id.clone());
                    if let Some(from) = from {
                        self.handle_text(&from, &text);
                    }
                }
                Ev::Usage { session_id, tokens, cost } => {
                    if let Some(h) = self.human_for_session(&session_id) {
                        h.tokens += tokens;
                        h.cost += cost;
                    }
                }
                Ev::Permission {
                    session_id,
                    request_id,
                    action,
                    resources,
                    message,
                } => {
                    if let Some(h) = self.human_for_session(&session_id) {
                        h.state = WorkState::Waiting;
                        h.bubble = "needs approval".into();
                        let id = h.id.clone();
                        self.cat_react(&id, "boss? approval!", CatMood::Curious, Some((5.6, 13.0)));
                    }
                    if self.settings.auto_approve {
                        self.bridge.send(Cmd::ReplyPermission {
                            session_id,
                            request_id,
                            decision: "once".into(),
                        });
                    } else {
                        self.pending.push(PermissionAsk {
                            session_id,
                            request_id,
                            action,
                            resources,
                            message,
                        });
                    }
                }
                Ev::Done { session_id } => {
                    let info = self
                        .humans
                        .iter_mut()
                        .find(|h| h.session_id.as_deref() == Some(&session_id))
                        .map(|h| {
                            h.state = WorkState::Done;
                            h.bubble = "task done".into();
                            (h.id.clone(), h.name.clone())
                        });
                    if let Some((id, name)) = info {
                        for t in &mut self.tasks {
                            if t.owner == id && t.status == TaskStatus::Doing {
                                t.status = TaskStatus::Done;
                            }
                        }
                        self.cat_react(&id, &format!("{name} finished! purr"), CatMood::Excited, Some((5.6, 13.0)));
                    }
                }
                Ev::Error { session_id, message } => {
                    if let Some(sid) = session_id {
                        // A failed agent run is not a server failure: show it on the
                        // human and in the log, but keep the top status as-is.
                        if let Some(h) = self.human_for_session(&sid) {
                            h.state = WorkState::Error;
                            h.bubble = message.chars().take(80).collect();
                        }
                    } else {
                        // Only real server-level errors change the top status.
                        self.status = "error".into();
                    }
                    self.log_line(format!("error: {message}"));
                }
            }
        }
    }

    fn handle_text(&mut self, from: &str, text: &str) {
        self.chat.push(ChatLine {
            who: from.to_string(),
            text: text.to_string(),
            kind: ChatKind::Human,
        });
        // Remember how deep this agent's current conversation is, then close
        // its relay-reply turn. Any @ lines in this text will be checked
        // against the hop limit below instead of blindly starting new turns.
        let sender_hops = self.human_index(from).map(|idx| {
            let hops = self.humans[idx].relay_hops;
            self.humans[idx].relay_hops = 0;
            hops
        });
        if let Some(idx) = self.human_index(from) {
            self.humans[idx].last_text = text.to_string();
            self.humans[idx].bubble = text.chars().take(90).collect();
        }
        let lines: Vec<&str> = text.lines().map(|l| l.trim()).collect();
        // Files the boss handed the manager ride along with every ASSIGN it makes.
        let delegated_files = if from == "manager" {
            self.order_files.clone()
        } else {
            Vec::new()
        };
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            if from == "manager" {
                if let Some((who, mut task)) = parse_assign(line) {
                    let mut j = i + 1;
                    while j < lines.len() {
                        let nxt = lines[j];
                        if nxt.is_empty()
                            || nxt.starts_with("ASSIGN")
                            || nxt.starts_with('@')
                            || nxt.starts_with("[board]")
                            || nxt.starts_with("```")
                        {
                            break;
                        }
                        task.push(' ');
                        task.push_str(nxt);
                        j += 1;
                    }
                    i = j;
                    if let Some(idx) = self.human_index(&who) {
                        if !task.trim().is_empty() {
                            let task = task.trim().to_string();
                            self.assign_to(idx, task.clone(), from, delegated_files.clone());
                            self.chat.push(ChatLine {
                                who: "office".into(),
                                text: format!("Dana assigned {who}: {}", truncate(&task, 60)),
                                kind: ChatKind::System,
                            });
                        }
                    }
                    continue;
                }
            }
            i += 1;
            if let Some(rest) = line.strip_prefix('@') {
                if let Some((who, msg)) = rest.split_once(':') {
                    let who = who.trim().to_lowercase();
                    let msg = msg.trim();
                    if msg.contains("[relay") {
                        continue;
                    }
                    if let Some(idx) = self.human_index(&who) {
                        if sender_hops.unwrap_or(0) >= MAX_RELAY_HOPS {
                            // This is a "done"/ack reply to a relayed note. Keep
                            // it visible in chat but do not prompt the sender
                            // again, or agents bounce notes back and forever.
                            continue;
                        }
                        let prompt = format!(
                            "[relay from {from}] {msg}\nNote delivered. Reply briefly in plain text (no @ lines); your reply stays in the office chat."
                        );
                        // Mark the recipient so its next @ lines are treated as
                        // relay replies and stop the chain at one hop.
                        self.humans[idx].relay_hops = sender_hops.unwrap_or(0) + 1;
                        self.send_to(idx, prompt, Vec::new());
                        self.chat.push(ChatLine {
                            who: "office".into(),
                            text: format!("{from} -> {who}: {}", truncate(msg, 60)),
                            kind: ChatKind::System,
                        });
                    }
                }
            } else if let Some(board) = line.strip_prefix("[board]") {
                self.chat.push(ChatLine {
                    who: "board".into(),
                    text: board.trim().to_string(),
                    kind: ChatKind::System,
                });
            }
        }
        if from == "manager" {
            self.order_files.clear();
        }
        self.cat_react(from, "note delivered", CatMood::Curious, None);
    }

    fn cat_react(&mut self, human_id: &str, text: &str, mood: CatMood, target: Option<(f32, f32)>) {
        if let Some(cat) = self.cats.iter_mut().find(|c| c.human_id == human_id) {
            cat.bubble = text.to_string();
            cat.mood = mood;
            if let Some(t) = target {
                cat.target = t;
            }
            cat.wander_cd = 7.0;
        }
    }

    fn ensure_session(&mut self, idx: usize) {
        if self.humans[idx].session_id.is_some() {
            return;
        }
        if self.room.is_none() {
            self.log_line("open a project folder first");
            return;
        }
        let model = self
            .settings
            .staff_models
            .get(&self.humans[idx].id)
            .and_then(|s| split_model(s))
            .or_else(|| {
                if self.settings.base_url.is_empty() {
                    None
                } else {
                    split_model(&format!("meowcustom/{}", self.settings.model_name))
                }
            });
        self.bridge.send(Cmd::NewSession {
            cat_id: self.humans[idx].id.clone(),
            agent: self.humans[idx].agent.clone(),
            model,
        });
    }

    fn send_to(&mut self, idx: usize, text: String, files: Vec<Attachment>) {
        let Some(sid) = self.humans[idx].session_id.clone() else {
            let id = self.humans[idx].id.clone();
            self.queued
                .entry(id)
                .or_default()
                .push(QueuedPrompt { text, files });
            self.ensure_session(idx);
            self.log_line(format!("{} starting shift, task queued", self.humans[idx].name));
            return;
        };
        self.bridge.send(Cmd::Prompt {
            session_id: sid,
            text,
            files,
        });
    }

    fn assign_to(&mut self, idx: usize, title: String, from: &str, files: Vec<Attachment>) {
        // Real work starts a new conversation, so any pending relay-reply mark
        // must not suppress this agent's later @ messages.
        self.humans[idx].relay_hops = 0;
        let is_manager = self.humans[idx].is_manager;
        if is_manager {
            self.order_files = files.clone();
        }
        let h = &self.humans[idx];
        let room = self.room.clone().unwrap_or_default();
        let mut prompt = format!(
            "{}\nProject folder: {}\nTask from {}: {}\nDo the work. Report changed files and the result.",
            h.persona,
            room.display(),
            from,
            title
        );
        if !files.is_empty() {
            prompt.push_str("\nAttached files:\n");
            for f in &files {
                prompt.push_str(&format!("- {}\n", f.path.display()));
            }
            if is_manager {
                prompt.push_str("Your ASSIGN workers receive these files too. Include the paths when a worker needs them.");
            }
        }
        self.tasks.push(Task {
            id: self.next_task,
            title: title.clone(),
            owner: h.id.clone(),
            status: TaskStatus::Doing,
        });
        self.next_task += 1;
        self.chat.push(ChatLine {
            who: "you".into(),
            text: format!("-> {}: {}", h.name, title),
            kind: ChatKind::User,
        });
        self.send_to(idx, prompt, files);
    }

    fn attach_path(&mut self, path: PathBuf) {
        if !path.is_file() {
            return;
        }
        let supported = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| ATTACH_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
            .unwrap_or(false);
        if !supported {
            self.log_line(format!("cannot attach {}: unsupported file type", path.file_name().unwrap_or_default().to_string_lossy()));
            return;
        }
        if self.files.iter().any(|f| f.path == path) {
            return;
        }
        let is_image = is_image_path(&path);
        self.add_attachment(Attachment::new(path), is_image);
    }

    fn add_attachment(&mut self, att: Attachment, is_image: bool) {
        if is_image {
            self.warn_blind_model();
        }
        self.log_line(format!("attached {}", att.name));
        self.files.push(att);
    }

    /// Tell the boss when the selected human cannot actually see images.
    fn warn_blind_model(&mut self) {
        let Selected::Human(idx) = self.selected else {
            return;
        };
        let (id, name) = (self.humans[idx].id.clone(), self.humans[idx].name.clone());
        if self.staff_sees_images(&id) == Some(false) {
            let model = self.staff_model(&id).unwrap_or_default();
            self.log_line(format!(
                "warning: {name}'s model {model} is text-only, so it cannot see images. Pick a vision model in Settings."
            ));
        }
    }

    fn pick_attachments(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title("Attach files to the next order")
            .add_filter("chat attachments", ATTACH_EXTENSIONS)
            .pick_files();
        for path in picked.unwrap_or_default() {
            self.attach_path(path);
        }
    }

    /// Take an image (screenshot) or file list from the clipboard.
    /// Returns true when something was attached, so the paste can be swallowed.
    fn paste_clipboard(&mut self) -> bool {
        let mut clipboard = match arboard::Clipboard::new() {
            Ok(c) => c,
            Err(_) => return false,
        };
        // Plain text pastes stay plain text; only hijack an image-only clipboard.
        if clipboard.get().text().map(|t| !t.trim().is_empty()).unwrap_or(false) {
            return false;
        }
        if let Ok(img) = clipboard.get().image() {
            if let Some(att) = save_clipboard_png(&img) {
                self.add_attachment(att, true);
                return true;
            }
        }
        if let Ok(paths) = clipboard.get().file_list() {
            let before = self.files.len();
            for path in paths {
                self.attach_path(path);
            }
            return self.files.len() > before;
        }
        false
    }

    fn take_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect()
        });
        for path in dropped {
            self.attach_path(path);
        }
    }

    fn files_ui(&mut self, ui: &mut egui::Ui) {
        if self.files.is_empty() {
            return;
        }
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("attached:").weak().small());
            for (i, f) in self.files.iter().enumerate() {
                let label = format!("{}  x", truncate(&f.name, 28));
                if ui
                    .add(egui::Button::new(egui::RichText::new(label).small()).small())
                    .on_hover_text(f.path.display().to_string())
                    .clicked()
                {
                    remove = Some(i);
                }
            }
        });
        if let Some(i) = remove {
            self.files.remove(i);
        }
    }

    fn open_folder(&mut self) {
        let Some(path) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        self.set_room(path);
    }

    fn set_room(&mut self, path: PathBuf) {
        self.room = Some(path.clone());
        self.status = "starting server".into();
        for h in &mut self.humans {
            h.session_id = None;
            h.state = WorkState::Idle;
            h.bubble.clear();
            h.tokens = 0;
            h.cost = 0.0;
            h.pos = (h.desk.0 + 1.42, h.desk.1 + 1.18);
            h.target = h.pos;
            h.path.clear();
            h.spot = Spot::Desk;
            h.seated = false;
            h.petting = 0.0;
        }
        self.tasks.clear();
        let cfg = write_opencode_config(&self.settings);
        self.bridge.send(Cmd::Start { dir: path.clone(), config: cfg });
        self.bridge.send(Cmd::FetchModels);
        self.log_line(format!("project room: {}", path.display()));
    }

    fn restart_server(&mut self) {
        save_settings(&self.settings);
        if let Some(path) = self.room.clone() {
            let cfg = write_opencode_config(&self.settings);
            self.bridge.send(Cmd::Start { dir: path, config: cfg });
            self.bridge.send(Cmd::FetchModels);
            self.log_line("server restart requested");
        }
    }

    fn reply_permission(&mut self, index: usize, decision: &str) {
        if let Some(p) = self.pending.get(index).cloned() {
            self.bridge.send(Cmd::ReplyPermission {
                session_id: p.session_id,
                request_id: p.request_id,
                decision: decision.into(),
            });
            self.pending.remove(index);
        }
    }

    fn update_humans(&mut self, dt: f32) {
        let mut rng = self.rng;
        for h in &mut self.humans {
            if h.bubble != h.last_bubble {
                h.last_bubble = h.bubble.clone();
                h.bubble_ttl = 5.0;
            } else if h.bubble_ttl > 0.0 {
                h.bubble_ttl -= dt;
                if h.bubble_ttl <= 0.0 {
                    h.bubble.clear();
                    h.last_bubble.clear();
                }
            }
            let busy = matches!(
                h.state,
                WorkState::Working | WorkState::Thinking | WorkState::Tool | WorkState::Waiting
            );
            if h.petting > 0.0 {
                h.petting = (h.petting - dt).max(0.0);
            }
            h.play_cd = (h.play_cd - dt).max(0.0);

            if busy {
                h.wander_cd = 2.2;
                if h.spot != Spot::Desk {
                    h.spot = Spot::Desk;
                    h.path.clear();
                }
                let seat = (h.desk.0 + 1.42, h.desk.1 + 1.18);
                if dist(h.pos, seat) < 0.1 {
                    h.pos = seat;
                    h.target = seat;
                    h.path.clear();
                    h.seated = true;
                } else {
                    h.seated = false;
                    if h.path.is_empty() {
                        h.path = walk_path(h.pos, seat);
                        h.target = seat;
                    }
                    advance(&mut h.pos, &mut h.path, 1.35, dt);
                }
                continue;
            }

            h.seated = false;
            let arrived = h.path.is_empty() && dist(h.pos, h.target) < 0.06;
            if arrived {
                h.wander_cd -= dt;
                if h.wander_cd <= 0.0 {
                    let spots = [
                        Spot::Pantry,
                        Spot::Gym,
                        Spot::CatRoom,
                        Spot::Lounge,
                        Spot::Window,
                        Spot::Whiteboard,
                        Spot::Printer,
                        Spot::Reception,
                    ];
                    rng = lcg(rng);
                    let mut pick = spots[(rnd(rng) * spots.len() as f32) as usize % spots.len()];
                    if pick == h.spot {
                        let i = spots.iter().position(|s| *s == pick).unwrap_or(0);
                        pick = spots[(i + 3) % spots.len()];
                    }
                    h.spot = pick;
                    let dest = pick.pos();
                    h.target = dest;
                    h.path = walk_path(h.pos, dest);
                    rng = lcg(rng);
                    h.wander_cd = 4.5 + rnd(rng) * 7.0;
                    ambient_bubble(h, pick);
                }
            } else {
                if h.path.is_empty() {
                    h.path = walk_path(h.pos, h.target);
                }
                advance(&mut h.pos, &mut h.path, 1.12, dt);
            }
        }
        self.rng = rng;

        let mut plays: Vec<(usize, usize)> = Vec::new();
        for hi in 0..self.humans.len() {
            let h = &self.humans[hi];
            if h.seated || !h.path.is_empty() || h.petting > 0.0 || h.play_cd > 0.0 {
                continue;
            }
            if !matches!(h.state, WorkState::Idle | WorkState::Done) {
                continue;
            }
            if let Some(ci) = self.cats.iter().position(|c| c.human_id == h.id) {
                if dist(self.cats[ci].pos, h.pos) < 1.7 {
                    plays.push((hi, ci));
                }
            }
        }
        for (hi, ci) in plays {
            self.humans[hi].petting = 2.6;
            self.humans[hi].play_cd = 20.0;
            self.humans[hi].bubble = "good kitty".into();
            self.cats[ci].mood = CatMood::Happy;
            self.cats[ci].bubble = "purr~".into();
            self.cats[ci].target = (self.humans[hi].pos.0 + 0.38, self.humans[hi].pos.1 + 0.18);
            self.cats[ci].wander_cd = 6.0;
        }
    }

    fn update_cats(&mut self, dt: f32) {
        let mut rng = self.rng;
        let owners: Vec<(String, (f32, f32))> = self
            .humans
            .iter()
            .map(|h| (h.id.clone(), h.pos))
            .collect();
        for cat in &mut self.cats {
            if cat.bubble != cat.last_bubble {
                cat.last_bubble = cat.bubble.clone();
                cat.bubble_ttl = 4.0;
            } else if cat.bubble_ttl > 0.0 {
                cat.bubble_ttl -= dt;
                if cat.bubble_ttl <= 0.0 {
                    cat.bubble.clear();
                    cat.last_bubble.clear();
                }
            }
            cat.talk_cd = (cat.talk_cd - dt).max(0.0);
            let dx = cat.target.0 - cat.pos.0;
            let dy = cat.target.1 - cat.pos.1;
            let d = (dx * dx + dy * dy).sqrt();
            if d > 0.05 {
                let step = (dt * 0.52).min(d);
                cat.pos.0 += dx / d * step;
                cat.pos.1 += dy / d * step;
            } else {
                cat.pos = cat.target;
                if cat.mood == CatMood::Excited {
                    cat.mood = CatMood::Calm;
                }
                cat.wander_cd -= dt;
                if cat.wander_cd <= 0.0 {
                    rng = lcg(rng);
                    let roll = rnd(rng);
                    let owner = owners
                        .iter()
                        .find(|(id, _)| *id == cat.human_id)
                        .map(|(_, p)| *p)
                        .unwrap_or(cat.home);
                    cat.target = if roll < 0.28 {
                        (owner.0 + (rnd(rng) - 0.5) * 1.1, owner.1 + 0.35 + rnd(rng) * 0.5)
                    } else if roll < 0.5 {
                        [(0.9, 1.4), (1.75, 0.96), (1.25, 1.92)][(rnd(rng) * 3.0) as usize % 3]
                    } else if roll < 0.62 {
                        (1.9, 13.95)
                    } else if roll < 0.72 {
                        (6.15, 15.15)
                    } else if roll < 0.83 {
                        (12.4, 14.25)
                    } else if roll < 0.92 {
                        (8.1, 1.0)
                    } else {
                        (7.0 + (rnd(rng) - 0.5) * 3.0, 9.2 + (rnd(rng) - 0.5) * 0.6)
                    };
                    cat.wander_cd = 4.0 + rnd(rng) * 7.5;
                    if cat.target.1 < 2.4 && cat.target.0 < 2.4 {
                        cat.bubble = "cat room".into();
                        cat.mood = CatMood::Calm;
                    }
                }
            }
        }
        self.rng = rng;

        for i in 0..self.cats.len() {
            for j in (i + 1)..self.cats.len() {
                if self.cats[i].talk_cd > 0.0 || self.cats[j].talk_cd > 0.0 {
                    continue;
                }
                if dist(self.cats[i].pos, self.cats[j].pos) < 0.85 {
                    self.cats[i].bubble = "mrrp?".into();
                    self.cats[j].bubble = "prrt!".into();
                    self.cats[i].mood = CatMood::Curious;
                    self.cats[j].mood = CatMood::Happy;
                    self.cats[i].talk_cd = 26.0;
                    self.cats[j].talk_cd = 26.0;
                }
            }
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading(egui::RichText::new("MEOWFICE").color(egui::Color32::from_rgb(255, 214, 128)).monospace());
                ui.separator();
                let room = self.room.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "no project folder".into());
                ui.label(egui::RichText::new(room).weak());
                ui.separator();
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Settings").clicked() {
                        self.show_settings = true;
                        self.bridge.send(Cmd::FetchModels);
                    }
                    if ui.button("Stop all").clicked() {
                        for h in &self.humans {
                            if let Some(sid) = &h.session_id {
                                self.bridge.send(Cmd::Interrupt { session_id: sid.clone() });
                            }
                        }
                        self.log_line("interrupt sent to everyone");
                    }
                    if ui.button("Open project folder").clicked() {
                        self.open_folder();
                    }
                });
            });
        });
    }

    fn staff_row(&mut self, ui: &mut egui::Ui, idx: usize) {
        let h = &self.humans[idx];
        let color = egui::Color32::from_rgb(h.color[0], h.color[1], h.color[2]);
        let selected = matches!(self.selected, Selected::Human(i) if i == idx);
        let place = if h.seated { String::new() } else { format!("  ·  {}", h.spot.label()) };
        let label = format!("{}\n{}  ·  {}{}", h.name, h.role, h.state.label(), place);
        let mut text = egui::RichText::new(label).color(color);
        if selected {
            text = text.strong();
        }
        if ui.selectable_label(selected, text).clicked() {
            self.selected = Selected::Human(idx);
        }
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("{} tok", h.tokens)).weak().small());
            ui.label(egui::RichText::new(format!("${:.3}", h.cost)).weak().small());
            if h.session_id.is_none() {
                ui.label(egui::RichText::new("offline").color(egui::Color32::from_rgb(255, 170, 110)).small());
            }
        });
    }

    fn left_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("staff")
            .default_width(236.0)
            .min_width(190.0)
            .resizable(true)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.heading("Manager");
                    if self.humans[0].is_manager {
                        self.staff_row(ui, 0);
                    }
                    ui.separator();
                    ui.heading("Human staff");
                    for i in 1..self.humans.len() {
                        self.staff_row(ui, i);
                        ui.separator();
                    }
                    ui.heading("Office cats");
                    for i in 0..self.cats.len() {
                        let cat = &self.cats[i];
                        let selected = matches!(self.selected, Selected::Cat(c) if c == i);
                        let color = egui::Color32::from_rgb(cat.color[0], cat.color[1], cat.color[2]);
                        if ui.selectable_label(selected, egui::RichText::new(format!("{}  ({})", cat.name, format!("{:?}", cat.mood))).color(color)).clicked() {
                            self.selected = Selected::Cat(i);
                        }
                    }
                });

                ui.separator();
                ui.label(egui::RichText::new("All hands (direct)").strong());
                let all_resp = ui.add(
                    egui::TextEdit::multiline(&mut self.all_input)
                        .desired_rows(2)
                        .hint_text("send the same job to every human..."),
                );
                self.prompt_focused |= all_resp.has_focus();
                self.files_ui(ui);
                ui.horizontal(|ui| {
                    let ready = !self.all_input.trim().is_empty() || !self.files.is_empty();
                    if ui.button("Send to all humans").clicked() && ready {
                        let job = take_job(&mut self.all_input);
                        let files = std::mem::take(&mut self.files);
                        if files.iter().any(|f| is_image_path(&f.path)) {
                            let blind: Vec<String> = (1..self.humans.len())
                                .filter(|i| self.staff_sees_images(&self.humans[*i].id) == Some(false))
                                .map(|i| self.humans[i].name.clone())
                                .collect();
                            if !blind.is_empty() {
                                self.log_line(format!(
                                    "warning: {} cannot see images (text-only model)",
                                    blind.join(", ")
                                ));
                            }
                        }
                        for i in 1..self.humans.len() {
                            self.ensure_session(i);
                            self.assign_to(i, job.clone(), "boss", files.clone());
                        }
                        self.log_line(format!("all hands: {job}"));
                    }
                    if ui.button("Attach").clicked() {
                        self.pick_attachments();
                    }
                    if ui
                        .button("Paste")
                        .on_hover_text("paste a clipboard image or copied files (Cmd+V also works)")
                        .clicked()
                        && !self.paste_clipboard()
                    {
                        self.log_line("clipboard has no image or files");
                    }
                });
                ui.label(egui::RichText::new("Cmd+V pastes a screenshot, drop files on the window").weak().small());
            });
    }

    fn right_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("desk")
            .default_width(348.0)
            .min_width(260.0)
            .resizable(true)
            .show(ctx, |ui| {
                match self.selected {
                    Selected::Human(idx) => self.human_panel(ui, idx),
                    Selected::Cat(idx) => self.cat_panel(ui, idx),
                }
            });
    }

    fn human_panel(&mut self, ui: &mut egui::Ui, idx: usize) {
        let h = &self.humans[idx];
        ui.heading(format!("{} - {}", h.name, h.role));
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(h.state.label()).color(state_color(h.state)));
            ui.label(egui::RichText::new(format!("{} tokens  ${:.3}", h.tokens, h.cost)).weak().small());
        });
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("chat")
            .stick_to_bottom(true)
            .max_height(ui.available_height() * 0.5)
            .show(ui, |ui| {
                for line in &self.chat {
                    let (who, color) = match line.kind {
                        ChatKind::User => ("you", egui::Color32::from_rgb(150, 210, 255)),
                        ChatKind::Human => (line.who.as_str(), egui::Color32::from_rgb(230, 220, 190)),
                        ChatKind::Cat => (line.who.as_str(), egui::Color32::from_rgb(255, 208, 148)),
                        ChatKind::System => ("office", egui::Color32::from_rgb(140, 150, 170)),
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(format!("{who}:")).color(color).strong());
                        ui.label(&line.text);
                    });
                }
            });

        ui.separator();
        let is_manager = self.humans[idx].is_manager;
        ui.label(
            egui::RichText::new(if is_manager {
                "Give the manager an order".to_string()
            } else {
                format!("Give {} a task", self.humans[idx].name)
            })
            .strong(),
        );
        let task_resp = ui.add(
            egui::TextEdit::multiline(&mut self.task_input)
                .desired_rows(3)
                .hint_text(if is_manager { "describe the job; manager will delegate..." } else { "what should this human do?" }),
        );
        self.prompt_focused |= task_resp.has_focus();
        self.files_ui(ui);
        ui.horizontal(|ui| {
            let ready = !self.task_input.trim().is_empty() || !self.files.is_empty();
            if ui.button(if is_manager { "Send order" } else { "Assign task" }).clicked() && ready {
                let job = take_job(&mut self.task_input);
                let files = std::mem::take(&mut self.files);
                self.assign_to(idx, job, "boss", files);
            }
            if ui.button("Attach").clicked() {
                self.pick_attachments();
            }
            if ui
                .button("Paste")
                .on_hover_text("paste a clipboard image or copied files (Cmd+V also works)")
                .clicked()
                && !self.paste_clipboard()
            {
                self.log_line("clipboard has no image or files");
            }
            if ui.button("New session").clicked() {
                self.ensure_session(idx);
            }
            if ui.button("Interrupt").clicked() {
                if let Some(sid) = self.humans[idx].session_id.clone() {
                    self.bridge.send(Cmd::Interrupt { session_id: sid });
                }
            }
        });
        ui.label(egui::RichText::new("Cmd+V pastes a screenshot, drop files on the window").weak().small());
        if is_manager {
            ui.label(egui::RichText::new("Manager delegates with ASSIGN: worker: task lines.").weak().small());
        }
    }

    fn cat_panel(&mut self, ui: &mut egui::Ui, idx: usize) {
        let cat = &mut self.cats[idx];
        let human = self.humans.iter().find(|h| h.id == cat.human_id);
        ui.heading(format!("{} the cat", cat.name));
        ui.label(format!("Mood: {:?}", cat.mood));
        ui.label(format!("Workspace: {}", human.map(|h| h.name.as_str()).unwrap_or("roaming")));
        if let Some(h) = human {
            ui.label(egui::RichText::new(format!("{} is {}", h.name, h.state.label())).weak());
        }
        ui.separator();
        ui.label(egui::RichText::new("Says:").strong());
        ui.label(if cat.bubble.is_empty() { "*purr*" } else { &cat.bubble });
        ui.separator();
        if ui.button("Pet the cat").clicked() {
            cat.bubble = "purr~ purr~".into();
            cat.mood = CatMood::Happy;
            self.chat.push(ChatLine {
                who: cat.name.clone(),
                text: "purr~ purr~".into(),
                kind: ChatKind::Cat,
            });
        }
        if ui.button("Call cat to manager").clicked() {
            cat.target = (5.6, 13.0);
            cat.bubble = "coming!".into();
            cat.mood = CatMood::Curious;
            cat.wander_cd = 7.0;
        }
        if ui.button("Play with owner").clicked() {
            let owner = self.humans.iter().find(|h| h.id == cat.human_id).map(|h| h.pos);
            if let Some(p) = owner {
                cat.target = (p.0 + 0.45, p.1 + 0.3);
                cat.bubble = "play time!".into();
                cat.mood = CatMood::Excited;
                cat.wander_cd = 7.0;
                self.chat.push(ChatLine {
                    who: cat.name.clone(),
                    text: "play time!".into(),
                    kind: ChatKind::Cat,
                });
            }
        }
        if ui.button("Go to cat room").clicked() {
            cat.target = (1.35, 1.65);
            cat.bubble = "cat room!".into();
            cat.mood = CatMood::Happy;
            cat.wander_cd = 9.0;
        }
        if ui.button("Send cat home").clicked() {
            cat.target = cat.home;
            cat.bubble.clear();
            cat.mood = CatMood::Calm;
        }
        ui.label(egui::RichText::new("Cats walk notes to the manager when a human finishes a task.").weak().small());
    }

    fn board_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("board")
            .default_height(158.0)
            .min_height(110.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Task board");
                    ui.label(egui::RichText::new("manager assignments and direct jobs").weak());
                });
                ui.separator();
                let columns = [
                    ("Todo", TaskStatus::Todo),
                    ("Doing", TaskStatus::Doing),
                    ("Done", TaskStatus::Done),
                ];
                ui.columns(3, |uis| {
                    for (col, (name, status)) in columns.iter().enumerate() {
                        uis[col].vertical(|ui| {
                            ui.label(egui::RichText::new(*name).strong());
                            egui::ScrollArea::vertical().id_salt(format!("board-{name}")).show(ui, |ui| {
                                for t in self.tasks.iter().filter(|t| t.status == *status) {
                                    ui.label(format!("#{} {} ({})", t.id, truncate(&t.title, 44), t.owner));
                                }
                            });
                        });
                    }
                });
            });
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = self.show_settings;
        egui::Window::new("MeowFice Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(egui::vec2(580.0, 660.0))
            .show(ctx, |ui| {
                ui.heading("Custom OpenAI-compatible endpoint");
                ui.label("Written to an OpenCode config, loaded by the server on restart.");
                ui.horizontal(|ui| {
                    ui.label("Base URL");
                    ui.add(egui::TextEdit::singleline(&mut self.settings.base_url).hint_text("https://api.example.com/v1").desired_width(340.0));
                });
                ui.horizontal(|ui| {
                    ui.label("API key ");
                    ui.add(egui::TextEdit::singleline(&mut self.settings.api_key).password(true).desired_width(340.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Model   ");
                    if self.settings.models.is_empty() {
                        ui.add(egui::TextEdit::singleline(&mut self.settings.model_name).desired_width(210.0));
                    } else {
                        egui::ComboBox::from_id_salt("custom-model")
                            .selected_text(&self.settings.model_name)
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                for m in &self.settings.models {
                                    ui.selectable_value(&mut self.settings.model_name, m.clone(), m);
                                }
                            });
                    }
                    if ui.button("Fetch models").clicked() {
                        self.bridge.send(Cmd::FetchCustomModels {
                            url: self.settings.base_url.clone(),
                            key: self.settings.api_key.clone(),
                        });
                    }
                });

                ui.separator();
                ui.heading("Staff models");
                ui.label("Leave on Default to use the project's OpenCode model.");
                ui.label(egui::RichText::new("Images need a model with image input; text-only models cannot see them.").weak().small());
                let staff: Vec<(String, String)> = self
                    .humans
                    .iter()
                    .map(|h| (h.id.clone(), h.name.clone()))
                    .collect();
                let models = self.models.clone();
                for (id, name) in staff {
                    let current = self.settings.staff_models.get(&id).cloned().unwrap_or_default();
                    let label = if current.is_empty() { "Default".to_string() } else { current };
                    ui.horizontal(|ui| {
                        ui.label(format!("{name}:"));
                        egui::ComboBox::from_id_salt(format!("model-{id}"))
                            .selected_text(label)
                            .width(280.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    self.settings.staff_models.entry(id.clone()).or_default(),
                                    String::new(),
                                    "Default",
                                );
                                for m in &models {
                                    let label = if m.image {
                                        m.id.clone()
                                    } else {
                                        format!("{} (text only)", m.id)
                                    };
                                    ui.selectable_value(
                                        self.settings.staff_models.entry(id.clone()).or_default(),
                                        m.id.clone(),
                                        label,
                                    );
                                }
                            });
                    });
                }

                ui.separator();
                ui.checkbox(&mut self.settings.auto_approve, "Auto-approve permission requests");
                ui.label(egui::RichText::new("Writers: Kai, Rin, Lena. Dana, Ivy, Theo are read-only.").weak().small());

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save_settings(&self.settings);
                        self.log_line("settings saved");
                    }
                    if ui.button("Save and restart server").clicked() {
                        self.restart_server();
                    }
                });
                ui.separator();
                ui.label(egui::RichText::new("Event log").strong());
                egui::ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                    for l in self.log.iter().rev().take(30) {
                        ui.label(egui::RichText::new(l).weak().small());
                    }
                });
            });
        self.show_settings = open && self.show_settings;
    }

    fn permission_window(&mut self, ctx: &egui::Context) {
        let Some(req) = self.pending.first().cloned() else {
            return;
        };
        egui::Window::new("A human needs approval")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                let who = self
                    .humans
                    .iter()
                    .find(|h| h.session_id.as_deref() == Some(&req.session_id))
                    .map(|h| h.name.clone())
                    .unwrap_or_else(|| "a human".into());
                ui.label(egui::RichText::new(format!("{who} wants to {}", req.action)).strong());
                if !req.message.is_empty() {
                    ui.label(&req.message);
                }
                for r in &req.resources {
                    ui.label(egui::RichText::new(format!("  {r}")).monospace().small());
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Approve once").clicked() {
                        self.reply_permission(0, "once");
                    }
                    if ui.button("Always").clicked() {
                        self.reply_permission(0, "always");
                    }
                    if ui.button("Reject").clicked() {
                        self.reply_permission(0, "reject");
                    }
                });
            });
    }
}

impl eframe::App for MeowFice {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.take_dropped_files(ctx);
        // egui-winit swallows ctrl+v before it becomes a key event, so poll the
        // real keyboard state and fire on the rising edge instead.
        let v_down = ctrl_v_down();
        let window_focused = ctx.input(|i| i.focused);
        let paste_pressed = (window_focused && v_down && !self.paste_key_down)
            || ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::V));
        self.paste_key_down = v_down;
        let prompt_had_focus = self.prompt_focused;
        self.prompt_focused = false;
        if paste_pressed && prompt_had_focus && self.paste_clipboard() {
            // drop any stray text-paste event so a screenshot does not also insert text
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Paste(_))));
        }
        if let Some(path) = self.boot_room.take() {
            self.set_room(path);
            if let Some(order) = self.boot_order.take() {
                let prompt = format!("{}\nOrder from boss: {}", self.humans[0].persona, order);
                self.humans[0].relay_hops = 0;
                self.send_to(0, prompt, Vec::new());
            }
        }
        self.drain();
        let time = ctx.input(|i| i.time);
        let dt = (time - self.last_time).clamp(0.0, 0.1) as f32;
        self.last_time = time;
        self.update_humans(dt);
        self.update_cats(dt);

        self.top_bar(ctx);
        self.left_panel(ctx);
        self.right_panel(ctx);
        self.board_panel(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            scene::draw(ui, &self.humans, &self.cats, &mut self.camera, time);
        });
        self.settings_window(ctx);
        self.permission_window(ctx);
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
}

const ATTACH_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "pdf", "txt", "md", "log", "json", "csv", "rs", "ts",
    "tsx", "js", "py", "toml", "yaml", "yml",
];

/// True while ctrl+v is physically held. egui never reports this combination
/// because egui-winit turns it into a clipboard read and returns early.
#[cfg(windows)]
fn ctrl_v_down() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(v_key: i32) -> i16;
    }
    const VK_CONTROL: i32 = 0x11;
    const VK_V: i32 = 0x56;
    unsafe {
        let ctrl = GetAsyncKeyState(VK_CONTROL) as u16 & 0x8000 != 0;
        let v = GetAsyncKeyState(VK_V) as u16 & 0x8000 != 0;
        ctrl && v
    }
}

#[cfg(not(windows))]
fn ctrl_v_down() -> bool {
    false
}

fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"))
        .unwrap_or(false)
}

fn take_job(input: &mut String) -> String {
    let job = input.trim();
    let job = if job.is_empty() {
        "See the attached files.".to_string()
    } else {
        job.to_string()
    };
    input.clear();
    job
}

fn save_clipboard_png(img: &arboard::ImageData<'_>) -> Option<Attachment> {
    let rgba = image::RgbaImage::from_raw(
        img.width as u32,
        img.height as u32,
        img.bytes.to_vec(),
    )?;
    let dir = std::env::temp_dir().join("meowfice-pastes");
    std::fs::create_dir_all(&dir).ok()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = dir.join(format!("paste-{stamp}.png"));
    let mut file = std::fs::File::create(&path).ok()?;
    image::DynamicImage::ImageRgba8(rgba)
        .write_to(&mut file, image::ImageFormat::Png)
        .ok()?;
    Some(Attachment::new(path))
}

fn parse_assign(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("ASSIGN")?.trim();
    let rest = rest.trim_start_matches(':').trim();
    let (who, task) = if let Some(pos) = rest.find("->") {
        (&rest[..pos], &rest[pos + 2..])
    } else {
        rest.split_once(':')?
    };
    let who = who
        .trim()
        .trim_matches(|c: char| c == '*' || c == '`' || c == '"')
        .to_lowercase();
    let task = task.trim().trim_start_matches(':').trim();
    if who.is_empty() || task.is_empty() {
        return None;
    }
    Some((who, task.to_string()))
}

fn lcg(s: u32) -> u32 {
    s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223)
}

fn rnd(s: u32) -> f32 {
    ((s >> 8) & 0x00FF_FFFF) as f32 / 16_777_216.0
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    (dx * dx + dy * dy).sqrt()
}

fn lane_for(x: f32) -> f32 {
    [1.6f32, 5.6, 9.6, 13.6, 17.6]
        .into_iter()
        .min_by(|a, b| (x - *a).abs().partial_cmp(&(x - *b).abs()).unwrap_or(std::cmp::Ordering::Equal))
        .unwrap_or(5.6)
}

fn low_lane(x: f32) -> f32 {
    if x < 6.5 {
        2.6
    } else {
        11.6
    }
}

fn walk_path(from: (f32, f32), to: (f32, f32)) -> Vec<(f32, f32)> {
    let f_lane = lane_for(from.0);
    let t_lane = lane_for(to.0);
    let mut p: Vec<(f32, f32)> = Vec::new();
    let mut add = |q: (f32, f32)| {
        if dist(from, q) < 0.12 {
            return;
        }
        if let Some(last) = p.last() {
            if dist(*last, q) < 0.12 {
                return;
            }
        }
        p.push(q);
    };
    let from_dev = from.1 <= 9.2;
    let to_dev = to.1 <= 9.2;
    let from_lower = from.1 > 11.6;
    let to_lower = to.1 > 11.6;

    if from_dev && to_dev {
        add((t_lane, from.1));
        if to.1 < 2.2 {
            add((t_lane, 1.6));
        } else {
            add((t_lane, to.1));
        }
        add(to);
        return p;
    }

    if from_lower {
        add((low_lane(from.0), from.1));
        add((low_lane(from.0), 9.0));
    } else {
        add((f_lane, from.1));
        add((f_lane, 9.0));
    }

    if to_lower {
        add((low_lane(to.0), 9.0));
        add((low_lane(to.0), to.1));
    } else if to.1 > 9.2 {
        add((to.0, 9.0));
        add((to.0, to.1));
    } else {
        add((t_lane, 9.0));
        if to.1 < 2.2 {
            add((t_lane, 1.6));
        } else {
            add((t_lane, to.1));
        }
    }
    add(to);
    p
}

fn advance(pos: &mut (f32, f32), path: &mut Vec<(f32, f32)>, speed: f32, dt: f32) {
    let mut remaining = speed * dt;
    while remaining > 0.0 {
        let Some(&next) = path.first() else {
            break;
        };
        let dx = next.0 - pos.0;
        let dy = next.1 - pos.1;
        let d = (dx * dx + dy * dy).sqrt();
        if d < 0.02 {
            path.remove(0);
            continue;
        }
        let step = remaining.min(d);
        pos.0 += dx / d * step;
        pos.1 += dy / d * step;
        remaining -= step;
        if step + 0.001 >= d {
            path.remove(0);
        }
    }
}

fn ambient_bubble(h: &mut Human, spot: Spot) {
    let line = match spot {
        Spot::Pantry => "coffee break",
        Spot::Gym => "stretch break",
        Spot::CatRoom => "cat room time",
        Spot::Lounge => "taking five",
        Spot::Window => "nice view",
        Spot::Whiteboard => "thinking...",
        Spot::Printer => "printing docs",
        Spot::Reception => "front desk",
        Spot::Desk => "",
    };
    if !line.is_empty() && (h.bubble.is_empty() || h.bubble == "task done") {
        h.bubble = line.into();
    }
}

fn split_model(s: &str) -> Option<(String, String)> {    let (p, i) = s.split_once('/')?;
    if p.is_empty() || i.is_empty() {
        None
    } else {
        Some((p.to_string(), i.to_string()))
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>()
    }
}

fn state_color(state: WorkState) -> egui::Color32 {
    match state {
        WorkState::Idle => egui::Color32::from_rgb(140, 148, 170),
        WorkState::Working | WorkState::Thinking | WorkState::Tool => egui::Color32::from_rgb(120, 220, 160),
        WorkState::Waiting => egui::Color32::from_rgb(255, 206, 96),
        WorkState::Done => egui::Color32::from_rgb(140, 220, 255),
        WorkState::Error => egui::Color32::from_rgb(255, 110, 110),
        WorkState::Napping => egui::Color32::from_rgb(160, 150, 210),
    }
}
