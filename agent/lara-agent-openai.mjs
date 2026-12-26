// Lara's chat on OpenAI's models through the OpenAI Agents SDK (its agent loop, tool calling and streaming), with
// the same tools, skills and rules as every other model (lara-common.mjs). Also runs other models offered through
// OpenRouter's OpenAI-compatible API. Same line protocol as lara-agent.mjs; one process per turn.
//
// settings: { key, baseUrl, model, api: "responses" | "chat", effort, permission, configDir, sessionsDir }
import { Agent, run, tool, setTracingDisabled, OpenAIChatCompletionsModel, OpenAIResponsesModel } from "@openai/agents";
import OpenAI from "openai";
import fs from "node:fs";
import { out, listen, control, makeTools, instructions, messageText, readPicture, newSessionId, sessionFile, readJson, writeJson, priceOf, costOf, plainError, searchPrompt } from "./lara-common.mjs";

setTracingDisabled(true);

const EFFORT = { low: "low", medium: "medium", high: "high", xhigh: "xhigh", max: "xhigh" };

// A saved chat larger than this keeps its newest part and drops old pictures, so it still fits.
const MAX_SAVED = 4_000_000;

function trimHistory(items) {
  let size = JSON.stringify(items).length;
  if (size <= MAX_SAVED) return items;
  // Old pictures go first (the newest ten messages keep theirs).
  const keep = Math.max(0, items.length - 10);
  items = items.map((it, i) => {
    if (i >= keep || !Array.isArray(it.content)) return it;
    return { ...it, content: it.content.map((c) => (c.type === "input_image" ? { type: "input_text", text: "[a picture shown earlier]" } : c)) };
  });
  size = JSON.stringify(items).length;
  // Then the oldest turns, starting at a message from the person so calls and their results stay together.
  while (size > MAX_SAVED && items.length > 4) {
    let cut = items.findIndex((it, i) => i > 0 && it.role === "user");
    if (cut <= 0) break;
    items = items.slice(cut);
    size = JSON.stringify(items).length;
  }
  return items;
}

listen(async (m) => {
  const s = m.settings || {};
  const dir = s.sessionsDir;
  const id = m.resume && sessionFile(dir, m.resume) && fs.existsSync(sessionFile(dir, m.resume)) ? m.resume : newSessionId();
  const file = sessionFile(dir, id);
  const saved = readJson(file, { items: [], allowed: [] });
  const session = { allowed: saved.allowed || [] };
  const client = new OpenAI({ apiKey: s.key, baseURL: s.baseUrl || undefined, defaultHeaders: s.baseUrl?.includes("openrouter") ? { "HTTP-Referer": "https://laravdit.xyz", "X-Title": "Lara" } : undefined });
  const model = s.api === "responses" ? new OpenAIResponsesModel(client, s.model) : new OpenAIChatCompletionsModel(client, s.model);
  const modelSettings = { reasoning: s.thinking === false ? undefined : { effort: EFFORT[s.effort] || "high" }, parallelToolCalls: true };
  // Tokens of every model call in this turn (the main AI, its helpers, web searches), and costs a service reports
  // itself (OpenRouter's search fee).
  const usage = { input: 0, output: 0, cached: 0, extra: 0 };
  const count = (responses) => {
    for (const r of responses || []) {
      usage.input += r.usage?.inputTokens || 0;
      usage.output += r.usage?.outputTokens || 0;
      for (const d of [].concat(r.usage?.inputTokensDetails || [])) usage.cached += d?.cached_tokens || 0;
    }
  };

  const box = await makeTools(m, session, {
    search: (q) => search(client, s, q, usage),
    // A helper: the same model in a new agent with the tools it was given, run to its final reply.
    async subAgent({ prompt, tools, instructions: helperInstructions }) {
      const pictures = new Map();
      const helper = new Agent({ name: "Lara helper", instructions: helperInstructions, model, tools: sdkTools(tools, pictures), modelSettings });
      const r = await run(helper, [{ role: "user", content: [{ type: "input_text", text: prompt }] }], { maxTurns: 150, signal: control.abort.signal, callModelInputFilter: withPictures(pictures) });
      count(r.rawResponses);
      return typeof r.finalOutput === "string" ? r.finalOutput : JSON.stringify(r.finalOutput ?? "");
    },
  });
  out({ kind: "session", id, model: s.model, mcp: Object.keys(m.mcpServers || {}).map((name) => ({ name, status: "connected" })), skills: box.skills.length });
  for (const n of box.notes) out({ kind: "notice", text: n });

  const pictures = new Map(); // call id -> [{data, mediaType}]
  const agent = new Agent({
    name: "Lara",
    instructions: instructions(m, box.skills, ""),
    model,
    tools: sdkTools(box.tools, pictures),
    modelSettings,
  });

  const content = [{ type: "input_text", text: messageText(m) }];
  for (const p of m.images || []) {
    try {
      const pic = readPicture(p);
      content.push({ type: "input_image", image: `data:${pic.mediaType};base64,${pic.data}` });
    } catch {}
  }
  const input = [...(saved.items || []), { role: "user", content }];

  let text = "";
  let round = 0;
  let error = null;
  let result = null;
  try {
    result = await run(agent, input, { stream: true, maxTurns: 300, signal: control.abort.signal, callModelInputFilter: withPictures(pictures) });
    for await (const ev of result) {
      if (ev.type === "raw_model_stream_event") {
        const d = ev.data;
        if (d.type === "response_started") {
          out({ kind: "round", n: ++round });
          text = "";
        } else if (d.type === "output_text_delta") {
          text += d.delta;
          out({ kind: "text", text: d.delta });
        }
      } else if (ev.type === "run_item_stream_event" && ev.name === "reasoning_item_created") {
        const r = ev.item?.rawItem;
        const t = (r?.rawContent || r?.content || []).map((c) => c.text || "").join("");
        if (t) out({ kind: "thinking", text: t });
      }
      if (session.planned) break;
    }
    await result.completed.catch(() => {});
    if (result.error && !session.planned) error = plainError(result.error);
  } catch (e) {
    error = control.stopped ? "Stopped." : plainError(e);
  }
  if (control.stopped && !session.planned) error = "Stopped.";

  // Save the chat (even after Stop, what happened so far is kept).
  let history = null;
  try {
    history = result?.history;
  } catch {}
  try {
    writeJson(file, { model: s.model, items: history && history.length ? trimHistory(history) : saved.items || [], allowed: session.allowed });
  } catch (e) {
    out({ kind: "notice", text: "Lara could not save this chat for the next message: " + plainError(e) });
  }

  // Tokens and cost.
  count(result?.rawResponses);
  const price = await priceOf(s.model, s.configDir ? s.configDir + "/.." : ".");
  await box.close().catch(() => {});
  const final = result && !error ? (typeof result.finalOutput === "string" ? result.finalOutput : text) : text;
  const tokens = costOf(price, usage);
  out({ kind: "done", text: final || text, error, cost: tokens === undefined && !usage.extra ? undefined : (tokens || 0) + usage.extra, turns: round, session: id, usage: { input_tokens: usage.input, output_tokens: usage.output, cache_read_input_tokens: usage.cached } });
});

