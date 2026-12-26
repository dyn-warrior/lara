//! Transcripts: what is said in each file, word by word, and editing the timeline by editing the words.

use super::*;
use crate::model::{Caption, CaptionStyle, CaptionTrack, Transcript, Word};

pub static TRANSCRIPT: &[Command] = &[
    cmd!("transcript.generate", "Write down what is said", "Transcript", "", true, generate, "Listen to the speech in files and write it down, word by word. Lara listens first.", [
        opt("items", "text", "Which library files (a list). Default the files used on the timeline."), opt("model", "text", "Which recognition model. Default tiny.en."), opt("language", "text", "en, or auto to detect it."),
        opt("diarize", "bool", "Tell speakers apart. Not available yet."), opt("maxSpeakers", "number", "Not used."), opt("results", "text", "Filled in by Lara.")]),
    cmd!("transcript.set", "Replace a transcript", "Transcript", "", true, set, "Give a file a transcript of your own. Times are in seconds from the start of the file.", [
        req("item", "media", "Which library file."), req("transcript", "text", "{language, speakers: [{name}], words: [{text, start, end, speaker}]}")]),
    cmd!("transcript.delete", "Delete transcripts", "Transcript", "", true, delete, "Throw away the written-down speech of files.", [opt("items", "text", "Which library files (a list). Default all.")]),
    cmd!("transcript.inspect", "Show the transcript", "Transcript", "", false, inspect, "The words in timeline order, grouped into paragraphs.", [opt("paragraphGapSeconds", "number", "A pause this long starts a new paragraph. Default 1.5.")]),
    cmd!("transcript.search", "Search the transcript", "Transcript", "", false, search, "Find words or a phrase in what is said.", [req("query", "text", "What to look for.")]),
    cmd!("transcript.models", "List recognition models", "Transcript", "", false, models, "The models Lara can use to recognise speech, and which are installed.", [opt("installed", "text", "Filled in by Lara.")]),
    cmd!("transcript.download-model", "Download a recognition model", "Transcript", "", false, download_model, "Fetch a speech recognition model so Lara can write down speech.", [opt("model", "text", "Which model. Default tiny.en."), opt("done", "bool", "Filled in by Lara.")]),
    cmd!("transcript.select", "Choose words", "Transcript", "", false, select, "Choose a stretch of words, mark it on the timeline and move the playhead to it.", [req("from", "number", "First word number."), opt("to", "number", "Last word number. Default the same word.")]),
    cmd!("transcript.extract", "Cut out words and close the gap", "Transcript", "", true, extract, "Remove the chosen words from the timeline and close up what is left.", [req("from", "number", "First word number."), opt("to", "number", "Last word number.")]),
    cmd!("transcript.lift", "Cut out words and leave a gap", "Transcript", "", true, lift, "Remove the chosen words from the timeline and leave an empty space.", [req("from", "number", "First word number."), opt("to", "number", "Last word number.")]),
    cmd!("transcript.rename-speaker", "Name a speaker", "Transcript", "", true, rename_speaker, "Change what a speaker is called.", [req("speaker", "text", "Speaker 1 or its number."), req("name", "text", "The new name."), opt("item", "media", "Which file. Default all.")]),
    cmd!("transcript.remove-pauses", "Cut out long pauses", "Transcript", "", true, remove_pauses, "Shorten silences between words, closing up the timeline.", [opt("minSeconds", "number", "Pauses at least this long are shortened. Default 0.6."), opt("keepSeconds", "number", "How much pause to leave. Default 0.25.")]),
    cmd!("transcript.remove-fillers", "Cut out filler words", "Transcript", "", true, remove_fillers, "Remove words like um and uh, closing up the timeline.", [opt("fillers", "text", "The words (a list). Default um, uh, er, erm, ah, hmm.")]),
    cmd!("transcript.create-captions", "Make captions from the transcript", "Transcript", "", true, create_captions, "Turn the words into a row of captions with sensible line lengths and timing.", [
        opt("maxChars", "number", "Longest line. Default 42."), opt("lines", "number", "Lines per caption, 1 or 2. Default 2."), opt("minSeconds", "number", "Shortest caption. Default 1."), opt("maxSeconds", "number", "Longest caption. Default 6."),
        opt("gapFrames", "number", "Frames of space between captions. Default 2."), opt("format", "text", "Caption format. Default Subtitle."), opt("name", "text", "Name for the row.")]),
];

