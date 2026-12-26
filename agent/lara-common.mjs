// What Lara's chat runners share when the model is not Claude (GPT on the OpenAI Agents SDK, Gemini on Google's
// Agent Development Kit): the line protocol with Lara, the tools (Lara's editor and the add-ons over MCP, files,
// shell, skills, to-dos), the permission rules, Lara's own folders kept off limits, saved chats and prices.
// Each runner only connects these to its SDK's agent loop, so every model gets the same tools and skills.
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";

// ---------------------------------------------------------------------------------------------
// The line protocol (the same one lara-agent.mjs speaks)

export const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");

/// Reads Lara's lines: the first "ask" starts `run`; "stop" and "permission_answer" arrive while it works.
export function listen(run) {
  const lines = readline.createInterface({ input: process.stdin });
  let started = false;
  lines.on("line", (line) => {
    let m;
    try {
      m = JSON.parse(line);
    } catch {
      return;
    }
    if (m.type === "ask" && !started) {
      started = true;
      run(m)
        .catch((e) => out({ kind: "done", text: "", error: plainError(e) }))
        .finally(() => {
          lines.close();
          setTimeout(() => process.exit(0), 50);
        });
    } else if (m.type === "stop") {
      control.stopped = true;
      control.abort.abort();
      for (const r of control.waiting.values()) r({ allow: false, message: "The person pressed Stop." });
      control.waiting.clear();
    } else if (m.type === "permission_answer") {
      control.waiting.get(m.id)?.(m);
      control.waiting.delete(m.id);
    }
  });
}

export const control = { stopped: false, abort: new AbortController(), waiting: new Map(), nextId: 1 };

function askPerson(tool, input) {
  const id = control.nextId++;
  out({ kind: "permission", id, tool, input });
  return new Promise((resolve) => control.waiting.set(id, resolve));
}

export function plainError(e) {
  const s = String(e?.message || e || "Something went wrong.");
  if (/401|unauthori[sz]ed|invalid.*api.?key|incorrect api key|api.?key not valid|API_KEY_INVALID/i.test(s)) return "The AI service did not accept the key. Check it in Ask Lara → Settings.";
  if (/402|insufficient|credits/i.test(s)) return "The AI service says the account has run out of credit.";
  if (/429|rate.?limit|resource.?exhausted/i.test(s)) return "The AI service is busy or the key's limit was reached. Try again in a minute.";
  return s.length > 1500 ? s.slice(0, 1500) + "…" : s;
}

export const shortJson = (v, n = 300) => {
  const s = typeof v === "string" ? v : JSON.stringify(v);
  return s && s.length > n ? s.slice(0, n) + "…" : s || "";
};

// ---------------------------------------------------------------------------------------------
// Lara's own folders are off limits (the same rule as lara-agent.mjs)

const norm = (p) => String(p || "").replace(/\\/g, "/").toLowerCase();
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
function guard(m) {
  const protect = (m.protect || []).flatMap((d) => [real(d), norm(d)]);
  const allowInside = (m.allowInside || []).flatMap((d) => [real(d), norm(d)]);
  const under = (p, d) => p === d || p.startsWith(d.endsWith("/") ? d : d + "/");
  return {
    file: (p) => protect.some((d) => under(real(p), d)) && !allowInside.some((d) => under(real(p), d)),
    command: (c) => {
      let cmd = norm(c);
      for (const d of allowInside) cmd = cmd.split(d).join("<workspace>");
      return protect.some((d) => cmd.includes(d));
    },
  };
}
const OFF_LIMITS = "That would change Lara itself (its program, settings or saved data). The chat can only work on the person's video and in its workspace; Lara's own settings are changed by the person in Lara's menus.";

// ---------------------------------------------------------------------------------------------
// Saved chats: one folder per runner in Lara's data folder

