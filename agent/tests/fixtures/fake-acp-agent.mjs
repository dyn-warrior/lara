// A scripted ACP agent app for tests: asks to sign in once, opens and resumes sessions, and in a prompt streams a
// thought, a plan, a tool call that needs permission, reads a file through Lara, and answers.
import readline from "node:readline";
import fs from "node:fs";
const state = process.argv[2];
const st = fs.existsSync(state) ? JSON.parse(fs.readFileSync(state, "utf8")) : { signedIn: false, sessions: {}, calls: [] };
const save = () => fs.writeFileSync(state, JSON.stringify(st));
const send = (o) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...o }) + "\n");
let next = 1000;
const waiting = new Map();
const ask = (method, params) => new Promise((r) => { const id = next++; waiting.set(id, r); send({ id, method, params }); });
const update = (sessionId, u) => send({ method: "session/update", params: { sessionId, update: u } });
console.error("fake agent starting");
readline.createInterface({ input: process.stdin }).on("line", async (line) => {
  const m = JSON.parse(line);
  if (m.id !== undefined && !m.method) { waiting.get(m.id)?.(m); return; }
  st.calls.push({ method: m.method, params: m.params }); save();
  if (m.method === "initialize") return send({ id: m.id, result: { protocolVersion: 1, agentCapabilities: { loadSession: true, mcpCapabilities: { http: true }, promptCapabilities: { image: true } }, authMethods: [{ id: "oauth-personal", name: "Sign in with Google" }] } });
  if (m.method === "authenticate" && process.env.FAKE_AUTH_HANGS) return;
  if (m.method === "authenticate") { st.signedIn = true; save(); return send({ id: m.id, result: {} }); }
  if (m.method === "session/new") {
    if (!st.signedIn) return send({ id: m.id, error: { code: -32000, message: "Authentication required" } });
    const sid = "s" + Object.keys(st.sessions).length; st.sessions[sid] = 0; save();
    return send({ id: m.id, result: { sessionId: sid } });
  }
  if (m.method === "session/load") return send({ id: m.id, result: st.sessions[m.params.sessionId] !== undefined ? {} : null });
  if (m.method === "session/prompt") {
    const sid = m.params.sessionId;
    st.sessions[sid]++; save();
    update(sid, { sessionUpdate: "agent_thought_chunk", content: { type: "text", text: "Thinking about it." } });
    update(sid, { sessionUpdate: "plan", entries: [{ content: "Look at the timeline", status: "in_progress", priority: "high" }, { content: "Add a marker", status: "pending", priority: "medium" }] });
    update(sid, { sessionUpdate: "tool_call", toolCallId: "t1", title: "Write notes.txt", kind: "other", status: "pending", rawInput: { at: 2 } });
    const perm = await ask("session/request_permission", { sessionId: sid, toolCall: { toolCallId: "t1", title: "Write notes.txt", rawInput: { at: 2 } }, options: [{ optionId: "yes", name: "Allow", kind: "allow_once" }, { optionId: "no", name: "Reject", kind: "reject_once" }] });
    const allowed = perm.result?.outcome?.optionId === "yes";
    update(sid, { sessionUpdate: "tool_call_update", toolCallId: "t1", status: allowed ? "completed" : "failed", content: [{ type: "content", content: { type: "text", text: allowed ? "notes written" : "rejected" } }] });
    const read = await ask("fs/read_text_file", { sessionId: sid, path: process.argv[3] });
    update(sid, { sessionUpdate: "agent_message_chunk", content: { type: "text", text: `Done (turn ${st.sessions[sid]}). ` } });
    update(sid, { sessionUpdate: "agent_message_chunk", content: { type: "text", text: `The note says: ${read.result?.content}` } });
    return send({ id: m.id, result: { stopReason: "end_turn" } });
  }
  send({ id: m.id, error: { code: -32601, message: "no" } });
});