/// (id, size in MB, file) of the recognition models Lara knows.
pub const MODELS: &[(&str, u32, &str)] = &[
    ("tiny.en", 75, "ggml-tiny.en.bin"),
    ("base.en", 142, "ggml-base.en.bin"),
    ("small.en", 466, "ggml-small.en.bin"),
    ("tiny", 75, "ggml-tiny.bin"),
    ("base", 142, "ggml-base.bin"),
    ("small", 466, "ggml-small.bin"),
];

/// A spoken word placed on the timeline.
pub struct SeqWord {
    pub text: String,
    pub start: Tick,
    pub end: Tick,
    pub speaker: Option<usize>,
}

/// Every word of every clip that has a transcript, in timeline order. Sound tracks are used when there are any
/// with words, so a picture and its sound are not counted twice.
pub fn seq_words(p: &Project) -> Vec<SeqWord> {
    let seq = &p.seq;
    let collect = |kind: TrackKind| -> Vec<SeqWord> {
        let mut out = vec![];
        for tr in seq.tracks.iter().filter(|t| t.kind == kind && !t.muted) {
            for c in tr.clips.iter().filter(|c| c.enabled) {
                let Some(m) = c.media.and_then(|m| p.media(m)) else { continue };
                let Some(tx) = &m.transcript else { continue };
                let (a, b) = (c.src_in, c.src_in + c.src_len(c.dur));
                for w in &tx.words {
                    let mid = (w.start + w.end) / 2;
                    if mid < a || mid >= b {
                        continue;
                    }
                    let to_tl = |t: Tick| (c.start + ((t - a) as f64 / c.speed).round() as Tick).clamp(c.start, c.end());
                    out.push(SeqWord { text: w.text.clone(), start: to_tl(w.start.max(a)), end: to_tl(w.end.min(b)), speaker: w.speaker });
                }
            }
        }
        out.sort_by_key(|w| w.start);
        out
    };
    let audio = collect(TrackKind::Audio);
    if audio.is_empty() { collect(TrackKind::Video) } else { audio }
}

fn norm(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric() || *c == '\'').collect::<String>().to_lowercase()
}

fn range(s: &Session, p: &Value) -> Result<(usize, usize, Vec<SeqWord>)> {
    let words = seq_words(&s.project);
    if words.is_empty() {
        bail!("There is no transcript on the timeline yet. Write down the speech first.");
    }
    let from = need(whole(p, "from"), "the first word")?;
    let to = whole(p, "to").unwrap_or(from);
    if from < 0 || to < from || to as usize >= words.len() {
        bail!("The words must be numbered from 0 to {}, and the last cannot come before the first.", words.len() - 1);
    }
    Ok((from as usize, to as usize, words))
}

pub(crate) fn items_arg(s: &Session, p: &Value) -> Vec<Id> {
    match p.get("items") {
        Some(Value::Array(_) | Value::String(_) | Value::Number(_)) => super::footage::list_arg(p, "items").unwrap_or_default(),
        _ => {
            // Files used on sound tracks (or, failing that, anywhere on the timeline).
            let mut on_audio: Vec<Id> = vec![];
            for t in s.project.seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio) {
                for c in &t.clips {
                    if let Some(m) = c.media {
                        if !on_audio.contains(&m) {
                            on_audio.push(m);
                        }
                    }
                }
            }
            if on_audio.is_empty() {
                on_audio = s.project.seq.clips().filter_map(|c| c.media).collect();
                on_audio.dedup();
            }
            on_audio
        }
    }
}

