//! The MCP servers Lara's chat (Claude, through the Agent SDK) connects to besides Lara's own editor: those of
//! installed add-ons, and the person's own servers.
//!
//! Servers are listed in `mcp.json` in Lara's settings folder (and in `.lara/mcp.json` next to a project), in the
//! same shape other tools use:
//!
//! ```json
//! { "mcpServers": {
//!     "files": { "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "C:/footage"] },
//!     "remote": { "url": "https://example.com/mcp", "headers": { "Authorization": "Bearer …" } },
//!     "off":   { "command": "x", "disabled": true },
//!     "some":  { "command": "y", "hide": ["upload_everything"] }
//! } }
//! ```
//!
//! A server's `hide` list names tools Claude is never offered.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct ServerConfig {
    pub name: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub url: Option<String>,
    pub headers: Vec<(String, String)>,
    pub timeout: Duration,
    pub cwd: Option<PathBuf>,
    /// Tools of this server Lara does not offer (for example ones that upload the person's audio elsewhere).
    pub hide: Vec<String>,
}

/// Read the servers from an `mcp.json` file. Disabled ones are left out.
pub fn read_config(file: &Path) -> Result<Vec<ServerConfig>, String> {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(_) => return Ok(vec![]),
    };
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{} is not valid JSON ({e}).", file.display()))?;
    let servers = v.get("mcpServers").or_else(|| v.get("servers")).and_then(Value::as_object).cloned().unwrap_or_default();
    let pairs = |o: &Value| -> Vec<(String, String)> { o.as_object().map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default() };
    let mut out = vec![];
    for (name, s) in servers {
        if s["disabled"] == true {
            continue;
        }
        let cfg = ServerConfig {
            name: name.clone(),
            command: s["command"].as_str().map(str::to_string),
            args: s["args"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            env: pairs(&s["env"]),
            url: s["url"].as_str().map(str::to_string),
            headers: pairs(&s["headers"]),
            timeout: Duration::from_secs_f64(s["timeout"].as_f64().unwrap_or(120.0).clamp(1.0, 3600.0)),
            cwd: s["cwd"].as_str().map(PathBuf::from).or_else(|| file.parent().map(Path::to_path_buf)),
            hide: s["hide"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        };
        if cfg.command.is_none() && cfg.url.is_none() {
            return Err(format!("The MCP server \"{name}\" needs a command or a url."));
        }
        out.push(cfg);
    }
    Ok(out)
}

/// MCP servers Lara starts by itself.
pub fn builtin_servers() -> Vec<ServerConfig> {
    crate::addons::mcp_servers()
}

/// `mcp__server__tool`, kept to the characters and length model services accept.
pub fn tool_name(server: &str, tool: &str) -> String {
    let clean = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect::<String>();
    let mut n = format!("mcp__{}__{}", clean(server), clean(tool));
    n.truncate(64);
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_files_use_the_common_shape() {
        let dir = std::env::temp_dir().join(format!("lara_mcp_cfg_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("mcp.json");
        std::fs::write(&f, r#"{ "mcpServers": { "a": { "command": "x", "args": ["1"], "env": {"K": "V"}, "timeout": 5 }, "b": { "url": "https://h/mcp", "headers": {"Authorization": "Bearer t"} }, "c": { "command": "y", "disabled": true } } }"#).unwrap();
        let c = read_config(&f).unwrap();
        assert_eq!(c.len(), 2);
        let a = c.iter().find(|s| s.name == "a").unwrap();
        assert_eq!((a.args.clone(), a.env.clone(), a.timeout), (vec!["1".to_string()], vec![("K".to_string(), "V".to_string())], Duration::from_secs(5)));
        assert_eq!(c.iter().find(|s| s.name == "b").unwrap().headers[0].1, "Bearer t");
        std::fs::write(&f, r#"{ "mcpServers": { "bad": {} } }"#).unwrap();
        assert!(read_config(&f).unwrap_err().contains("needs a command or a url"));
        assert!(read_config(&dir.join("none.json")).unwrap().is_empty());
        assert_eq!(tool_name("my server", "write note"), "mcp__my_server__write_note");
    }
}
