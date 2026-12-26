// The Gemini runner (ADK) without a Google key: a scripted model stands in for Gemini, everything else is real
// (ADK's loop and sessions, Lara's tools over MCP from lara-cli, the line protocol). Checks that the tools reach
// the model with their schemas, that a tool call runs in Lara and comes back, that pictures go with the answer that
// brought them, that the chat is saved and resumed, and that the done line has the session.
//   node tests/gemini-runner.test.mjs <lara-cli.exe> <video.mp4>
import { BaseLlm } from "@google/adk";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";

const [cli, video] = process.argv.slice(2);
if (!video) {
  console.error("Usage: node agent/tests/gemini-runner.test.mjs <lara-cli.exe> <video.mp4>");
  process.exit(2);
}
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "lara-gemini-"));
const project = path.join(tmp, "t.lara");
execFileSync(cli, [project, "add", video], { stdio: "ignore" });
fs.mkdirSync(path.join(tmp, "data", "claude", "skills", "demo"), { recursive: true });
fs.writeFileSync(path.join(tmp, "data", "claude", "skills", "demo", "SKILL.md"), "---\nname: demo\ndescription: A demo skill.\n---\nDo the demo.");

const seen = [];
class Scripted extends BaseLlm {
  constructor() {
    super({ model: "scripted" });
  }
  async *generateContentAsync(req) {
    seen.push(req);
    const parts = req.contents.flatMap((c) => c.parts || []);
    const answered = (name) => parts.some((p) => p.functionResponse?.name === name);
    const reply = (p) => ({ content: { role: "model", parts: [p] }, turnComplete: true, usageMetadata: { promptTokenCount: 100, candidatesTokenCount: 10 } });
    const said = parts.filter((p) => p.text).map((p) => p.text).join("\n");
    const result = (name) => JSON.stringify(parts.find((p) => p.functionResponse?.name === name)?.functionResponse?.response || "");
    if (said.includes("helper task")) {
      // The helper: searches the web, looks at the timeline, reports.
      if (!answered("web_search")) yield reply({ functionCall: { name: "web_search", args: { query: "film grain looks" } } });
      else if (!answered("timeline_inspect")) yield reply({ functionCall: { name: "timeline_inspect", args: {} } });
      else yield reply({ text: `helper report: search ${result("web_search").includes("example.com/grain") ? "had sources" : "had no sources"}, timeline ${result("timeline_inspect").length > 20 ? "seen" : "missing"}` });
    } else if (said.includes("third message")) {
      if (!answered("agent")) yield reply({ functionCall: { name: "agent", args: { description: "Research grain", prompt: "helper task: search the web and look at the timeline", role: "explore" } } });
      else yield reply({ text: "The helper said: " + result("agent") });
    } else if (said.includes("second message")) {
      yield reply({ text: said.includes("first message") ? "I remember the first message." : "I do not remember." });
    } else if (!answered("import_media")) {
      yield reply({ functionCall: { name: "import_media", args: { paths: [video] } } });
    } else if (!answered("add_clip")) {
      yield reply({ functionCall: { name: "add_clip", args: { media: Number(/media id (\d+)/.exec(JSON.stringify(parts))?.[1]) } } });
    } else if (!answered("render_frame")) {
      yield reply({ functionCall: { name: "render_frame", args: { times: [1], size: "small" } } });
    } else {
      const pic = req.contents.some((c) => c.parts?.some((p) => p.functionResponse?.name === "render_frame") && c.parts.some((p) => p.inlineData?.mimeType?.startsWith("image/")));
      yield { content: { role: "model", parts: [{ text: "thinking about it", thought: true }] }, partial: true };
      yield { content: { role: "model", parts: [{ text: pic ? "I can see the frame." : "No picture came back." }] }, partial: true };
      yield reply({ text: pic ? "I can see the frame." : "No picture came back." });
    }
  }
  async connect() {
    throw new Error("not used");
  }
}