pub(super) fn generate(s: &mut Session, p: &Value) -> Result<Value> {
    if flag(p, "diarize") == Some(true) {
        bail!("Telling speakers apart is not available yet. Turn that option off.");
    }
    let Some(results) = p.get("results").and_then(Value::as_object) else { bail!("Lara has to listen to the speech first. Use this from the app or the command-line tool.") };
    let mut done = 0;
    for (k, v) in results {
        let Ok(mid) = k.parse::<Id>() else { continue };
        let words: Vec<Word> = v["words"].as_array().cloned().unwrap_or_default().iter().filter_map(|w| {
            Some(Word { text: w["text"].as_str()?.to_string(), start: secs(w["start"].as_f64()?), end: secs(w["end"].as_f64()?), speaker: None })
        }).collect();
        if let Some(m) = s.project.media.iter_mut().find(|m| m.id == mid) {
            if words.is_empty() {
                continue;
            }
            m.transcript = Some(Transcript { language: v["language"].as_str().unwrap_or("en").to_string(), speakers: vec![], words });
            done += 1;
        }
    }
    if done == 0 {
        bail!("No speech was found.");
    }
    Ok(json!({ "files": done }))
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let mid = need(id(p, "item"), "which file")?;
    let raw = p.get("transcript").cloned().unwrap_or(Value::Null);
    let raw = if let Some(t) = raw.as_str() { serde_json::from_str(t).unwrap_or(Value::Null) } else { raw };
    let Some(words) = raw.get("words").and_then(Value::as_array) else { bail!("The transcript needs a list of words.") };
    let mut out = vec![];
    for w in words {
        let (Some(t), Some(a), Some(b)) = (w["text"].as_str(), w["start"].as_f64(), w["end"].as_f64()) else { bail!("Each word needs text, start and end (in seconds).") };
        if b < a {
            bail!("The word \"{t}\" ends before it starts.");
        }
        out.push(Word { text: t.to_string(), start: secs(a), end: secs(b), speaker: w["speaker"].as_u64().map(|x| x as usize) });
    }
    out.sort_by_key(|w| w.start);
    let speakers = raw.get("speakers").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x["name"].as_str().or(x.as_str()).map(str::to_string)).collect()).unwrap_or_default();
    let Some(m) = s.project.media.iter_mut().find(|m| m.id == mid) else { bail!("That file is not in the library.") };
    m.transcript = Some(Transcript { language: raw["language"].as_str().unwrap_or("en").to_string(), speakers, words: out });
    Ok(json!({}))
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    let only = match p.get("items") {
        Some(Value::Array(a)) => Some(a.iter().filter_map(Value::as_u64).collect::<Vec<_>>()),
        Some(Value::String(t)) => serde_json::from_str::<Vec<Id>>(t).ok(),
        _ => None,
    };
    let mut n = 0;
    for m in s.project.media.iter_mut().filter(|m| only.as_ref().map_or(true, |o| o.contains(&m.id))) {
        if m.transcript.take().is_some() {
            n += 1;
        }
    }
    if n == 0 {
        bail!("There was no transcript to delete.");
    }
    Ok(json!({ "deleted": n }))
}

