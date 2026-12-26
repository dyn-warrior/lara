// Another company's agent app inside Lara's chat: Google's Antigravity CLI (`agy acp`, the person's Google account)
// or Codex (its ACP adapter, the person's ChatGPT plan), signed in with the person's own account,
// spoken to over the Agent Client Protocol (newline-delimited JSON-RPC on the app's stdin and stdout). The app gets
// Lara's tools through Lara's MCP server, so it edits the open project like Lara AI does. Same line protocol as the
// other runners; one process per turn (the app's session is resumed when it supports that).
//
// Signing in happens only when Lara's settings ask for it (`connect: true`: start, sign in if needed, open a session,
// done). A chat turn never opens a sign-in page by itself; it says that the sign-in has ended.
//
// settings: { agent: "gemini" | "codex", permission, sessionsDir, command: [program, ...args] }
import { spawn, spawnSync } from "node:child_process";
import readline from "node:readline";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { out, listen, control, messageText, plainError, newSessionId, sessionFile, readJson, writeJson } from "./lara-common.mjs";

export const AGENTS = {
  gemini: { name: "Gemini", account: "Google", signIn: /^oauth-personal$/ },
  codex: { name: "ChatGPT", account: "ChatGPT", signIn: /chat-?gpt/i },
};

const SIGN_IN_MINUTES = 5;
const signedOut = (e) => e?.code === -32000 || /auth(entication)? required|not (logged|signed) in|unauthenticated|please (log|sign) in/i.test(String(e?.message || ""));

/// Ends the app and everything it started (on Windows a launcher's children outlive it otherwise).
function endTree(child) {
  try {
    child.stdin.end();
  } catch {}
  if (process.platform === "win32" && child.pid && child.exitCode === null) spawnSync("taskkill", ["/T", "/F", "/PID", String(child.pid)], { windowsHide: true, stdio: "ignore" });
  try {
    child.kill();
  } catch {}
}

/// JSON-RPC 2.0 over a child's stdio, one message per line.
export class Rpc {
  constructor(child) {
    this.child = child;
    this.next = 1;
    this.pending = new Map();
    this.requests = new Map();
    this.notes = new Map();
    this.closed = false;
    readline.createInterface({ input: child.stdout }).on("line", (line) => this.#take(line));
    child.on("exit", (code) => this.fail(new Error("The app stopped unexpectedly.")));
  }
  fail(error) {
    this.closed = true;
    for (const p of this.pending.values()) p.reject(error);
    this.pending.clear();
  }
  #send(o) {
    if (!this.closed) this.child.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...o }) + "\n");
  }
  request(method, params) {
    if (this.closed) return Promise.reject(new Error("The app stopped unexpectedly."));
    const id = this.next++;
    this.#send({ id, method, params });
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }));
  }
  notify(method, params) {
    this.#send({ method, params });
  }
  onRequest(method, fn) {
    this.requests.set(method, fn);
  }
  onNotification(method, fn) {
    this.notes.set(method, fn);
  }
  async #take(line) {
    let m;
    try {
      m = JSON.parse(line);
    } catch {
      return; // the app's own logging
    }
    if (m.id !== undefined && !m.method) {
      const p = this.pending.get(m.id);
      if (!p) return;
      this.pending.delete(m.id);
      if (m.error) {
        const e = new Error(m.error.message || "The agent app refused.");
        e.code = m.error.code;
        e.data = m.error.data;
        p.reject(e);
      } else p.resolve(m.result);
    } else if (m.method && m.id !== undefined) {
      const fn = this.requests.get(m.method);
      if (!fn) return this.#send({ id: m.id, error: { code: -32601, message: `Lara does not handle ${m.method}.` } });
      try {
        this.#send({ id: m.id, result: (await fn(m.params || {})) ?? null });
      } catch (e) {
        this.#send({ id: m.id, error: { code: -32603, message: String(e?.message || e) } });
      }
    } else if (m.method) {
      this.notes.get(m.method)?.(m.params || {});
    }
  }
}

