//! Lara's workspace and permissions for the chat on Claude.
//! - **Workspace.** Claude builds things for the video (motion graphics projects, scripts, renders) in
//!   `<project folder>/Lara workspace`, or in Lara's settings folder while the project is not saved.
//! - **Permissions.** A named preset (`PRESETS`) says whether Claude asks before running commands and writing
//!   files. New chats start with the preset chosen in Settings; `/permission` switches the current chat. When
//!   asked, the person can allow once, allow for the rest of the chat, or refuse.

use crate::agent::{Command, Cx, Plugin};
use serde_json::json;
use std::path::{Path, PathBuf};

/// The person's answer to "may Lara do this?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    Once,
    /// Allowed for the rest of this chat (helpers included).
    Chat,
    No,
}

/// A question for the person.
#[derive(Clone, Debug)]
pub struct Question {
    pub kind: String,
    pub title: String,
    pub detail: String,
}

/// A permission preset: where Lara may read and write, and whether commands need the person's approval.
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// Files may be read and written anywhere the person's account can (not only the workspace).
    pub full_access: bool,
    pub approval: Policy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// Ask the person before each command.
    Ask,
    /// File changes go ahead; commands are asked.
    Review,
    /// Run commands without asking.
    Allow,
    /// Refuse every command, without asking (for runs with no one to ask).
    Never,
}

pub const PRESETS: &[Preset] = &[
    Preset { id: "ask", name: "Ask every time", about: "Asks before running commands or changing files.", full_access: false, approval: Policy::Ask },
    Preset { id: "auto-review", name: "Auto edits", about: "Changes files without asking. Asks before running commands.", full_access: false, approval: Policy::Review },
    Preset { id: "dont-ask", name: "Don't ask", about: "Changes files and runs commands without asking.", full_access: false, approval: Policy::Allow },
    Preset { id: "full-access", name: "Full access", about: "Unrestricted access to this computer, without asking.", full_access: true, approval: Policy::Allow },
    Preset { id: "never", name: "No commands", about: "Edits the video only. No commands or file changes.", full_access: false, approval: Policy::Never },
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// The preset in force for this chat: the one it switched to, or the default for new chats.
/// (Helpers are given their chat's preset when they start.)
pub fn current(h: &crate::agent::Harness, agent: &crate::agent::Agent) -> &'static Preset {
    let chosen = crate::agent::lock_log(&agent.log).permission();
    from_choice(h, chosen)
}

fn from_choice(h: &crate::agent::Harness, chosen: Option<String>) -> &'static Preset {
    chosen.and_then(|c| preset(&c)).or_else(|| preset(&crate::agent::lock_str(&h.permission))).unwrap_or(&PRESETS[0])
}

pub fn workspace_dir(home: Option<&Path>, project_dir: Option<&Path>) -> PathBuf {
    match project_dir {
        Some(p) => p.join("Lara workspace"),
        None => home.map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir).join("workspace"),
    }
}

/// The chat commands /workspace and /permission.
pub struct Workspace;

impl Plugin for Workspace {
    fn name(&self) -> &str {
        "workspace"
    }
    fn command(&self, name: &str, rest: &str, cx: &Cx) -> Option<Command> {
        match name {
            "workspace" => {
                let ws = workspace_dir(cx.harness.home.as_deref(), cx.project_dir);
                Some(Command::Reply(format!("Lara's workspace for this project: {}
Permission for this chat: {}.", ws.display(), current(cx.harness, cx.agent).name)))
            }
            "permission" => {
                let want = rest.trim().to_lowercase();
                if want.is_empty() {
                    let now = current(cx.harness, cx.agent);
                    let list = PRESETS.iter().map(|p| format!("- **{}** (`/permission {}`){}: {}", p.name, p.id, if p.id == now.id { " ← now" } else { "" }, p.about)).collect::<Vec<_>>().join("\n");
                    return Some(Command::Reply(format!("Permission for this chat: **{}**.\n\n{list}", now.name)));
                }
                let Some(p) = preset(&want).or_else(|| PRESETS.iter().find(|p| p.name.to_lowercase() == want)) else {
                    return Some(Command::Reply(format!("There is no permission called {want}. Type /permission to see them.")));
                };
                crate::agent::lock_log(&cx.agent.log).push(json!({ "t": "permission", "preset": p.id }));
                Some(Command::Reply(format!("Permission for this chat is now **{}**: {}", p.name, p.about)))
            }
            _ => None,
        }
    }
    fn help(&self) -> Vec<(String, String)> {
        vec![
            ("/workspace".into(), "Where Lara builds things for this project (motion graphics projects, scripts, renders).".into()),
            ("/permission".into(), "Show or change what Lara may do in this chat: ask every time, auto review, don't ask, full access, no commands.".into()),
        ]
    }
}