fn inspect(s: &mut Session, p: &Value) -> Result<Value> {
    let gap = num(p, "paragraphGapSeconds").unwrap_or(1.5);
    let words = seq_words(&s.project);
    let mut paragraphs: Vec<Value> = vec![];
    let mut cur: Option<(usize, usize, Vec<String>)> = None;
    for (i, w) in words.iter().enumerate() {
        let new = match (&cur, i.checked_sub(1).map(|j| &words[j])) {
            (Some(_), Some(prev)) => to_secs(w.start - prev.end) >= gap || w.speaker != prev.speaker,
            _ => true,
        };
        if new {
            if let Some((a, b, t)) = cur.take() {
                paragraphs.push(json!({ "first": a, "last": b, "start": to_secs(words[a].start), "end": to_secs(words[b].end), "speaker": words[a].speaker, "text": t.join(" ") }));
            }
            cur = Some((i, i, vec![]));
        }
        let c = cur.as_mut().unwrap();
        c.1 = i;
        c.2.push(w.text.clone());
    }
    if let Some((a, b, t)) = cur {
        paragraphs.push(json!({ "first": a, "last": b, "start": to_secs(words[a].start), "end": to_secs(words[b].end), "speaker": words[a].speaker, "text": t.join(" ") }));
    }
    let speakers: Vec<Value> = s.project.media.iter().filter_map(|m| m.transcript.as_ref().map(|t| json!({"item": m.id, "speakers": t.speakers}))).collect();
    Ok(json!({
        "words": words.iter().enumerate().map(|(i, w)| json!({"index": i, "text": w.text, "start": to_secs(w.start), "end": to_secs(w.end), "speaker": w.speaker})).collect::<Vec<_>>(),
        "paragraphs": paragraphs, "speakers": speakers,
    }))
}