export function newSessionId() {
  return crypto.randomUUID();
}
export function sessionFile(dir, id, ext = ".json") {
  if (!/^[A-Za-z0-9_-]{8,80}$/.test(id || "")) return null;
  return path.join(dir, id + ext);
}
export function readJson(p, fallback) {
  try {
    return JSON.parse(fs.readFileSync(p, "utf8"));
  } catch {
    return fallback;
  }
}
export function writeJson(p, v) {
  fs.mkdirSync(path.dirname(p), { recursive: true });
  const tmp = p + ".tmp";
  fs.writeFileSync(tmp, JSON.stringify(v));
  fs.renameSync(tmp, p);
}

// ---------------------------------------------------------------------------------------------
// Prices (per token, from OpenRouter's public model list, kept for a day) for the cost line in Lara

export async function priceOf(model, cacheDir) {
  const file = path.join(cacheDir, "model-prices.json");
  let list = readJson(file, null);
  if (!list || Date.now() - (list.at || 0) > 86_400_000) {
    try {
      const r = await fetch("https://openrouter.ai/api/v1/models", { signal: AbortSignal.timeout(8000) });
      const data = (await r.json()).data || [];
      list = { at: Date.now(), prices: Object.fromEntries(data.map((m) => [m.id, [Number(m.pricing?.prompt) || 0, Number(m.pricing?.completion) || 0, Number(m.pricing?.input_cache_read) || 0]])) };
      writeJson(file, list);
    } catch {
      list = list || { prices: {} };
    }
  }
  const p = list.prices || {};
  const id = String(model || "");
  return p[id] || p["openai/" + id] || p["google/" + id] || null;
}

export function costOf(price, usage) {
  if (!price) return undefined;
  const fresh = Math.max(0, (usage.input || 0) - (usage.cached || 0));
  return fresh * price[0] + (usage.cached || 0) * (price[2] || price[0]) + (usage.output || 0) * price[1];
}

// ---------------------------------------------------------------------------------------------
// The person's pictures

export function readPicture(p) {
  const ext = path.extname(p).toLowerCase();
  const mediaType = ext === ".png" ? "image/png" : ext === ".webp" ? "image/webp" : ext === ".gif" ? "image/gif" : "image/jpeg";
  return { data: fs.readFileSync(p).toString("base64"), mediaType };
}
const PICTURE = /\.(png|jpe?g|webp|gif)$/i;

// ---------------------------------------------------------------------------------------------
// Skills: the folders Lara laid out in <config>/skills (one per skill, each with a SKILL.md)

