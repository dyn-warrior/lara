// The agent-app runner (ACP) against a scripted agent app: sign-in on first use, Lara's MCP server handed over,
// the person asked before the app's tool runs, files read through Lara (Lara's own folders refused), the session
// resumed on the next turn, and the line protocol's events.   node tests/acp-runner.test.mjs
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "lara-acp-"));
const state = path.join(tmp, "agent-state.json");
const note = path.join(tmp, "note.txt");
fs.writeFileSync(note, "keep it short");
const protectedDir = path.join(tmp, "lara-data");
fs.mkdirSync(protectedDir);

function turn(resume, allow, more = {}, during) {
  return new Promise((resolve) => {
    const p = spawn(process.execPath, [path.join(here, "..", "lara-agent-acp.mjs")], { stdio: ["pipe", "pipe", "inherit"] });
    const events = [];
    let buf = "";
    p.stdout.on("data", (d) => {
      buf += d;
      let i;
      while ((i = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, i);
        buf = buf.slice(i + 1);
        if (!line.trim()) continue;
        const e = JSON.parse(line);
        events.push(e);
        during?.(e, p);
        if (e.kind === "permission") p.stdin.write(JSON.stringify({ type: "permission_answer", id: e.id, allow }) + "\n");
      }
    });
    p.on("exit", () => resolve(events));
    p.stdin.write(JSON.stringify({
      ...more, type: "ask", text: "Add a marker at 2 s", cwd: tmp, resume, append: "You are inside Lara.",
      mcpServers: { lara: { type: "http", url: "http://127.0.0.1:9877/mcp", headers: { Authorization: "Bearer t" } } },
      protect: [protectedDir], allowInside: [],
      settings: { agent: "gemini", permission: "ask", sessionsDir: path.join(tmp, "sessions"), command: [process.execPath, path.join(here, "fixtures", "fake-acp-agent.mjs"), state, note] },
    }) + "\n");
  });
}

// A chat turn without a sign-in says so and opens nothing.
const refused = await turn(null, true);
assert.ok(refused.at(-1).signedOut && refused.at(-1).error.includes("in Settings"), JSON.stringify(refused.at(-1)));
assert.ok(!JSON.parse(fs.readFileSync(state, "utf8")).calls.some((c) => c.method === "authenticate"), "a chat turn never starts a sign-in");
// Stop ends a sign-in that is waiting for the browser.
process.env.FAKE_AUTH_HANGS = "1";
const t0 = Date.now();
const stopped = await turn(null, true, { connect: true }, (e, p) => e.kind === "signin" && p.stdin.write(JSON.stringify({ type: "stop" }) + "\n"));
assert.equal(stopped.at(-1).error, "Stopped.");
assert.ok(Date.now() - t0 < 6000, "stops at once");
delete process.env.FAKE_AUTH_HANGS;
// Connecting signs in and proves it by opening a session; connecting again needs no sign-in.
const connected = await turn(null, true, { connect: true });
assert.ok(connected.some((e) => e.kind === "signin") && connected.at(-1).error === undefined, JSON.stringify(connected));
const again = await turn(null, true, { connect: true });
assert.ok(!again.some((e) => e.kind === "signin") && again.at(-1).text === "Gemini is connected.");
{ const st = JSON.parse(fs.readFileSync(state, "utf8")); fs.writeFileSync(state, JSON.stringify({ ...st, sessions: {}, calls: [] })); }

const first = await turn(null, true);
const kinds = first.map((e) => e.kind);
assert.ok(!kinds.includes("signin"));
const session = first.find((e) => e.kind === "session");
assert.equal(session.model, "Gemini");
assert.deepEqual(session.mcp, [{ name: "lara", status: "connected" }]);
assert.ok(first.some((e) => e.kind === "thinking"));
assert.ok(first.some((e) => e.kind === "todo" && e.items[0].status === "doing"));
assert.ok(first.some((e) => e.kind === "tool" && e.name === "Write notes.txt"));
assert.ok(first.some((e) => e.kind === "toolDone" && e.ok && e.result === "notes written"));
const done = first.at(-1);
assert.equal(done.kind, "done");
assert.equal(done.error, undefined, done.error);
assert.equal(done.text, "Done (turn 1). The note says: keep it short");
const calls = JSON.parse(fs.readFileSync(state, "utf8")).calls;
const created = calls.find((c) => c.method === "session/new" && c.params.mcpServers?.length);
assert.deepEqual(created.params.mcpServers, [{ type: "http", name: "lara", url: "http://127.0.0.1:9877/mcp", headers: [{ name: "Authorization", value: "Bearer t" }] }]);
const prompt = calls.find((c) => c.method === "session/prompt");
assert.ok(prompt.params.prompt[0].text.startsWith("You are inside Lara."), "Lara's guidance goes with the first message");

// The next turn resumes the same session, and a refused tool is reported as failed.
const second = await turn(done.session, false);
const calls2 = JSON.parse(fs.readFileSync(state, "utf8")).calls;
assert.ok(calls2.some((c) => c.method === "session/load" && c.params.sessionId === "s0"));
assert.equal(calls2.filter((c) => c.method === "session/new").length, 1, "no new session on the second turn");
assert.ok(second.some((e) => e.kind === "toolDone" && !e.ok));
assert.equal(second.at(-1).text, "Done (turn 2). The note says: keep it short");
assert.ok(!second.some((e) => e.kind === "notice"), "no sign-in the second time");
assert.ok(!calls2.filter((c) => c.method === "session/prompt")[1].params.prompt[0].text.startsWith("You are inside Lara."), "guidance only once");

fs.rmSync(tmp, { recursive: true, force: true });
console.log("acp runner: ok");
{
  const { acpServers, laraTool } = await import("../lara-agent-acp.mjs");
  const lara = { lara: { type: "http", url: "http://127.0.0.1:9877/mcp", headers: {} } };
  assert.equal(laraTool("Run mcp_lara_add_marker"), "add_marker");
  assert.equal(laraTool("lara: add_marker"), "add_marker");
  assert.equal(laraTool("mcp.lara.add_marker"), "add_marker");
  assert.equal(laraTool("rm -rf x && mcp_lara_add_marker"), null, "only a call that is exactly Lara's tool");
  assert.deepEqual(acpServers(lara, false, { command: "lara-cli", args: ["mcp"], env: { A: "1" } }), [{ name: "lara", command: "lara-cli", args: ["mcp"], env: [{ name: "A", value: "1" }] }], "an app without HTTP servers still gets Lara's tools");
}