fn search(s: &mut Session, p: &Value) -> Result<Value> {
    let q = need(text(p, "query"), "what to look for")?;
    let want: Vec<String> = q.split_whitespace().map(norm).filter(|x| !x.is_empty()).collect();
    if want.is_empty() {
        bail!("Type a word or phrase to look for.");
    }
    let words = seq_words(&s.project);
    let keys: Vec<String> = words.iter().map(|w| norm(&w.text)).collect();
    let mut hits = vec![];
    for i in 0..keys.len().saturating_sub(want.len() - 1) {
        if keys[i..i + want.len()] == want[..] {
            let j = i + want.len() - 1;
            hits.push(json!({ "from": i, "to": j, "start": to_secs(words[i].start), "end": to_secs(words[j].end),
                "text": words[i.saturating_sub(3)..(j + 4).min(words.len())].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ") }));
        }
    }
    Ok(json!({ "matches": hits }))
}

fn models(_: &mut Session, p: &Value) -> Result<Value> {
    let installed: Vec<String> = p.get("installed").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
    Ok(json!({ "models": MODELS.iter().map(|(id, mb, file)| json!({"id": id, "sizeMB": mb, "file": file, "installed": installed.iter().any(|i| i == id)})).collect::<Vec<_>>() }))
}

fn download_model(_: &mut Session, p: &Value) -> Result<Value> {
    let m = text(p, "model").unwrap_or("tiny.en");
    if !MODELS.iter().any(|(id, ..)| *id == m) {
        bail!("There is no model called \"{m}\". Use \"List recognition models\".");
    }
    if flag(p, "done") != Some(true) {
        bail!("Lara has to download it first. Use this from the app or the command-line tool.");
    }
    Ok(json!({ "model": m }))
}

fn select(s: &mut Session, p: &Value) -> Result<Value> {
    let (a, b, words) = range(s, p)?;
    s.word_sel = Some((a, b));
    let (start, end) = (words[a].start, words[b].end);
    s.project.seq.mark_in = Some(start);
    s.project.seq.mark_out = Some(end);
    s.playhead = start;
    s.dirty = true;
    Ok(json!({ "start": to_secs(start), "end": to_secs(end), "text": words[a..=b].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ") }))
}

fn cut(s: &mut Session, p: &Value, ripple: bool) -> Result<Value> {
    let (a, b, words) = range(s, p)?;
    let (start, end) = (words[a].start, words[b].end);
    super::timeline_cut_out(s, &json!({ "from": to_secs(start), "to": to_secs(end), "ripple": ripple }))?;
    s.word_sel = None;
    Ok(json!({ "removed": to_secs(end - start) }))
}

fn extract(s: &mut Session, p: &Value) -> Result<Value> {
    cut(s, p, true)
}
fn lift(s: &mut Session, p: &Value) -> Result<Value> {
    cut(s, p, false)
}

fn rename_speaker(s: &mut Session, p: &Value) -> Result<Value> {
    let which = need(text(p, "speaker"), "which speaker")?;
    let name = need(text(p, "name"), "the new name")?.trim().to_string();
    if name.is_empty() {
        bail!("Give the speaker a name.");
    }
    let only = id(p, "item");
    let mut n = 0;
    for m in s.project.media.iter_mut().filter(|m| only.map_or(true, |o| o == m.id)) {
        let Some(t) = &mut m.transcript else { continue };
        let idx = which.parse::<usize>().ok().or_else(|| which.strip_prefix("Speaker ").and_then(|x| x.parse::<usize>().ok()).map(|x| x.saturating_sub(1))).or_else(|| t.speakers.iter().position(|x| x == which));
        let Some(i) = idx else { continue };
        while t.speakers.len() <= i {
            let k = t.speakers.len() + 1;
            t.speakers.push(format!("Speaker {k}"));
        }
        t.speakers[i] = name.clone();
        n += 1;
    }
    if n == 0 {
        bail!("No transcript has a speaker called \"{which}\".");
    }
    Ok(json!({}))
}

/// Cut several stretches of time, last first so the earlier ones stay where they are.
fn cut_ranges(s: &mut Session, mut ranges: Vec<(Tick, Tick)>) -> Result<f64> {
    ranges.sort_unstable();
    let mut total = 0.0;
    for (a, b) in ranges.into_iter().rev() {
        if b <= a {
            continue;
        }
        super::timeline_cut_out(s, &json!({ "from": to_secs(a), "to": to_secs(b), "ripple": true }))?;
        total += to_secs(b - a);
    }
    s.word_sel = None;
    Ok(total)
}

fn remove_pauses(s: &mut Session, p: &Value) -> Result<Value> {
    let (min, keep) = (num(p, "minSeconds").unwrap_or(0.6), num(p, "keepSeconds").unwrap_or(0.25));
    if keep < 0.0 || keep >= min {
        bail!("The pause left in has to be shorter than the pauses being shortened.");
    }
    let words = seq_words(&s.project);
    if words.is_empty() {
        bail!("There is no transcript on the timeline yet. Write down the speech first.");
    }
    let ranges: Vec<(Tick, Tick)> = words
        .windows(2)
        .filter(|w| to_secs(w[1].start - w[0].end) >= min)
        .map(|w| (w[0].end + secs(keep / 2.0), w[1].start - secs(keep / 2.0)))
        .collect();
    if ranges.is_empty() {
        bail!("There are no pauses that long.");
    }
    let n = ranges.len();
    let removed = cut_ranges(s, ranges)?;
    Ok(json!({ "pauses": n, "removed": removed }))
}

fn remove_fillers(s: &mut Session, p: &Value) -> Result<Value> {
    let fillers: Vec<String> = match p.get("fillers") {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(norm)).collect(),
        Some(Value::String(t)) => serde_json::from_str::<Vec<String>>(t).map(|v| v.iter().map(|x| norm(x)).collect()).unwrap_or_else(|_| vec![norm(t)]),
        _ => ["um", "uh", "er", "erm", "ah", "hmm"].iter().map(|x| x.to_string()).collect(),
    };
    let words = seq_words(&s.project);
    if words.is_empty() {
        bail!("There is no transcript on the timeline yet. Write down the speech first.");
    }
    let ranges: Vec<(Tick, Tick)> = words.iter().filter(|w| fillers.contains(&norm(&w.text))).map(|w| (w.start, w.end)).collect();
    if ranges.is_empty() {
        bail!("No filler words were found.");
    }
    let n = ranges.len();
    let removed = cut_ranges(s, ranges)?;
    Ok(json!({ "fillers": n, "removed": removed }))
}

fn create_captions(s: &mut Session, p: &Value) -> Result<Value> {
    let max_chars = num(p, "maxChars").unwrap_or(42.0).clamp(10.0, 120.0) as usize;
    let lines = num(p, "lines").unwrap_or(2.0).clamp(1.0, 2.0) as usize;
    let (min_s, max_s) = (num(p, "minSeconds").unwrap_or(1.0).max(0.2), num(p, "maxSeconds").unwrap_or(6.0).max(1.0));
    let gap = whole(p, "gapFrames").unwrap_or(2).max(0);
    let format = text(p, "format").unwrap_or("Subtitle");
    if !["Subtitle", "CEA-608", "CEA-708", "Teletext"].contains(&format) {
        bail!("The format must be Subtitle, CEA-608, CEA-708 or Teletext.");
    }
    let words = seq_words(&s.project);
    if words.is_empty() {
        bail!("There is no transcript on the timeline yet. Write down the speech first.");
    }
    let fps = s.project.seq.fps;
    let mut groups: Vec<Vec<usize>> = vec![];
    let mut cur: Vec<usize> = vec![];
    let mut chars = 0usize;
    for (i, w) in words.iter().enumerate() {
        let too_long = !cur.is_empty() && (chars + 1 + w.text.chars().count() > max_chars * lines || to_secs(w.end - words[cur[0]].start) > max_s);
        let pause = cur.last().map_or(false, |l| to_secs(w.start - words[*l].end) > 0.8);
        let sentence_end = cur.last().map_or(false, |l| words[*l].text.ends_with(['.', '?', '!']) && to_secs(words[*l].end - words[cur[0]].start) >= min_s);
        if !cur.is_empty() && (too_long || pause || sentence_end) {
            groups.push(std::mem::take(&mut cur));
            chars = 0;
        }
        chars += if cur.is_empty() { 0 } else { 1 } + w.text.chars().count();
        cur.push(i);
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    let name = text(p, "name").unwrap_or("Transcript captions").to_string();
    let made = super::captions::new_track_for(s, &name, format)?;
    let ti = s.project.seq.captions.len() - 1;
    let mut out: Vec<Caption> = vec![];
    for g in &groups {
        let mut a = words[g[0]].start;
        let mut b = words[*g.last().unwrap()].end;
        if to_secs(b - a) < min_s {
            b = a + secs(min_s);
        }
        a = fps.snap(a);
        b = fps.snap(b).max(a + fps.frame());
        // Break the words into at most `lines` lines near the line length.
        let all: Vec<&str> = g.iter().map(|i| words[*i].text.as_str()).collect();
        let mut text = String::new();
        let mut line_len = 0;
        let mut lines_used = 1;
        for w in all {
            if line_len > 0 && line_len + 1 + w.chars().count() > max_chars && lines_used < lines {
                text.push('\n');
                lines_used += 1;
                line_len = 0;
            } else if line_len > 0 {
                text.push(' ');
                line_len += 1;
            }
            text += w;
            line_len += w.chars().count();
        }
        let cid = s.project.new_id();
        out.push(Caption { id: cid, start: a, end: b, text, speaker: None });
    }
    // Leave a small gap between neighbours.
    for i in 0..out.len().saturating_sub(1) {
        let limit = out[i + 1].start - fps.time_of(gap);
        if out[i].end > limit {
            out[i].end = limit.max(out[i].start + fps.frame());
        }
    }
    let n = out.len();
    s.project.seq.captions[ti].captions = out;
    s.project.seq.captions[ti].style = CaptionStyle::default();
    let _ = CaptionTrack { id: 0, name: String::new(), format: String::new(), language: String::new(), enabled: true, locked: false, sync_lock: true, show_active_only: false, style: CaptionStyle::default(), captions: vec![] };
    Ok(json!({ "track": made, "captions": n }))
}