function frontmatter(text) {
  const m = /^---\r?\n([\s\S]*?)\r?\n---/.exec(text);
  const get = (k) => {
    const r = new RegExp("^" + k + ":\\s*(.*)$", "m").exec(m?.[1] || "");
    return r ? r[1].trim().replace(/^["']|["']$/g, "") : "";
  };
  return { name: get("name"), description: get("description"), body: m ? text.slice(m[0].length).trim() : text };
}

export function skillCatalog(root, names) {
  const list = [];
  for (const name of names || []) {
    const file = path.join(root, name, "SKILL.md");
    let text;
    try {
      text = fs.readFileSync(file, "utf8");
    } catch {
      continue;
    }
    const f = frontmatter(text);
    list.push({ name, description: (f.description || "").slice(0, 400) });
  }
  return list;
}

function listFolder(dir, max = 60) {
  const found = [];
  const walk = (d, rel) => {
    let entries = [];
    try {
      entries = fs.readdirSync(d, { withFileTypes: true });
    } catch {
      return;
    }
    for (const e of entries) {
      if (found.length >= max || e.name.startsWith(".") || e.name === "node_modules") continue;
      const r = rel ? rel + "/" + e.name : e.name;
      if (e.isDirectory()) walk(path.join(d, e.name), r);
      else if (r !== "SKILL.md") found.push(r);
    }
  };
  walk(dir, "");
  return found;
}

// ---------------------------------------------------------------------------------------------
// MCP: Lara's editor and the add-ons' programs

const safeName = (s) => String(s).replace(/[^A-Za-z0-9_-]/g, "_").slice(0, 64);

async function connectServer(name, spec) {
  const client = new Client({ name: "lara-chat", version: "1.0.0" });
  let transport;
  if (spec.type === "http" || spec.url) {
    transport = new StreamableHTTPClientTransport(new URL(spec.url), { requestInit: { headers: spec.headers || {} } });
  } else {
    transport = new StdioClientTransport({ command: spec.command, args: spec.args || [], env: { ...process.env, ...(spec.env || {}) }, stderr: "ignore" });
  }
  await client.connect(transport, { timeout: 30_000 });
  const tools = [];
  let cursor;
  do {
    const r = await client.listTools(cursor ? { cursor } : undefined);
    tools.push(...(r.tools || []));
    cursor = r.nextCursor;
  } while (cursor);
  return { client, tools, timeout: spec.timeout || 1_800_000 };
}

// Lara's tools that only look (offered in plan mode).
const LOOKING = new Set(["timeline_inspect", "clip_inspect", "project_inspect", "render_frame", "find_commands", "command_info", "list_effects", "measure_loudness", "footage_log", "list_styles"]);

// ---------------------------------------------------------------------------------------------
// The tools

/// Everything the model can call, provider neutral: { name, description, schema, run(args) }.
/// `run` shows the call in Lara's chat, asks the person when the mode says so, and answers
/// { text, images: [{data, mediaType}], ok }.
///
/// `sdk` is what only the runner's SDK can do:
/// - `search(query)` answers { text, sources: [{title, url}] } (the maker's own web search);
/// - `subAgent({ prompt, tools, instructions })` runs a helper agent on the same model with the given tools and
///   answers its final reply.
export async function makeTools(m, session, sdk = {}) {
  const s = m.settings || {};
  const permission = s.permission || "ask";
  const plan = permission === "plan";
  const cwd = m.cwd || process.cwd();
  const off = guard(m);
  const hidden = new Set(m.disallowed || []);
  const allowed = new Set(session.allowed || []); // kinds the person allowed for the whole chat
  const skillsRoot = path.join(s.configDir || "", "skills");
  const tools = [];
  const closers = [];
  const add = (t) => tools.push(t);

  // Whether a kind of action may go ahead: "write" (files) or "shell" (commands).
  async function mayDo(kind, tool, input) {
    if (plan) return { ok: false, why: "Plan mode: look and plan only; nothing can be changed until the person approves the plan." };
    if (permission === "full-access" || permission === "dont-ask") return { ok: true };
    if (permission === "never") return { ok: false, why: "The person's setting does not let the chat change files or run commands." };
    if (kind === "write" && permission === "auto-review") return { ok: true };
    if (allowed.has(kind)) return { ok: true };
    const a = await askPerson(tool, input);
    if (a.always) {
      allowed.add(kind);
      session.allowed = [...allowed];
    }
    return a.allow ? { ok: true } : { ok: false, why: a.message || "The person said no." };
  }

  const resolve = (p) => path.resolve(cwd, String(p || "."));

  add({
    name: "read_file",
    looks: true,
    description: "Read a text file (lines numbered), or look at a picture file (png, jpg, webp). Large files: use offset and limit (line numbers).",
    schema: { type: "object", properties: { path: { type: "string" }, offset: { type: "integer", description: "First line (1-based)" }, limit: { type: "integer", description: "Number of lines (default 2000)" } }, required: ["path"] },
    async exec(a) {
      const p = resolve(a.path);
      if (PICTURE.test(p)) return { text: `The picture ${p}:`, images: [readPicture(p)] };
      const lines = fs.readFileSync(p, "utf8").split(/\r?\n/);
      const from = Math.max(1, a.offset || 1);
      const part = lines.slice(from - 1, from - 1 + (a.limit || 2000));
      return { text: part.map((l, i) => `${from + i}\t${l.length > 2000 ? l.slice(0, 2000) + "…" : l}`).join("\n") + (from - 1 + part.length < lines.length ? `\n[${lines.length} lines in all]` : "") };
    },
  });
  add({
    name: "write_file",
    description: "Write a whole file (creates folders). Prefer edit_file to change part of an existing file.",
    schema: { type: "object", properties: { path: { type: "string" }, content: { type: "string" } }, required: ["path", "content"] },
    kind: "write",
    async exec(a) {
      const p = resolve(a.path);
      if (off.file(p)) return { text: OFF_LIMITS, ok: false };
      fs.mkdirSync(path.dirname(p), { recursive: true });
      fs.writeFileSync(p, String(a.content ?? ""));
      return { text: `Wrote ${p}.` };
    },
  });
  add({
    name: "edit_file",
    description: "Replace exact text in a file. old_text must match exactly once unless replace_all is true.",
    schema: { type: "object", properties: { path: { type: "string" }, old_text: { type: "string" }, new_text: { type: "string" }, replace_all: { type: "boolean" } }, required: ["path", "old_text", "new_text"] },
    kind: "write",
    async exec(a) {
      const p = resolve(a.path);
      if (off.file(p)) return { text: OFF_LIMITS, ok: false };
      const text = fs.readFileSync(p, "utf8");
      const count = text.split(a.old_text).length - 1;
      if (!count) return { text: "old_text was not found in the file. Read the file and copy the text exactly.", ok: false };
      if (count > 1 && !a.replace_all) return { text: `old_text is in the file ${count} times: add more of the surrounding text, or set replace_all.`, ok: false };
      fs.writeFileSync(p, a.replace_all ? text.split(a.old_text).join(a.new_text) : text.replace(a.old_text, () => a.new_text));
      return { text: `Changed ${p}.` };
    },
  });
  add({
    name: "list_files",
    looks: true,
    description: "Find files by a glob pattern (like **/*.mp4 or scenes/*.py), newest first. path: the folder to search (default: the working folder).",
    schema: { type: "object", properties: { pattern: { type: "string" }, path: { type: "string" } }, required: ["pattern"] },
    async exec(a) {
      const base = resolve(a.path);
      const found = [];
      for (const f of fs.globSync(String(a.pattern), { cwd: base, exclude: (n) => n === "node_modules" || n === ".git" })) {
        if (found.length >= 400) break;
        try {
          const st = fs.statSync(path.join(base, f));
          if (st.isFile()) found.push([path.join(base, f), st.mtimeMs]);
        } catch {}
      }
      found.sort((x, y) => y[1] - x[1]);
      return { text: found.length ? found.map((f) => f[0]).join("\n") : "No files match." };
    },
  });
  add({
    name: "search_files",
    looks: true,
    description: "Search file contents with a regular expression. Returns matching lines as path:line: text. glob limits which files (like *.py).",
    schema: { type: "object", properties: { pattern: { type: "string" }, path: { type: "string" }, glob: { type: "string" }, ignore_case: { type: "boolean" } }, required: ["pattern"] },
    async exec(a) {
      const re = new RegExp(String(a.pattern), a.ignore_case ? "i" : "");
      const base = resolve(a.path);
      const hits = [];
      const files = fs.statSync(base).isFile() ? [base] : fs.globSync(a.glob ? "**/" + a.glob.replace(/^\*\*\//, "") : "**/*", { cwd: base, exclude: (n) => n === "node_modules" || n === ".git" }).map((f) => path.join(base, f));
      for (const f of files) {
        if (hits.length >= 200) break;
        let text;
        try {
          const st = fs.statSync(f);
          if (!st.isFile() || st.size > 2_000_000) continue;
          text = fs.readFileSync(f, "utf8");
        } catch {
          continue;
        }
        if (text.includes("\u0000")) continue;
        text.split(/\r?\n/).forEach((l, i) => {
          if (hits.length < 200 && re.test(l)) hits.push(`${f}:${i + 1}: ${l.slice(0, 300)}`);
        });
      }
      return { text: hits.length ? hits.join("\n") : "No matches." };
    },
  });
  add({
    name: "shell",
    description: process.platform === "win32"
      ? "Run a PowerShell command in the working folder (Windows). The add-ons' programs (ffmpeg, node, npx, python tools) are on the PATH. Output is cut at 30,000 characters. timeout_seconds: up to 600 (default 120)."
      : "Run a shell command (bash) in the working folder. Output is cut at 30,000 characters. timeout_seconds: up to 600 (default 120).",
    schema: { type: "object", properties: { command: { type: "string" }, timeout_seconds: { type: "integer" } }, required: ["command"] },
    kind: "shell",
    async exec(a) {
      if (off.command(a.command)) return { text: OFF_LIMITS, ok: false };
      return await shell(String(a.command), cwd, Math.min(600, Math.max(1, a.timeout_seconds || 120)));
    },
  });
  if (sdk.search) {
    add({
      name: "web_search",
      looks: true,
      description: "Search the web for current information (facts, news, prices, documentation, how-tos). Answers with what the pages say and their sources (title and address); read a source in full with fetch_url. query: what to find, in plain words.",
      schema: { type: "object", properties: { query: { type: "string" } }, required: ["query"] },
      async exec(a) {
        const q = String(a.query || "").trim();
        if (!q) return { text: "Give a query.", ok: false };
        const r = await sdk.search(q);
        const sources = (r.sources || []).filter((x) => x?.url);
        const seen = new Set();
        const list = sources.filter((x) => !seen.has(x.url) && seen.add(x.url)).slice(0, 10);
        return { text: (r.text || "").trim() + (list.length ? "\n\nSources:\n" + list.map((x) => `- ${x.title || x.url} — ${x.url}`).join("\n") : "\n\n(No sources came back.)") };
      },
    });
  }
  add({
    name: "fetch_url",
    looks: true,
    description: "Read a web page or a text file on the web (http/https). Returns its text, cut at 40,000 characters.",
    schema: { type: "object", properties: { url: { type: "string" } }, required: ["url"] },
    async exec(a) {
      if (!/^https?:\/\//i.test(a.url || "")) return { text: "Only http and https addresses.", ok: false };
      const r = await fetch(a.url, { signal: AbortSignal.any([control.abort.signal, AbortSignal.timeout(30_000)]), headers: { "User-Agent": "Lara" } });
      let text = await r.text();
      if (/html/i.test(r.headers.get("content-type") || "")) {
        text = text.replace(/<(script|style|noscript)[\s\S]*?<\/\1>/gi, " ").replace(/<[^>]+>/g, " ").replace(/&nbsp;/g, " ").replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/[ \t]+/g, " ").replace(/\s*\n\s*/g, "\n");
      }
      return { text: `HTTP ${r.status}\n` + (text.length > 40_000 ? text.slice(0, 40_000) + "\n[cut]" : text), ok: r.ok };
    },
  });
  const skills = skillCatalog(skillsRoot, m.skills);
  if (skills.length) {
    add({
      name: "load_skill",
      looks: true,
      description: "Load a skill's instructions by name (the skills are listed in your instructions). Its other files can then be read with read_file.",
      schema: { type: "object", properties: { name: { type: "string" } }, required: ["name"] },
      async exec(a) {
        const sk = skills.find((x) => x.name === a.name || x.name === safeName(a.name));
        if (!sk) return { text: `No skill named ${a.name}. Skills: ${skills.map((x) => x.name).join(", ")}`, ok: false };
        const dir = path.join(skillsRoot, sk.name);
        const body = frontmatter(fs.readFileSync(path.join(dir, "SKILL.md"), "utf8")).body;
        const files = listFolder(dir);
        return { text: `# Skill: ${sk.name}\nFolder: ${dir}\n\n${body}` + (files.length ? `\n\n## Files in the skill's folder\n${files.join("\n")}` : "") };
      },
    });
  }
  add({
    name: "update_todos",
    description: "Keep a short to-do list for work with several steps; the person sees it. Send the whole list each time; status: pending, in_progress or completed.",
    schema: { type: "object", properties: { items: { type: "array", items: { type: "object", properties: { text: { type: "string" }, status: { type: "string", enum: ["pending", "in_progress", "completed"] } }, required: ["text", "status"] } } }, required: ["items"] },
    quiet: true,
    mainOnly: true,
    async exec(a) {
      out({ kind: "todo", items: (a.items || []).map((t) => ({ text: t.text, status: t.status })) });
      return { text: "To-do list updated." };
    },
  });
  if (plan) {
    add({
      name: "present_plan",
      description: "Plan mode: give the person your finished plan (markdown) to approve. Call it once, when the plan is ready; then stop.",
      schema: { type: "object", properties: { plan: { type: "string" } }, required: ["plan"] },
      quiet: true,
      mainOnly: true,
      async exec(a) {
        out({ kind: "plan", text: String(a.plan || "") });
        session.planned = true;
        return { text: "The plan is now in front of the person. Stop here and wait: they will approve it or say what to change." };
      },
    });
  }

  // Lara's editor and the add-ons, over MCP.
  const notes = [];
  for (const [name, spec] of Object.entries(m.mcpServers || {})) {
    let conn;
    try {
      conn = await connectServer(name, spec);
    } catch (e) {
      if (name === "lara") throw new Error("Lara AI could not reach the editor (" + plainError(e) + "). Restart Lara.");
      notes.push(`The add-on ${name} did not start (${plainError(e)}).`);
      continue;
    }
    closers.push(() => conn.client.close().catch(() => {}));
    for (const t of conn.tools) {
      if (hidden.has(`mcp__${name}__${t.name}`)) continue;
      if (plan && (name !== "lara" || !LOOKING.has(t.name))) continue;
      const toolName = name === "lara" ? safeName(t.name) : safeName(`${name}__${t.name}`);
      add({
        name: toolName,
        looks: name === "lara" && LOOKING.has(t.name),
        shown: name === "lara" ? t.name : `${name}: ${t.name}`,
        description: (t.description || t.title || t.name).slice(0, 4000),
        schema: t.inputSchema && t.inputSchema.type === "object" ? t.inputSchema : { type: "object", properties: {} },
        async exec(a) {
          const r = await conn.client.callTool({ name: t.name, arguments: a || {} }, undefined, { timeout: conn.timeout, signal: control.abort.signal, resetTimeoutOnProgress: true });
          const texts = [];
          const images = [];
          for (const c of r.content || []) {
            if (c.type === "text") texts.push(c.text);
            else if (c.type === "image") images.push({ data: c.data, mediaType: c.mimeType || "image/jpeg" });
            else if (c.type === "resource" && c.resource?.text) texts.push(c.resource.text);
          }
          if (!texts.length && r.structuredContent) texts.push(JSON.stringify(r.structuredContent));
          return { text: texts.join("\n") || (images.length ? "" : "Done."), images, ok: !r.isError };
        },
      });
    }
  }

  // Helpers (sub-agents): the main AI hands a self-contained task to a helper on the same model, with the same
  // tools (or only the looking ones); several can run at once. Each helper's steps show under its line in the chat.
  let subNo = 0;
  if (sdk.subAgent) {
    add({
      name: "agent",
      quiet: true,
      mainOnly: true,
      description:
        "Hand a self-contained task to a helper AI with the same tools, and get its final reply. Several agent calls in one step run at the same time, so use helpers for independent work in parallel (researching on the web, studying footage or files, preparing several assets) and for long searches that would fill your own memory. The helper sees only your prompt: include everything it needs (paths, ids, what to look for, what to return). role: general (all tools, the default) or explore (looking and reading only: files, web, Lara's inspect tools; it changes nothing).",
      schema: { type: "object", properties: { description: { type: "string", description: "A few words the person sees, like 'Research film grain looks'" }, prompt: { type: "string" }, role: { type: "string", enum: ["general", "explore"] } }, required: ["description", "prompt"] },
      async exec(a) {
        const role = a.role === "explore" ? "explore" : "general";
        const tag = `sub/h${String(++subNo).padStart(2, "0")}`;
        out({ kind: "subStart", agent: tag, task: String(a.description || "").slice(0, 120), role, background: false });
        const mine = tools.filter((t) => !t.mainOnly && (role === "general" || t.looks)).map((t) => wrap(t, tag));
        try {
          const reply = String((await sdk.subAgent({ prompt: String(a.prompt || ""), role, tools: mine, instructions: instructions(m, skills, "", { helper: role }) })) || "").trim();
          if (control.stopped) throw new Error("The person pressed Stop.");
          out({ kind: "subDone", agent: tag, ok: true, text: shortJson(reply, 400) });
          return { text: reply || "(The helper finished without a reply.)" };
        } catch (e) {
          out({ kind: "subDone", agent: tag, ok: false, text: plainError(e) });
          return { text: "The helper stopped: " + plainError(e), ok: false };
        }
      },
    });
  }

  // Each tool, wrapped: shown in the chat (under its helper's line when a helper called it), permission asked,
  // errors turned into answers the model can read.
  let callNo = 0;
  const wrap = (t, agent) => ({
    name: t.name,
    description: t.description,
    schema: t.schema,
    async run(args) {
      const id = `call_${++callNo}_${t.name}`;
      if (!t.quiet) out({ kind: "tool", id, name: t.shown || t.name, args, agent });
      let r;
      try {
        if (control.stopped) r = { text: "The person pressed Stop.", ok: false };
        else if (t.kind) {
          const may = await mayDo(t.kind, t.kind === "shell" ? (process.platform === "win32" ? "PowerShell" : "Bash") : t.name === "edit_file" ? "Edit" : "Write", t.kind === "shell" ? { command: args.command } : { file_path: resolve(args.path) });
          r = may.ok ? await t.exec(args || {}) : { text: may.why, ok: false };
        } else r = await t.exec(args || {});
      } catch (e) {
        r = { text: "Failed: " + plainError(e), ok: false };
      }
      r.ok = r.ok !== false;
      r.images = r.images || [];
      if (!t.quiet) out({ kind: "toolDone", id, ok: r.ok, note: r.ok ? "" : shortJson(r.text, 600), result: shortJson(r.text, 1500), agent });
      return r;
    },
  });
  const wrapped = tools.map((t) => wrap(t, undefined));
  return { tools: wrapped, skills, notes, close: async () => Promise.all(closers.map((c) => c())) };
}

function shell(command, cwd, seconds) {
  return new Promise((resolve) => {
    const win = process.platform === "win32";
    const child = win
      ? spawn("powershell.exe", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", command], { cwd, windowsHide: true })
      : spawn("bash", ["-lc", command], { cwd });
    let text = "";
    const take = (d) => {
      if (text.length < 60_000) text += d.toString();
    };
    child.stdout.on("data", take);
    child.stderr.on("data", take);
    const kill = () => {
      try {
        if (win) spawn("taskkill", ["/pid", String(child.pid), "/t", "/f"], { windowsHide: true });
        else child.kill("SIGKILL");
      } catch {}
    };
    const timer = setTimeout(() => {
      text += `\n[Stopped after ${seconds} s]`;
      kill();
    }, seconds * 1000);
    const onStop = () => kill();
    control.abort.signal.addEventListener("abort", onStop);
    child.on("close", (code) => {
      clearTimeout(timer);
      control.abort.signal.removeEventListener("abort", onStop);
      const body = text.length > 30_000 ? text.slice(0, 15_000) + "\n[… cut …]\n" + text.slice(-15_000) : text;
      resolve({ text: `${body.trim() || "(no output)"}\n[exit code ${code}]`, ok: code === 0 });
    });
    child.on("error", (e) => {
      clearTimeout(timer);
      resolve({ text: "Could not run the command: " + e.message, ok: false });
    });
  });
}

// ---------------------------------------------------------------------------------------------
// The instructions for models other than Claude: how this chat works, then Lara's own instructions
// (the same text Claude gets), then the skills.

export function instructions(m, skills, runnerNote, opts = {}) {
  const s = m.settings || {};
  const plan = s.permission === "plan";
  const win = process.platform === "win32";
  const helper = opts.helper;
  const opening = helper
    ? `You are a helper inside the Lara video editor's AI chat. The main AI editor gave you one task (the message below). Do it with your tools, then reply with what you found or did: the facts, file paths, ids and numbers the main AI needs. Only your final reply reaches it, and the person does not read it, so make it complete and plain. Do not ask questions; if something is missing, do what you can and say what was missing.${helper === "explore" ? " You are an explorer: look, read and search only; change nothing." : ""}`
    : `You are working through tools in the chat inside the Lara video editor. Keep working with your tools until the person's request is fully done, then reply briefly: what you did and anything they should check. If something is unclear and guessing would waste their time or money, ask one short question instead.`;
  const base = `${opening}

# How this chat works
- Tool names in this chat: Lara's editor tools have plain names (timeline_inspect, add_clip, render_frame, find_commands, run_command, run_commands...). An add-on's tools are named <add-on>__<tool>. Where Lara's instructions below say "mcp__lara__<name>", call <name>; "mcp__<add-on>__<tool>" is <add-on>__<tool>. The Skill tool is load_skill; TodoWrite is update_todos; Bash and PowerShell are the tool named shell (${win ? "PowerShell on Windows" : "bash"}); WebSearch is web_search; WebFetch is fetch_url; Task and Agent are the agent tool. run_command is Lara's editor command runner, not the shell.
- Files: read_file (also shows pictures), write_file, edit_file (exact text replacement), list_files (glob), search_files (regular expression). web_search searches the web for current information; fetch_url reads a page.
- Your working folder is ${m.cwd}. Keep what you make there (scripts, renders, downloads); relative paths start there.
- Pictures from tools (render_frame, read_file on a picture) arrive in a message right after the tool's answer. Look at them before you judge the result.
${helper ? "- You have no helpers of your own and no to-do list." : "- Helpers: the agent tool hands a self-contained task to a helper AI with your tools (role explore: looking and reading only). Several agent calls in one step run at the same time. The helper sees only your prompt, so give it everything it needs; its final reply is all you get back. Use helpers for independent work in parallel and for big searches; do small edits yourself, and check what a helper says it changed."}
- Some actions ask the person first (writing files, running commands). If they say no, do not try another way around; say what you needed and why.
${helper ? "" : "- Each message from the person ends with a system-reminder showing the editor as it was when they wrote. After that, trust your tools' answers.\n"}${plan ? "\n# Plan mode\nYou are in plan mode: look and plan, change nothing. Lara's looking tools and the file reading tools work; editing does not." + (helper ? "\n" : " When your plan is ready, call present_plan with it (steps, which tools, what the person will see) and stop.\n") : ""}${runnerNote || ""}`;
  const list = skills.length ? `\n\n# Skills you can load (load_skill)\n${skills.map((k) => `- ${k.name}: ${k.description}`).join("\n")}\n` : "";
  return `${base}\n\n${m.append || ""}${list}`;
}

/// What a runner asks its maker's search-enabled model for a web_search call.
export const searchPrompt = (q) =>
  `Search the web for: ${q}\n\nAnswer from what the pages say: the facts, numbers, dates and names that answer it, in a few short paragraphs or a list. Say when sources disagree or nothing relevant was found. Do not add anything the pages do not say.`;

/// The person's message text, with the earlier chat (from another model) in front when there is no saved session.
export function messageText(m) {
  return m.earlier ? `<system-reminder>\n[Earlier in this chat (answered by another AI model; you do not have its tool results)]\n${m.earlier}\n</system-reminder>\n\n${m.text}` : m.text;
}
