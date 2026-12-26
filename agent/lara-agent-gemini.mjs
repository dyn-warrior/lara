// Lara's chat on Google's Gemini through the Agent Development Kit (ADK: its agent loop, function calling,
// streaming, saved sessions and history compaction), with the same tools, skills and rules as every other model
// (lara-common.mjs). Used with a Google AI Studio key. Same line protocol as lara-agent.mjs; one process per turn.
//
// settings: { key, model, effort, thinking, permission, configDir, sessionsDir }
import { LlmAgent, Runner, InMemoryRunner, BaseTool, Gemini, SqliteSessionService, StreamingMode, createRunConfig, setLogger, LogLevel } from "@google/adk";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { out, listen, control, makeTools, instructions, messageText, readPicture, newSessionId, sessionFile, readJson, writeJson, priceOf, costOf, plainError, searchPrompt } from "./lara-common.mjs";

// ADK's log goes to stderr (Lara keeps it in a log file); stdout carries only the chat's lines.
let logLevel = LogLevel.WARN;
const toStderr = (...a) => process.stderr.write(a.map((x) => (typeof x === "string" ? x : JSON.stringify(x))).join(" ") + "\n");
setLogger({
  log: (level, ...a) => level >= logLevel && toStderr(...a),
  debug: () => {},
  info: () => {},
  warn: (...a) => logLevel <= LogLevel.WARN && toStderr(...a),
  error: (...a) => toStderr(...a),
  setLogLevel: (l) => (logLevel = l),
  isLevelEnabled: (l) => l >= logLevel,
});
// Node's note that its SQLite module is new is not news to the person.
process.removeAllListeners("warning");

const APP = "lara";
const USER = "person";
// Gemini's thinking levels for Lara's effort settings.
const LEVEL = { low: "low", medium: "medium", high: "high", xhigh: "high", max: "high" };

/// One of Lara's tools as an ADK tool: its JSON schema goes to Gemini as it is.
class LaraTool extends BaseTool {
  constructor(t, pictures) {
    super({ name: t.name, description: t.description });
    this.t = t;
    this.pictures = pictures;
  }
  _getDeclaration() {
    return { name: this.t.name, description: this.t.description, parametersJsonSchema: this.t.schema };
  }
  async runAsync({ args }) {
    const r = await this.t.run(args && typeof args === "object" ? args : {});
    // ADK takes its own call ids off before the request goes out, so the pictures are found again by a tag in the
    // answer's text.
    let tag = "";
    if (r.images.length) {
      tag = `pictures-${this.pictures.size + 1}`;
      this.pictures.set(tag, r.images);
    }
    const text = r.text + (tag ? `
[${r.images.length} picture${r.images.length > 1 ? "s" : ""} attached: ${tag}]` : "");
    return r.ok ? { result: text || "Done." } : { error: text };
  }
}

/// Gemini's request callback: pictures from tools go with the answers that brought them (Gemini sees them beside
/// the function result). ADK takes its own call ids off before the request goes out, so they are found by tag.
function picturesInto(request, pictures) {
  if (!pictures.size) return;
  for (const c of request.contents || []) {
    const add = [];
    for (const p of c.parts || []) {
      const said = JSON.stringify(p.functionResponse?.response || "");
      for (const tag of said.match(/pictures-\d+/g) || []) {
        for (const pic of pictures.get(tag) || []) add.push({ inlineData: { mimeType: pic.mediaType, data: pic.data } });
      }
    }
    if (add.length && !c.parts.some((p) => p.inlineData)) c.parts.push(...add);
  }
}

const addUsage = (usage, u) => {
  if (!u) return;
  usage.input += u.promptTokenCount || 0;
  usage.output += (u.candidatesTokenCount || 0) + (u.thoughtsTokenCount || 0);
  usage.cached += u.cachedContentTokenCount || 0;
};

/// web_search on Google Search: a Gemini call grounded with the googleSearch tool (Google's own SDK, the one ADK
/// is built on), answering with the pages it used.
async function googleSearch(s, q, usage) {
  const { GoogleGenAI } = await import("@google/genai");
  const ai = new GoogleGenAI({ apiKey: s.key });
  const r = await ai.models.generateContent({
    model: s.model,
    contents: searchPrompt(q),
    config: { tools: [{ googleSearch: {} }], abortSignal: control.abort.signal },
  });
  addUsage(usage, r.usageMetadata);
  const g = r.candidates?.[0]?.groundingMetadata || {};
  const sources = (g.groundingChunks || []).map((c) => c.web).filter(Boolean).map((w) => ({ title: w.title || w.domain, url: w.uri }));
  return { text: r.text || "", sources };
}