const lines = [];
const write = process.stdout.write.bind(process.stdout);
process.stdout.write = (chunk) => {
  for (const l of String(chunk).split("\n").filter(Boolean)) lines.push(JSON.parse(l));
  return true;
};
const { runGemini } = await import("../lara-agent-gemini.mjs");
const ask = (text, resume) => ({
  type: "ask",
  text,
  resume,
  cwd: path.join(tmp, "work"),
  append: "# Lara\nYou are Lara. A {brace} stays as it is.",
  skills: ["demo"],
  mcpServers: { lara: { type: "stdio", command: cli, args: [project, "mcp"] } },
  protect: [path.join(tmp, "data")],
  allowInside: [path.join(tmp, "work")],
  settings: { model: "scripted", permission: "dont-ask", configDir: path.join(tmp, "data", "claude"), sessionsDir: path.join(tmp, "data", "ai-sessions", "gemini") },
});
fs.mkdirSync(path.join(tmp, "work"), { recursive: true });
try {
  await runGemini(ask("first message: put the video on the timeline and look at it"), new Scripted());
} catch (e) {
  process.stdout.write = write;
  throw e;
}
let done = lines.find((l) => l.kind === "done");
process.stdout.write = write;
const tools = lines.filter((l) => l.kind === "tool").map((l) => l.name);
assert.deepEqual(tools, ["import_media", "add_clip", "render_frame"], JSON.stringify(lines.slice(0, 20)));
assert.ok(lines.filter((l) => l.kind === "toolDone").every((l) => l.ok), JSON.stringify(lines.filter((l) => l.kind === "toolDone")));
assert.equal(done.error, null, done.error);
assert.equal(done.text, "I can see the frame.");
assert.ok(lines.some((l) => l.kind === "thinking"));
assert.ok(lines.some((l) => l.kind === "round" && l.n === 4));
// The model got Lara's tools with their schemas, the file tools and load_skill, and the instructions as written.
const decl = seen[0].config.tools.flatMap((t) => t.functionDeclarations || []);
const names = decl.map((d) => d.name);
for (const n of ["add_clip", "render_frame", "timeline_inspect", "read_file", "shell", "load_skill", "update_todos"]) assert.ok(names.includes(n), n + " missing from " + names);
assert.ok(decl.find((d) => d.name === "add_clip").parametersJsonSchema.properties.media);
const sys = JSON.stringify(seen[0].config.systemInstruction);
assert.ok(sys.includes("A {brace} stays as it is.") && sys.includes("- demo: A demo skill."), sys.slice(0, 300));
// The edit happened in the project.
const show = execFileSync(cli, [project, "show"], { encoding: "utf8" });
assert.ok(/"duration":\s*[1-9]/.test(show), "the clip is not on the timeline");

// Second turn, resumed: the model sees the first turn.
lines.length = 0;
process.stdout.write = (chunk) => {
  for (const l of String(chunk).split("\n").filter(Boolean)) lines.push(JSON.parse(l));
  return true;
};
await runGemini(ask("second message: what did I ask first?", done.session), new Scripted());
process.stdout.write = write;
const again = lines.find((l) => l.kind === "done");
assert.equal(again.session, done.session);
assert.equal(again.text, "I remember the first message.");

// Third turn: a helper (explore role) searches the web and looks at the timeline; its report comes back.
lines.length = 0;
seen.length = 0;
process.stdout.write = (chunk) => {
  for (const l of String(chunk).split("\n").filter(Boolean)) lines.push(JSON.parse(l));
  return true;
};
const searched = [];
await runGemini(ask("third message: research grain with a helper", done.session), new Scripted(), {
  search: async (q) => (searched.push(q), { text: "Grain is fine noise.", sources: [{ title: "Grain", url: "https://example.com/grain" }] }),
});
process.stdout.write = write;
const third = lines.find((l) => l.kind === "done");
assert.equal(third.error, null, third.error);
assert.ok(third.text.includes("helper report: search had sources, timeline seen"), third.text);
assert.deepEqual(searched, ["film grain looks"]);
const start = lines.find((l) => l.kind === "subStart");
assert.ok(start && start.role === "explore" && start.task === "Research grain", JSON.stringify(start));
assert.ok(lines.some((l) => l.kind === "subDone" && l.agent === start.agent && l.ok));
assert.deepEqual(lines.filter((l) => l.kind === "tool" && l.agent === start.agent).map((l) => l.name), ["web_search", "timeline_inspect"]);
// The main AI has the agent and web_search tools; the explorer only looks (no editing, shell, writing or helpers).
const mainDecl = seen.find((r) => JSON.stringify(r.config.systemInstruction).includes("Lara video editor. Keep working")).config.tools.flatMap((t) => t.functionDeclarations || []).map((d) => d.name);
assert.ok(mainDecl.includes("agent") && mainDecl.includes("web_search"), mainDecl.join(","));
const helperDecl = seen.find((r) => JSON.stringify(r.config.systemInstruction).includes("You are a helper")).config.tools.flatMap((t) => t.functionDeclarations || []).map((d) => d.name);
for (const n of ["add_clip", "shell", "write_file", "agent", "update_todos"]) assert.ok(!helperDecl.includes(n), n + " offered to the explorer");
for (const n of ["timeline_inspect", "web_search", "read_file", "render_frame"]) assert.ok(helperDecl.includes(n), n + " missing for the explorer");
fs.rmSync(tmp, { recursive: true, force: true });
console.log("gemini runner: ok");