/// Lara's MCP servers in ACP's form (headers and env as name/value lists). An app that does not take HTTP servers gets
/// Lara's own tools through `bridge`, a small program that passes them on over stdio.
export function acpServers(servers, http, bridge) {
  const list = [];
  for (const [name, s] of Object.entries(servers || {})) {
    const pairs = (o) => Object.entries(o || {}).map(([k, v]) => ({ name: k, value: String(v) }));
    if (s.type === "http" && http) list.push({ type: "http", name, url: s.url, headers: pairs(s.headers) });
    else if (name === "lara" && bridge?.command) list.push({ name, command: bridge.command, args: bridge.args || [], env: pairs(bridge.env) });
    else if (s.command) list.push({ name, command: s.command, args: s.args || [], env: pairs(s.env) });
  }
  return list;
}

/// The name of one of Lara's own tools, from how an app titles the call ("Run mcp_lara_add_marker", "lara: add_marker").
export const laraTool = (title) => /^(?:run |tool: )?(?:mcp__lara__|mcp_lara_|(?:mcp[./:])?lara[:./] ?)([a-z0-9_]+)$/i.exec(String(title || "").trim())?.[1] || null;

const norm = (p) => path.resolve(String(p || "")).replace(/\\/g, "/").toLowerCase();
const under = (p, d) => p === d || p.startsWith(d.endsWith("/") ? d : d + "/");