/// A turn on Gemini. `model` is a ready ADK model (tests pass their own); otherwise Gemini with the person's key.
/// `opts.search` replaces Google Search (tests).
export async function runGemini(m, model, opts = {}) {
  const s = m.settings || {};
  const dir = s.sessionsDir;
  fs.mkdirSync(dir, { recursive: true });
  const sessions = new SqliteSessionService(path.join(dir, "gemini-chats.db"));
  await sessions.init?.();
  let id = m.resume && sessionFile(dir, m.resume) ? m.resume : null;
  let session = id ? await sessions.getSession({ appName: APP, userId: USER, sessionId: id }).catch(() => null) : null;
  if (!session) {
    id = newSessionId();
    session = await sessions.createSession({ appName: APP, userId: USER, sessionId: id });
  }
  // What the person allowed for the whole chat is kept beside the chat.
  const allowFile = sessionFile(dir, id, ".allow.json");
  const state = { allowed: readJson(allowFile, []) };
  const usage = { input: 0, output: 0, cached: 0 };
  const llm = model || new Gemini({ model: s.model, apiKey: s.key });
  const generateContentConfig = s.thinking === false ? {} : { thinkingConfig: { includeThoughts: true, thinkingLevel: LEVEL[s.effort] || "high" } };
  let helperNo = 0;
  const box = await makeTools(m, state, {
    search: opts.search || ((q) => googleSearch(s, q, usage)),
    // A helper: the same model in its own ADK agent (kept in memory for this turn), run to its final reply.
    async subAgent({ prompt, tools, instructions: helperInstructions }) {
      const pictures = new Map();
      const name = `helper_${++helperNo}`;
      const helper = new LlmAgent({
        name,
        description: "A helper doing one task for Lara's AI editor.",
        model: llm,
        instruction: () => helperInstructions,
        tools: tools.map((t) => new LaraTool(t, pictures)),
        generateContentConfig,
        beforeModelCallback: ({ request }) => {
          picturesInto(request, pictures);
          return undefined;
        },
      });
      const runner = new InMemoryRunner({ agent: helper, appName: APP });
      const sub = await runner.sessionService.createSession({ appName: APP, userId: USER });
      let reply = "";
      for await (const ev of runner.runAsync({ userId: USER, sessionId: sub.id, newMessage: { role: "user", parts: [{ text: prompt }] }, runConfig: createRunConfig({ maxLlmCalls: 200 }), abortSignal: control.abort.signal })) {
        if (ev.errorCode || ev.errorMessage) throw new Error(`${ev.errorCode || ""} ${ev.errorMessage || ""}`.trim());
        if (ev.partial || ev.author !== name) continue;
        const said = (ev.content?.parts || []).filter((p) => p.text && !p.thought).map((p) => p.text).join("");
        if (said) reply = said;
        addUsage(usage, ev.usageMetadata);
      }
      return reply;
    },
  });
  out({ kind: "session", id, model: s.model, mcp: Object.keys(m.mcpServers || {}).map((name) => ({ name, status: "connected" })), skills: box.skills.length });
  for (const n of box.notes) out({ kind: "notice", text: n });

  const pictures = new Map(); // tag -> pictures
  let round = 0;
  let text = "";
  const system = instructions(m, box.skills, "");
  const agent = new LlmAgent({
    name: "lara",
    description: "The AI editor inside the Lara video editor.",
    model: llm,
    // A function, so ADK does not read {braces} in the instructions as session values.
    instruction: () => system,
    tools: box.tools.map((t) => new LaraTool(t, pictures)),
    generateContentConfig,
    beforeModelCallback: ({ request }) => {
      out({ kind: "round", n: ++round });
      text = "";
      picturesInto(request, pictures);
      return undefined;
    },
  });
  const runner = new Runner({
    appName: APP,
    agent,
    sessionService: sessions,
    // Long chats: older turns are summarised by the same model, keeping the newest ones in full.
    eventsCompactionConfig: { compactionInterval: 12, overlapSize: 3 },
  });

  const parts = [{ text: messageText(m) }];
  for (const p of m.images || []) {
    try {
      const pic = readPicture(p);
      parts.push({ inlineData: { mimeType: pic.mediaType, data: pic.data } });
    } catch {}
  }

  let error = null;
  let last = "";
  try {
    const events = runner.runAsync({
      userId: USER,
      sessionId: id,
      newMessage: { role: "user", parts },
      runConfig: createRunConfig({ streamingMode: StreamingMode.SSE, maxLlmCalls: 400 }),
      abortSignal: control.abort.signal,
    });
    for await (const ev of events) {
      if (ev.errorCode || ev.errorMessage) {
        error = plainError(`${ev.errorCode || ""} ${ev.errorMessage || ""}`.trim());
        continue;
      }
      const evParts = ev.content?.parts || [];
      if (ev.partial) {
        for (const p of evParts) {
          if (!p.text) continue;
          if (p.thought) out({ kind: "thinking", text: p.text });
          else {
            text += p.text;
            out({ kind: "text", text: p.text });
          }
        }
      } else if (ev.author === "lara") {
        const said = evParts.filter((p) => p.text && !p.thought).map((p) => p.text).join("");
        if (said) last = said;
        addUsage(usage, ev.usageMetadata);
      }
      if (state.planned) break;
    }
  } catch (e) {
    error = control.stopped ? "Stopped." : plainError(e);
  }
  if (control.stopped && !state.planned) error = "Stopped.";
  try {
    if (allowFile) writeJson(allowFile, state.allowed || []);
  } catch {}
  await box.close().catch(() => {});
  await sessions.close?.().catch(() => {});
  const price = await priceOf("google/" + String(s.model || "").replace(/^models\//, ""), s.configDir ? path.join(s.configDir, "..") : ".");
  out({ kind: "done", text: last || text, error, cost: costOf(price, usage), turns: round, session: id, usage: { input_tokens: usage.input, output_tokens: usage.output, cache_read_input_tokens: usage.cached } });
}

if (process.argv[1] && path.resolve(process.argv[1]).toLowerCase() === fileURLToPath(import.meta.url).toLowerCase()) {
  listen((m) => runGemini(m));
}
