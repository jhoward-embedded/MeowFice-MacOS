use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkState {
    Idle,
    Working,
    Thinking,
    Tool,
    Waiting,
    Done,
    Error,
    Napping,
}

impl WorkState {
    pub fn label(self) -> &'static str {
        match self {
            WorkState::Idle => "idle",
            WorkState::Working => "working",
            WorkState::Thinking => "thinking",
            WorkState::Tool => "tools",
            WorkState::Waiting => "approval",
            WorkState::Done => "done",
            WorkState::Error => "error",
            WorkState::Napping => "napping",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatMood {
    Calm,
    Happy,
    Curious,
    Sleepy,
    Excited,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Desk,
    Pantry,
    Gym,
    Lounge,
    CatRoom,
    Window,
    Whiteboard,
    Printer,
    Reception,
}

impl Spot {
    pub fn label(self) -> &'static str {
        match self {
            Spot::Desk => "at desk",
            Spot::Pantry => "pantry",
            Spot::Gym => "gym",
            Spot::Lounge => "lounge",
            Spot::CatRoom => "cat room",
            Spot::Window => "window",
            Spot::Whiteboard => "whiteboard",
            Spot::Printer => "printer",
            Spot::Reception => "reception",
        }
    }

    pub fn pos(self) -> (f32, f32) {
        match self {
            Spot::Desk => (0.0, 0.0),
            Spot::Pantry => (1.35, 14.3),
            Spot::Gym => (5.9, 14.5),
            Spot::Lounge => (11.6, 14.5),
            Spot::CatRoom => (1.35, 1.72),
            Spot::Window => (9.8, 1.0),
            Spot::Whiteboard => (14.4, 1.2),
            Spot::Printer => (1.2, 6.6),
            Spot::Reception => (3.2, 10.4),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Human {
    pub id: String,
    pub name: String,
    pub role: String,
    pub agent: String,
    pub color: [u8; 3],
    pub hair: [u8; 3],
    pub desk: (f32, f32),
    pub pos: (f32, f32),
    pub target: (f32, f32),
    pub path: Vec<(f32, f32)>,
    pub spot: Spot,
    pub seated: bool,
    pub petting: f32,
    pub wander_cd: f32,
    pub play_cd: f32,
    pub is_manager: bool,
    pub persona: String,
    pub state: WorkState,
    pub bubble: String,
    pub bubble_ttl: f32,
    pub last_bubble: String,
    pub action: String,
    pub session_id: Option<String>,
    pub tokens: u64,
    pub cost: f64,
    pub last_text: String,
    /// How many @-relays deep the current conversation is. Reset when a real
    /// task is assigned; used to stop agents ping-ponging "done" notes.
    pub relay_hops: u8,
}

impl Human {
    fn new(
        id: &str,
        name: &str,
        role: &str,
        agent: &str,
        color: [u8; 3],
        hair: [u8; 3],
        desk: (f32, f32),
        is_manager: bool,
        persona: String,
    ) -> Self {
        let seat = (desk.0 + 1.42, desk.1 + 1.18);
        let seed = id.bytes().fold(0u32, |a, b| a + b as u32);
        Self {
            id: id.into(),
            name: name.into(),
            role: role.into(),
            agent: agent.into(),
            color,
            hair,
            desk,
            pos: seat,
            target: seat,
            path: Vec::new(),
            spot: Spot::Desk,
            seated: false,
            petting: 0.0,
            wander_cd: 2.5 + (seed % 7) as f32 * 0.8,
            play_cd: 8.0 + (seed % 11) as f32,
            is_manager,
            persona,
            state: WorkState::Idle,
            bubble: String::new(),
            bubble_ttl: 0.0,
            last_bubble: String::new(),
            action: String::new(),
            session_id: None,
            tokens: 0,
            cost: 0.0,
            last_text: String::new(),
            relay_hops: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct OfficeCat {
    pub name: String,
    pub color: [u8; 3],
    pub human_id: String,
    pub home: (f32, f32),
    pub pos: (f32, f32),
    pub target: (f32, f32),
    pub bubble: String,
    pub bubble_ttl: f32,
    pub last_bubble: String,
    pub mood: CatMood,
    pub phase: f32,
    pub wander_cd: f32,
    pub talk_cd: f32,
}

impl OfficeCat {
    fn new(name: &str, color: [u8; 3], human_id: &str, home: (f32, f32), phase: f32) -> Self {
        Self {
            name: name.into(),
            color,
            human_id: human_id.into(),
            home,
            pos: home,
            target: home,
            bubble: String::new(),
            bubble_ttl: 0.0,
            last_bubble: String::new(),
            mood: CatMood::Calm,
            phase,
            wander_cd: 3.0 + phase % 5.0,
            talk_cd: 6.0 + phase * 2.0,
        }
    }
}

fn manager_rules() -> &'static str {
    "You are the manager. You never edit files. Read, plan, and delegate. To assign work write a line exactly 'ASSIGN: workerid: task'. Valid worker ids: coder, tester, reviewer, docs, analyst. You may write several ASSIGN lines in one reply. The office runs each ASSIGN line automatically: the named worker is a real agent session that receives the task and does the file work. ASSIGN is your only dispatch tool and it always works, so never do the work yourself and never say you cannot dispatch. To talk to a worker write '@workerid: message'. Reply briefly to the boss."
}

fn worker_rules() -> &'static str {
    "To talk to a coworker put a line exactly '@workerid: message' in your reply. To post on the office board put a line exactly '[board] message'. Do not invent ids. Valid ids: manager, coder, tester, reviewer, docs, analyst."
}

pub fn default_office() -> (Vec<Human>, Vec<OfficeCat>) {
    let humans = vec![
        Human::new(
            "manager", "Dana", "Office Manager", "general",
            [214, 116, 92], [62, 42, 38], (4.8, 12.2), true,
            format!("You are Dana, the office manager. You receive jobs from the boss, split them, and hand them to the right workers. {}\nWorkers: coder (implementation), tester (builds and tests), reviewer (read-only review), docs (documentation), analyst (research and planning).", manager_rules()),
        ),
        Human::new(
            "coder", "Kai", "Lead Developer", "build",
            [76, 164, 214], [38, 34, 46], (3.6, 3.0), false,
            format!("You are Kai, the lead developer. Implement features and fix bugs. Run relevant tests. {}", worker_rules()),
        ),
        Human::new(
            "tester", "Rin", "QA Engineer", "build",
            [104, 186, 128], [92, 56, 38], (7.6, 3.0), false,
            format!("You are Rin, the QA engineer. Run builds and test suites, report pass or fail. Prefer commands over edits. {}", worker_rules()),
        ),
        Human::new(
            "reviewer", "Ivy", "Code Reviewer", "general",
            [168, 132, 214], [46, 38, 58], (3.6, 6.6), false,
            format!("You are Ivy, the code reviewer. Inspect code and diffs, report findings. Never edit files. {}", worker_rules()),
        ),
        Human::new(
            "docs", "Lena", "Tech Writer", "build",
            [232, 174, 92], [122, 74, 44], (7.6, 6.6), false,
            format!("You are Lena, the tech writer. Write and update docs under docs/ and README files. {}", worker_rules()),
        ),
        Human::new(
            "analyst", "Theo", "Analyst / Planner", "plan",
            [214, 132, 178], [58, 46, 52], (11.6, 3.0), false,
            format!("You are Theo, the analyst. Research, read code, and produce concrete plans. Never edit files. {}", worker_rules()),
        ),
    ];

    let cats = vec![
        OfficeCat::new("Mimi", [245, 166, 76], "manager", (6.2, 13.6), 0.0),
        OfficeCat::new("Paws", [107, 166, 245], "coder", (5.1, 4.35), 1.1),
        OfficeCat::new("Mochi", [246, 226, 186], "tester", (9.1, 4.35), 2.3),
        OfficeCat::new("Byte", [126, 214, 141], "reviewer", (5.1, 7.75), 3.4),
        OfficeCat::new("Sage", [186, 148, 245], "docs", (9.1, 7.75), 4.5),
        OfficeCat::new("Tofu", [196, 200, 210], "analyst", (13.1, 4.35), 5.6),
    ];

    (humans, cats)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskStatus {
    Todo,
    Doing,
    Done,
}

#[derive(Clone, Debug)]
pub struct Task {
    pub id: u64,
    pub title: String,
    pub owner: String,
    pub status: TaskStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatKind {
    User,
    Human,
    Cat,
    System,
}

#[derive(Clone, Debug)]
pub struct ChatLine {
    pub who: String,
    pub text: String,
    pub kind: ChatKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub base_url: String,
    pub api_key: String,
    pub model_name: String,
    pub models: Vec<String>,
    pub custom_models: Vec<String>,
    pub staff_models: HashMap<String, String>,
    pub auto_approve: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            api_key: String::new(),
            model_name: String::new(),
            models: Vec::new(),
            custom_models: Vec::new(),
            staff_models: HashMap::new(),
            auto_approve: true,
        }
    }
}

/// The user's home directory, on Windows as well as macOS/Linux.
fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

pub fn app_dir() -> PathBuf {
    let p = if cfg!(target_os = "macos") {
        // ~/Library/Application Support/MeowFice — the macOS convention.
        home_dir()
            .join("Library")
            .join("Application Support")
            .join("MeowFice")
    } else if cfg!(windows) {
        std::env::var("APPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("MeowFice"))
            .unwrap_or_else(|_| home_dir().join(".meowfice"))
    } else {
        std::env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| home_dir().join(".config"))
            .join("meowfice")
    };
    let _ = fs::create_dir_all(&p);
    p
}

pub fn load_settings() -> Settings {
    let path = app_dir().join("settings.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &Settings) {
    let path = app_dir().join("settings.json");
    if let Ok(s) = serde_json::to_string_pretty(settings) {
        let _ = fs::write(path, s);
    }
}

pub fn write_opencode_config(settings: &Settings) -> Option<PathBuf> {
    if settings.base_url.trim().is_empty() {
        return None;
    }

    // OpenCode's own global config lives in ~/.config/opencode on macOS/Linux
    // (and under USERPROFILE on Windows).
    let global = home_dir()
        .join(".config")
        .join("opencode")
        .join("opencode.json");
    let mut root: Value = fs::read_to_string(global)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    let mut providers = root.get("providers").cloned().unwrap_or_else(|| json!({}));
    let mut models = json!({});
    for id in &settings.models {
        models[id.as_str()] = json!({ "name": id });
    }
    if models.as_object().map(|m| m.is_empty()).unwrap_or(true) && !settings.model_name.is_empty() {
        models[settings.model_name.as_str()] = json!({ "name": settings.model_name });
    }

    providers["meowcustom"] = json!({
        "name": "MeowFice Custom",
        "package": "@opencode/ai/providers/openai-compatible",
        "settings": {
            "baseURL": settings.base_url,
            "apiKey": settings.api_key
        },
        "models": models
    });
    root["providers"] = providers;
    if !settings.model_name.is_empty() {
        root["model"] = json!(format!("meowcustom/{}", settings.model_name));
    }

    let path = app_dir().join("opencode.json");
    let text = serde_json::to_string_pretty(&root).ok()?;
    fs::write(&path, text).ok()?;
    Some(path)
}