/// Runs one turn against an agent app process. `spawnApp` makes the process (tests give a scripted one).
export async function runTurn(m, spawnApp) {
  const s = m.settings || {};
  const app = AGENTS[s.agent] || AGENTS.gemini;
  const dir = s.sessionsDir;
  const id = m.resume && fs.existsSync(sessionFile(dir, m.resume)) ? m.resume : newSessionId();
  const file = sessionFile(dir, id);
  const saved = readJson(file, {});
  const protect = (m.protect || []).map(norm);
  const allowInside = (m.allowInside || []).map(norm);
  const offLimits = (p) => protect.some((d) => under(norm(p), d)) && !allowInside.some((d) => under(norm(p), d));

  const override = process.env.LARA_ACP_COMMAND ? JSON.parse(process.env.LARA_ACP_COMMAND) : null;
  const command = override || s.command;
  if (!command?.length) return out({ kind: "done", text: "", error: `${app.name} is not installed. Connect it in Settings.`, signedOut: true });
  const child = spawnApp(command, m.cwd);
  let stderr = "";
  child.stderr?.on("data", (d) => (stderr = (stderr + d).slice(-4000)));
  const rpc = new Rpc(child);
  child.on("error", (e) => rpc.fail(e));
  child.stdin.on("error", () => {});
  // Stop works at every moment, also while the app starts or waits for a sign-in in the browser.
  let abandon;
  const abandoned = new Promise((_, reject) => (abandon = reject));
  abandoned.catch(() => {});
  const onStop = () => {
    if (sessionId && prompting) rpc.notify("session/cancel", { sessionId });
    setTimeout(() => abandon(new Error("Stopped.")), prompting ? 3000 : 0);
  };
  let prompting = false;
  control.abort.signal.addEventListener("abort", onStop, { once: true });
  const call = (method, params) => Promise.race([rpc.request(method, params), abandoned]);
  let sessionId = m.connect ? undefined : saved.acp;
  let text = "";
  const tools = new Map();

  rpc.onNotification("session/update", ({ update: u }) => {
    if (!u || !prompting) return; // reopening a session replays its earlier messages
    const chunk = u.content?.type === "text" ? u.content.text : "";
    switch (u.sessionUpdate) {
      case "agent_message_chunk":
        if (chunk) {
          text += chunk;
          out({ kind: "text", text: chunk });
        }
        break;
      case "agent_thought_chunk":
        if (chunk) out({ kind: "thinking", text: chunk });
        break;
      case "tool_call":
        tools.set(u.toolCallId, u.title || u.kind || "tool");
        out({ kind: "tool", id: u.toolCallId, name: laraTool(u.title) || u.title || u.kind || "tool", args: u.rawInput ?? {} });
        if (u.status === "completed" || u.status === "failed") out({ kind: "toolDone", id: u.toolCallId, ok: u.status === "completed", note: "", result: "" });
        break;
      case "tool_call_update":
        if (u.status === "completed" || u.status === "failed") {
          const result = (u.content || []).map((c) => (c.content?.type === "text" ? c.content.text : "")).join("\n").slice(0, 1500);
          out({ kind: "toolDone", id: u.toolCallId, ok: u.status === "completed", note: u.status === "failed" ? result.slice(0, 600) : "", result });
        }
        break;
      case "plan":
        out({ kind: "todo", items: (u.entries || []).map((e) => ({ text: e.content, status: e.status === "completed" ? "done" : e.status === "in_progress" ? "doing" : "todo" })) });
        break;
    }
  });

  rpc.onRequest("session/request_permission", async ({ toolCall, options }) => {
    const pick = (kinds) => (options || []).find((o) => kinds.includes(o.kind));
    if (control.stopped) return { outcome: { outcome: "cancelled" } };
    // Lara's own edits need no asking: each is one undo step, and Lara asks by itself before anything that costs money.
    // Some apps only point at the call they announced before, so its title is looked up.
    const title = laraTool(toolCall?.title) ? toolCall.title : tools.get(toolCall?.toolCallId) || toolCall?.title;
    const own = laraTool(title) && s.permission !== "plan";
    if (own || s.permission === "dont-ask" || s.permission === "full-access") return { outcome: { outcome: "selected", optionId: (pick(["allow_once", "allow_always"]) || options[0]).optionId } };
    const qid = control.nextId++;
    out({ kind: "permission", id: qid, tool: title || "the agent app's tool", input: toolCall?.rawInput ?? {} });
    const answer = await new Promise((resolve) => control.waiting.set(qid, resolve));
    const o = answer.allow ? pick(["allow_once", "allow_always"]) : pick(["reject_once", "reject_always"]);
    return o ? { outcome: { outcome: "selected", optionId: o.optionId } } : { outcome: { outcome: "cancelled" } };
  });
  rpc.onRequest("fs/read_text_file", async ({ path: p, line, limit }) => {
    if (offLimits(p)) throw new Error("That file belongs to Lara itself.");
    let content = fs.readFileSync(p, "utf8");
    if (line || limit) {
      const lines = content.split("\n");
      const from = Math.max(0, (line || 1) - 1);
      content = lines.slice(from, limit ? from + limit : undefined).join("\n");
    }
    return { content };
  });
  rpc.onRequest("fs/write_text_file", async ({ path: p, content }) => {
    if (offLimits(p)) throw new Error("That file belongs to Lara itself.");
    fs.mkdirSync(path.dirname(p), { recursive: true });
    fs.writeFileSync(p, content);
    return null;
  });

  let error;
  let needsSignIn = false;
  try {
    const init = await call("initialize", {
      protocolVersion: 1,
      clientCapabilities: { fs: { readTextFile: true, writeTextFile: true }, terminal: false },
      clientInfo: { name: "Lara", title: "Lara", version: "0.1.0" },
    });
    const caps = init?.agentCapabilities || {};
    const servers = acpServers(m.mcpServers, !!caps.mcpCapabilities?.http, s.bridge);
    // For claude-agent.log: what the app is and can do (no sign-in details).
    console.error(`${app.name}: ${JSON.stringify({ info: init?.agentInfo, caps, auth: (init?.authMethods || []).map((x) => x.id), servers: servers.map((x) => [x.name, x.type || "stdio", x.url || x.command]) })}`);
    const open = async () => {
      if (sessionId && caps.loadSession) {
        try {
          await call("session/load", { sessionId, cwd: m.cwd, mcpServers: servers });
          return false;
        } catch {}
      }
      const r = await call("session/new", { cwd: m.cwd, mcpServers: servers });
      sessionId = r.sessionId;
      return true;
    };
    let fresh;
    try {
      fresh = await open();
    } catch (e) {
      if (!m.connect || !signedOut(e)) throw e;
      const methods = init?.authMethods || [];
      const method = methods.find((x) => app.signIn.test(x.id)) || methods.find((x) => app.signIn.test(x.name || ""));
      if (!method) throw new Error(`${app.name} did not offer a sign-in with your ${app.account} account. Update it and try again.`);
      out({ kind: "signin", text: `Finish signing in to your ${app.account} account in the browser window that opened.` });
      let timer;
      const late = new Promise((_, reject) => (timer = setTimeout(() => reject(new Error("The sign-in was not finished in time. Press Connect to try again.")), SIGN_IN_MINUTES * 60000)));
      try {
        await Promise.race([call("authenticate", { methodId: method.id }), late]);
      } finally {
        clearTimeout(timer);
      }
      fresh = await open();
    }
    if (m.connect) {
      endTree(child);
      return out({ kind: "done", text: `${app.name} is connected.`, turns: 0 });
    }
    out({ kind: "session", id, model: app.name, mcp: servers.map((x) => ({ name: x.name, status: "connected" })), skills: 0 });
    // In the person's own plan, pictures cost them nothing extra: the agent makes them without asking.
    const plan = `\n\n## Pictures in this chat\nYou run on the person's own ${app.name} plan. When a piece needs pictures (motion graphics, backgrounds, illustrations, first frames), make them with your own built-in image generation when you have it, without asking: it is part of their plan. Save them in your working folder and bring them in with import_media. Lara's generate_image and generate_video are paid with the person's API key and Lara asks them first.`;
    const words = (fresh && m.append ? `${m.append}${plan}\n\n` : "") + messageText(m);
    const prompt = [{ type: "text", text: words }];
    if (init?.agentCapabilities?.promptCapabilities?.image) {
      for (const p of m.images || []) {
        try {
          const ext = path.extname(p).slice(1).toLowerCase();
          prompt.push({ type: "image", mimeType: ext === "png" ? "image/png" : ext === "webp" ? "image/webp" : "image/jpeg", data: fs.readFileSync(p).toString("base64") });
        } catch {}
      }
    }
    prompting = true;
    const r = await call("session/prompt", { sessionId, prompt });
    if (r?.stopReason === "refusal") error = `${app.name} declined the request.`;
    writeJson(file, { acp: sessionId, agent: s.agent });
  } catch (e) {
    needsSignIn = signedOut(e);
    if (control.stopped) error = "Stopped.";
    else if (needsSignIn) error = `Your ${app.account} sign-in has ended. Connect ${app.name} again in Settings.`;
    else {
      const why = plainError(e);
      const said = stderr.split("\n").map((l) => l.trim()).filter((l) => l && !/^at |^Node\.js v|^\^+$|^[{}]/.test(l)).slice(-2).join("\n").slice(-300);
      error = /ENOENT|not recognized|spawn/i.test(why) ? `${app.name} could not start. Connect it again in Settings.` : why.replace(/^The app /, `${app.name} `) + (said && !why.includes(said) ? `\n${said}` : "");
    }
  }
  if (stderr.trim()) console.error(stderr.trim().slice(-1500));
  endTree(child);
  out({ kind: "done", text, error, turns: 1, session: id, signedOut: needsSignIn });
}

// Run by Lara. Lara gives the program's full path; a bare name is found through the shell on Windows.
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  listen((m) =>
    runTurn(m, (command, cwd) =>
      spawn(command[0], command.slice(1), {
        cwd: cwd && fs.existsSync(cwd) ? cwd : undefined,
        stdio: ["pipe", "pipe", "pipe"],
        // A bare name (npx, gemini) is found through the shell on Windows (.cmd launchers); a full path runs directly.
        shell: process.platform === "win32" && !/[\\/]/.test(command[0]),
        windowsHide: true,
      }),
    ),
  );
}