/// Lara's tools as the SDK's function tools. Pictures a tool brings are kept by call id for `withPictures`.
function sdkTools(list, pictures) {
  return list.map((t) =>
    tool({
      name: t.name,
      description: t.description,
      parameters: { ...t.schema, additionalProperties: t.schema.additionalProperties ?? true },
      strict: false,
      async execute(input, _ctx, details) {
        const r = await t.run(input && typeof input === "object" ? input : {});
        if (r.images.length && details?.toolCall?.callId) pictures.set(details.toolCall.callId, r.images);
        const text = r.text + (r.images.length ? `\n[${r.images.length} picture${r.images.length > 1 ? "s" : ""} attached in the next message]` : "");
        return r.ok ? text || "Done." : "Error: " + text;
      },
    }),
  );
}

/// Pictures from tools: Chat Completions cannot carry them in a tool's answer, so they ride in a message from the
/// person right after the answers (for every model call of the agent).
function withPictures(pictures) {
  return ({ modelData }) => {
    if (!pictures.size) return modelData;
    const input = [];
    const items = modelData.input;
    for (let i = 0; i < items.length; i++) {
      input.push(items[i]);
      const it = items[i];
      if (it.type !== "function_call_result") continue;
      // After the last of a run of answers, add the pictures of all of them.
      const next = items[i + 1];
      if (next && next.type === "function_call_result") continue;
      let j = i;
      const pics = [];
      while (j >= 0 && items[j].type === "function_call_result") {
        pics.unshift(...(pictures.get(items[j].callId) || []));
        j--;
      }
      if (pics.length) input.push({ role: "user", content: [{ type: "input_text", text: "[The pictures from the tool answers above]" }, ...pics.map((p) => ({ type: "input_image", image: `data:${p.mediaType};base64,${p.data}` }))] });
    }
    return { ...modelData, input };
  };
}

/// web_search on the maker's own search: OpenAI's web_search tool (Responses API) with an OpenAI key; through
/// OpenRouter, its web plugin (the model maker's native search where OpenRouter has one, otherwise Exa).
async function search(client, s, q, usage) {
  const signal = control.abort.signal;
  if (s.api === "responses") {
    const r = await client.responses.create({ model: s.model, input: searchPrompt(q), tools: [{ type: "web_search" }], reasoning: { effort: "low" } }, { signal });
    usage.input += r.usage?.input_tokens || 0;
    usage.output += r.usage?.output_tokens || 0;
    usage.cached += r.usage?.input_tokens_details?.cached_tokens || 0;
    const sources = (r.output || [])
      .filter((o) => o.type === "message")
      .flatMap((o) => o.content || [])
      .flatMap((c) => c.annotations || [])
      .filter((a) => a.type === "url_citation")
      .map((a) => ({ title: a.title, url: a.url }));
    return { text: r.output_text || "", sources };
  }
  const r = await client.chat.completions.create(
    { model: s.model, messages: [{ role: "user", content: searchPrompt(q) }], plugins: [{ id: "web", max_results: 6 }], reasoning: { effort: "low" }, usage: { include: true } },
    { signal },
  );
  const msg = r.choices?.[0]?.message || {};
  if (typeof r.usage?.cost === "number") usage.extra += r.usage.cost;
  else {
    usage.input += r.usage?.prompt_tokens || 0;
    usage.output += r.usage?.completion_tokens || 0;
  }
  const sources = (msg.annotations || []).filter((a) => a.type === "url_citation").map((a) => ({ title: a.url_citation?.title, url: a.url_citation?.url }));
  return { text: msg.content || "", sources };
}
