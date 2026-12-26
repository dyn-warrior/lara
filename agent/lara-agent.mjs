// Lara's chat on the Claude Agent SDK (agent loop, file and shell tools,
// context management, skills loaded on demand, sub-agents), with Lara's editor as an MCP server.
//
// One process per turn. Lara writes one JSON line ("ask") on stdin, then may send "stop" or "permission_answer"
// lines; this writes JSON lines on stdout that Lara shows in the chat:
//   session {id} · text {text} · thinking {text} · tool {id,name,args,agent?} · toolDone {id,ok,note,agent?}
//   round {n} · subStart {agent,task,role} · subDone {agent,ok,text} · todo {items} · notice {text}
//   permission {id,tool,input,title} · done {text,error,cost,turns,session}
import { query } from "@anthropic-ai/claude-agent-sdk";
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";

const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
const lines = readline.createInterface({ input: process.stdin });
const waiting = new Map(); // permission id -> resolve
let q = null;
let asked = null;
let stopped = false;
let planned = false;

lines.on("line", (line) => {
  let m;
  try {
    m = JSON.parse(line);
  } catch {
    return;
  }
  if (m.type === "ask" && !asked) {
    asked = m;
    run(m).catch((e) => {
      out({ kind: "done", text: "", error: String(e?.message || e) });
      process.exit(0);
    });
  } else if (m.type === "stop") {
    stopped = true;
    for (const r of waiting.values()) r({ allow: false });
    q?.interrupt().catch(() => {});
  } else if (m.type === "permission_answer") {
    waiting.get(m.id)?.(m);
    waiting.delete(m.id);
  }
});

let nextPermission = 1;
function askPerson(tool, input, title) {
  const id = nextPermission++;
  out({ kind: "permission", id, tool, input, title });
  return new Promise((resolve) => waiting.set(id, resolve));
}

function shortJson(v, n = 300) {
  const s = typeof v === "string" ? v : JSON.stringify(v);
  return s && s.length > n ? s.slice(0, n) + "…" : s || "";
}

function toolResultText(content) {
  if (typeof content === "string") return content;
  if (Array.isArray(content)) return content.map((c) => (c.type === "text" ? c.text : c.type === "image" ? "[picture]" : "")).join("\n");
  return "";
}

// The person's message: text, plus attached pictures as image blocks Claude sees itself.
function userMessage(text, images) {
  const content = [{ type: "text", text }];
  for (const p of images || []) {
    try {
      const data = fs.readFileSync(p).toString("base64");
      const ext = path.extname(p).toLowerCase();
      const media_type = ext === ".png" ? "image/png" : ext === ".webp" ? "image/webp" : ext === ".gif" ? "image/gif" : "image/jpeg";
      content.push({ type: "image", source: { type: "base64", media_type, data } });
    } catch {}
  }
  return { type: "user", message: { role: "user", content }, parent_tool_use_id: null, origin: { kind: "human" } };
}

// Lara itself is off limits to the chat in every permission mode (Full access too): its program folder and its
// settings, keys and saved chats. Only Lara's own menus change Lara. `protect` lists the folders (lower case, `/`);
// `allowInside` lists folders under them the chat may still work in (its workspace).
const norm = (p) => String(p || "").replace(/\\/g, "/").toLowerCase();
// The real, full form of a path (Windows short names like PROGRA~1 expanded, links followed), for the part that
// exists; the rest is kept as written.
function real(p) {
  let head = path.resolve(String(p || ""));
  const tail = [];
  while (head && !fs.existsSync(head)) {
    const up = path.dirname(head);
    if (up === head) break;
    tail.unshift(path.basename(head));
    head = up;
  }
  try {
    head = fs.realpathSync.native(head);
  } catch {}
  return norm(path.join(head, ...tail));
}
function touchesLara(tool, input, protect, allowInside) {
  const under = (p, d) => p === d || p.startsWith(d.endsWith("/") ? d : d + "/");
  const inside = (p) => protect.some((d) => under(p, d)) && !allowInside.some((d) => under(p, d));
  if (["Write", "Edit", "MultiEdit", "NotebookEdit"].includes(tool)) return inside(real(input?.file_path || input?.notebook_path));
  if (tool === "Bash" || tool === "PowerShell") {
    // A command that names one of Lara's own folders (outside the workspace) is refused.
    let cmd = norm(input?.command);
    for (const d of allowInside) cmd = cmd.split(d).join("<workspace>");
    return protect.some((d) => cmd.includes(d));
  }
  return false;
}
function guardHooks(protect, allowInside) {
  const deny = async (input) => {
    if (!touchesLara(input.tool_name, input.tool_input, protect, allowInside)) return {};
    return { hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: "deny", permissionDecisionReason: "That would change Lara itself (its program, settings or saved data). The chat can only work on the person's video and in its workspace; Lara's own settings are changed by the person in Lara's menus." } };
  };
  return { PreToolUse: [{ matcher: "Write|Edit|MultiEdit|NotebookEdit|Bash|PowerShell", hooks: [deny] }] };
}

async function* once(msg) {
  yield msg;
}

async function run(m) {
  const s = m.settings || {};
  const env = { ...process.env, CLAUDE_CONFIG_DIR: s.configDir, ANTHROPIC_API_KEY: "", DISABLE_AUTOUPDATER: "1", CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1" };
  if (s.baseUrl && !/api\.anthropic\.com/.test(s.baseUrl)) {
    // OpenRouter (or another Anthropic-compatible service): the key goes as the auth token and the API key stays
    // empty, as OpenRouter's guide for the Agent SDK says.
    env.ANTHROPIC_BASE_URL = s.baseUrl;
    env.ANTHROPIC_AUTH_TOKEN = s.key;
  } else {
    env.ANTHROPIC_API_KEY = s.key;
    delete env.ANTHROPIC_BASE_URL;
    delete env.ANTHROPIC_AUTH_TOKEN;
  }
  if (s.model) {
    // Sub-agents and background work use the same family names; route them all to the chosen services' names.
    env.ANTHROPIC_DEFAULT_OPUS_MODEL = s.opusModel || s.model;
    env.ANTHROPIC_DEFAULT_SONNET_MODEL = s.sonnetModel || s.model;
    env.ANTHROPIC_DEFAULT_HAIKU_MODEL = s.haikuModel || s.model;
  }
  const mcpServers = { ...(m.mcpServers || {}) };
  const permission = s.permission || "ask";
  // Lara's presets in the SDK's terms. "Don't ask" accepts file edits and pre-approves the shell; "No commands" is
  // the SDK's dontAsk (anything not pre-approved is refused, without asking).
  const mode = { plan: "plan", "full-access": "bypassPermissions", "dont-ask": "acceptEdits", "auto-review": "acceptEdits", never: "dontAsk" }[permission] || "default";
  const shellFree = permission === "dont-ask" ? ["Bash", "PowerShell"] : [];
  const options = {
    model: s.model,
    env,
    cwd: m.cwd,
    additionalDirectories: m.dirs || [],
    settingSources: ["user", "project"],
    strictMcpConfig: true,
    mcpServers,
    skills: Array.isArray(m.skills) && m.skills.length ? m.skills : "all",
    includePartialMessages: true,
    thinking: s.thinking === false ? { type: "disabled" } : { type: "adaptive" },
    effort: s.effort || "high",
    permissionMode: mode,
    allowDangerouslySkipPermissions: mode === "bypassPermissions",
    // Lara's editor and reading tools never ask; spending is asked inside Lara's own tools.
    allowedTools: ["mcp__lara__*", "Read", "Glob", "Grep", "Skill", "TodoWrite", "Task", "Agent", "WebSearch", "WebFetch", "ToolSearch", ...shellFree],
    // Tools Lara never offers (an add-on's tools that would upload the person's media elsewhere).
    disallowedTools: Array.isArray(m.disallowed) ? m.disallowed : [],
    hooks: guardHooks((m.protect || []).flatMap((d) => [real(d), norm(d)]), (m.allowInside || []).flatMap((d) => [real(d), norm(d)])),
    systemPrompt: { type: "preset", preset: "claude_code", append: m.append || "" },
    resume: m.resume || undefined,
    canUseTool: async (tool, input, opts) => {
      if (stopped) return { behavior: "deny", message: "The person pressed Stop.", interrupt: true };
      // A finished plan goes to the person as a card to approve in Lara's chat; this turn ends here.
      if (tool === "ExitPlanMode") {
        planned = true;
        out({ kind: "plan", text: String(input?.plan || "") });
        return { behavior: "deny", message: "The plan is now in front of the person. Stop here and wait: they will approve it or say what to change.", interrupt: true };
      }
      const a = await askPerson(tool, input, opts?.title || opts?.description || "");
      if (a.allow) return { behavior: "allow", updatedInput: input, updatedPermissions: a.always ? opts?.suggestions : undefined };
      return { behavior: "deny", message: a.message || "The person said no." };
    },
    stderr: (d) => {
      if (/error/i.test(d)) out({ kind: "log", text: String(d).slice(0, 2000) });
    },
  };
  // After a switch from another maker's model, the earlier words of the chat come first.
  const said = m.earlier ? `<system-reminder>
[Earlier in this chat (answered by another AI model; you do not have its tool results)]
${m.earlier}
</system-reminder>

${m.text}` : m.text;
  q = query({ prompt: once(userMessage(said, m.images)), options });
  let text = "";
  let round = 0;
  const names = new Map(); // tool id -> name
  let session = m.resume || "";
  for await (const msg of q) {
    const agent = msg.parent_tool_use_id ? `sub/${msg.parent_tool_use_id.slice(-6)}` : undefined;
    if (msg.type === "system" && msg.subtype === "init") {
      session = msg.session_id;
      out({ kind: "session", id: msg.session_id, model: msg.model, mcp: msg.mcp_servers, skills: (msg.skills || []).length });
    } else if (msg.type === "system" && msg.subtype === "compact_boundary") {
      out({ kind: "notice", text: "I summarised the earlier part of our conversation so it fits in the model's memory." });
    } else if (msg.type === "stream_event" && !agent) {
      const ev = msg.event;
      if (ev.type === "message_start") out({ kind: "round", n: ++round });
      if (ev.type === "content_block_delta" && ev.delta?.type === "text_delta") out({ kind: "text", text: ev.delta.text });
      if (ev.type === "content_block_delta" && ev.delta?.type === "thinking_delta") out({ kind: "thinking", text: ev.delta.thinking });
    } else if (msg.type === "assistant") {
      for (const b of msg.message.content || []) {
        if (b.type === "text" && !agent) text = b.text;
        if (b.type === "tool_use") {
          names.set(b.id, b.name);
          if (b.name === "TodoWrite" && Array.isArray(b.input?.todos)) out({ kind: "todo", items: b.input.todos.map((t) => ({ text: t.content, status: t.status })) });
          if ((b.name === "Task" || b.name === "Agent") && !agent) out({ kind: "subStart", agent: `sub/${b.id.slice(-6)}`, task: b.input?.description || b.input?.prompt?.slice(0, 80) || "", role: b.input?.subagent_type || "general", background: false });
          out({ kind: "tool", id: b.id, name: b.name, args: b.input, agent });
        }
      }
    } else if (msg.type === "user" && Array.isArray(msg.message?.content)) {
      for (const b of msg.message.content) {
        if (b.type !== "tool_result") continue;
        const ok = !b.is_error;
        const note = ok ? "" : shortJson(toolResultText(b.content), 600);
        out({ kind: "toolDone", id: b.tool_use_id, ok, note, agent, result: shortJson(toolResultText(b.content), 1500) });
        const n = names.get(b.tool_use_id);
        if ((n === "Task" || n === "Agent") && !agent) out({ kind: "subDone", agent: `sub/${b.tool_use_id.slice(-6)}`, ok, text: shortJson(toolResultText(b.content), 400) });
      }
    } else if (msg.type === "result") {
      const error = msg.subtype === "success" || planned ? null : stopped ? "Stopped." : (msg.errors || []).join("; ") || msg.subtype;
      out({ kind: "done", text: msg.subtype === "success" ? msg.result || text : text, error: msg.is_error && !error && !planned ? msg.result : error, cost: msg.total_cost_usd, turns: msg.num_turns, session: msg.session_id || session, usage: msg.usage });
      lines.close();
      process.exit(0);
    }
  }
  out({ kind: "done", text, error: stopped && !planned ? "Stopped." : null, session });
  process.exit(0);
}
