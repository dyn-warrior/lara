//! Speaking and recording: spoken clips made from typed text, and voice-over recording.
//! Making and recording sound happens outside the engine, so these commands take the finished file
//! (its path and length) that Lara's app or command-line tool fills in first.

use super::*;
use crate::model::Tts;

pub static SPEECH: &[Command] = &[
    cmd!("voice.list", "List voices", "Speech", "", false, voices, "The voices on this computer that can read text aloud.", [opt("voices", "text", "Filled in by Lara.")]),
    cmd!("voice.preview", "Hear text read aloud", "Speech", "", false, preview, "Make a short recording of text without putting it on the timeline.", [
        opt("text", "text", "What to say."), opt("voice", "text", "Which voice."), opt("pitch", "choice:extraLow|low|default|high|extraHigh", "How high."), opt("pace", "number", "Speed, 0.5 to 2."),
        opt("sample", "bool", "Use a short sample sentence."), opt("clip", "clip", "Or the settings of a spoken clip."), opt("path", "text", "Where to save the recording."), opt("rendered", "text", "Filled in by Lara.")]),
    cmd!("voice.create", "Add spoken text", "Speech", "", true, create, "Read text aloud with a computer voice and put the recording on the timeline.", [
        req("text", "text", "What to say."), opt("voice", "text", "Which voice."), opt("pitch", "choice:extraLow|low|default|high|extraHigh", "How high."), opt("pace", "number", "Speed, 0.5 to 2."),
        opt("time", "seconds", "Where it starts. Default the playhead."), opt("track", "text", "A1, A2... or a track id, replacing what is there. Default a sound track that is free at that time."), opt("dir", "text", "Where to keep the recording."), opt("rendered", "text", "Filled in by Lara.")]),
    cmd!("voice.edit", "Change spoken text", "Speech", "", true, edit, "Change the words or the voice of a spoken clip and make the recording again.", [
        opt("clip", "clip", "Which clip."), opt("text", "text", "New words."), opt("voice", "text", "New voice."), opt("pitch", "choice:extraLow|low|default|high|extraHigh", "New pitch."),
        opt("pace", "number", "New speed."), opt("dir", "text", "Where to keep the recording."), opt("rendered", "text", "Filled in by Lara.")]),
    cmd!("voice.inspect", "Show how text was spoken", "Speech", "", false, inspect, "The words, voice, pitch and speed of a spoken clip.", [opt("clip", "clip", "Which clip."), opt("item", "media", "Or a library file.")]),
    cmd!("voice.render", "Make a recording of text", "Speech", "", false, render, "Make a recording of text and save it as a file, without using the timeline.", [
        opt("text", "text", "What to say."), opt("voice", "text", "Which voice."), opt("pitch", "text", "How high."), opt("pace", "number", "Speed."), opt("sample", "bool", "Use a short sample sentence."),
        opt("clip", "clip", "Or the settings of a spoken clip."), opt("wait", "bool", "Not needed; Lara waits."), opt("rendered", "text", "Filled in by Lara.")]),
    cmd!("record.settings", "Voice-over settings", "Speech", "", true, vo_settings, "Choose the microphone and how long the countdown and the run-on are.", [
        opt("source", "text", "Microphone name. Empty for the default."), opt("inputChannel", "number", "Which channel of the microphone, from 1."), opt("name", "text", "Name for the recording."),
        opt("countdownSoundCues", "bool", "Beep during the countdown."), opt("prerollSeconds", "number", "Countdown before recording, in seconds."), opt("postrollSeconds", "number", "Seconds to keep recording after the end.")]),
    cmd!("record.start", "Start a voice-over", "Speech", "", true, vo_start, "Start recording from the microphone onto a sound track.", [
        opt("track", "text", "A1, A2... or a track id. Default the first sound track."), opt("time", "seconds", "Where the recording starts on the timeline. Default the playhead."), opt("preroll", "seconds", "Countdown. Default from the settings."), opt("started", "bool", "Filled in by Lara.")]),
    cmd!("record.sync", "Line the voice-over up", "Speech", "", false, vo_sync, "Say where on the timeline the recording really started (default the playhead).", [opt("time", "seconds", "Timeline time.")]),
    cmd!("record.stop", "Finish the voice-over", "Speech", "", true, vo_stop, "Stop recording and put the recording on the timeline, or throw it away.", [
        opt("time", "seconds", "Not used."), opt("dir", "text", "Where to keep the recording."), opt("discard", "bool", "Throw the recording away."), opt("recorded", "text", "Filled in by Lara.")]),
    cmd!("audio.toggle-scrubbing", "Hear sound while dragging", "Speech", "", false, toggle_scrubbing, "Play a short bit of sound as the playhead is moved by hand.", []),
];

fn audio_track(s: &Session, spec: Option<&str>) -> Result<Id> {
    let audio: Vec<&Track> = s.project.seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio).collect();
    let Some(first) = audio.first() else { bail!("There is no sound track. Add one first.") };
    match spec {
        None => Ok(first.id),
        Some(sp) => {
            if let Some(n) = sp.strip_prefix(['A', 'a']).and_then(|x| x.parse::<usize>().ok()) {
                return audio.get(n.wrapping_sub(1)).map(|t| t.id).ok_or_else(|| EditError(format!("There is no sound track {sp}.")));
            }
            let id = sp.parse::<Id>().map_err(|_| EditError(format!("\"{sp}\" is not a sound track. Use A1, A2... or a track id.")))?;
            audio.iter().find(|t| t.id == id).map(|t| t.id).ok_or_else(|| EditError("That is not a sound track.".into()))
        }
    }
}

fn rendered(p: &Value) -> Result<(String, f64)> {
    let r = p.get("rendered").or_else(|| p.get("recorded"));
    let r = r.and_then(|r| if let Some(t) = r.as_str() { serde_json::from_str::<Value>(t).ok() } else { Some(r.clone()) });
    match r.as_ref().and_then(|r| Some((r.get("path")?.as_str()?.to_string(), r.get("duration")?.as_f64()?))) {
        Some(x) => Ok(x),
        None => bail!("Lara has to make the recording first. Use this from the app or the command-line tool."),
    }
}

fn spec_of(p: &Value, base: Option<&Tts>) -> Tts {
    Tts {
        text: text(p, "text").map(str::to_string).or_else(|| base.map(|b| b.text.clone())).unwrap_or_default(),
        voice: text(p, "voice").map(str::to_string).or_else(|| base.map(|b| b.voice.clone())).unwrap_or_default(),
        pitch: text(p, "pitch").map(str::to_string).or_else(|| base.map(|b| b.pitch.clone())).unwrap_or_else(|| "default".into()),
        pace: num(p, "pace").or_else(|| base.map(|b| b.pace)).unwrap_or(1.0),
    }
}

fn check_spec(t: &Tts) -> Result<()> {
    if t.text.trim().is_empty() {
        bail!("Type the words to say.");
    }
    if !["extraLow", "low", "default", "high", "extraHigh"].contains(&t.pitch.as_str()) {
        bail!("The pitch must be extraLow, low, default, high or extraHigh.");
    }
    if !(0.5..=2.0).contains(&t.pace) {
        bail!("The speed must be between 0.5 and 2.");
    }
    Ok(())
}

fn voices(_: &mut Session, p: &Value) -> Result<Value> {
    match p.get("voices") {
        Some(v) => Ok(json!({ "voices": v })),
        None => bail!("Lara has to look the voices up first. Use this from the app or the command-line tool."),
    }
}

fn preview(s: &mut Session, p: &Value) -> Result<Value> {
    let base = id(p, "clip").and_then(|c| s.project.seq.clip(c)).and_then(|c| c.tts.clone());
    let spec = spec_of(p, base.as_ref());
    if flag(p, "sample") != Some(true) {
        check_spec(&spec)?;
    }
    let (path, duration) = rendered(p)?;
    Ok(json!({ "path": path, "duration": duration }))
}

fn render(s: &mut Session, p: &Value) -> Result<Value> {
    preview(s, p)
}

/// The first sound track with nothing between two moments, or a new one, so that the sound already there is kept.
fn free_audio_track(s: &mut Session, from: Tick, to: Tick) -> Result<Id> {
    if let Some(t) = s.project.seq.tracks.iter().find(|t| t.kind == TrackKind::Audio && !t.locked && t.is_free(from, to)) {
        return Ok(t.id);
    }
    super::track_add(s, &json!({ "kind": "audio" }))?;
    Ok(s.project.seq.tracks.last().unwrap().id)
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = spec_of(p, None);
    check_spec(&spec)?;
    let (path, duration) = rendered(p)?;
    let at = time(s, p, "time").unwrap_or(s.playhead).max(0);
    let track = match text(p, "track") {
        Some(t) => audio_track(s, Some(t))?,
        None => free_audio_track(s, at, at + secs(duration))?,
    };
    let m = super::media_add(s, &json!({ "path": path, "kind": "audio", "duration": duration, "name": spec.text.chars().take(40).collect::<String>(), "hasVideo": false, "hasAudio": true }))?;
    let mid = m["media"].as_u64().unwrap();
    let out = super::clip_add(s, &json!({ "media": mid, "at": to_secs(at), "mode": "overwrite", "track": track }))?;
    let cid = out["clips"][0].as_u64().unwrap();
    let clip = s.project.seq.clip_mut(cid).unwrap();
    clip.name = spec.text.chars().take(40).collect();
    clip.tts = Some(spec);
    Ok(json!({ "clip": cid, "media": mid, "duration": duration }))
}

fn spoken_clip(s: &Session, p: &Value) -> Result<Id> {
    let c = id(p, "clip")
        .or_else(|| id(p, "item").and_then(|m| s.project.seq.clips().find(|c| c.media == Some(m)).map(|c| c.id)))
        .or_else(|| s.selection.first().copied())
        .ok_or_else(|| EditError("Select a spoken clip first.".into()))?;
    match s.project.seq.clip(c) {
        Some(clip) if clip.tts.is_some() => Ok(c),
        Some(_) => bail!("That clip was not made from typed text."),
        None => bail!("That clip is no longer on the timeline."),
    }
}

fn edit(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = spoken_clip(s, p)?;
    let base = s.project.seq.clip(cid).unwrap().tts.clone();
    let spec = spec_of(p, base.as_ref());
    check_spec(&spec)?;
    let (path, duration) = rendered(p)?;
    let (ti, _) = s.project.seq.find(cid).unwrap();
    unlocked(&s.project.seq, ti)?;
    let m = super::media_add(s, &json!({ "path": path, "kind": "audio", "duration": duration, "name": spec.text.chars().take(40).collect::<String>(), "hasVideo": false, "hasAudio": true }))?;
    let mid = m["media"].as_u64().unwrap();
    let dur = s.project.seq.fps.snap(secs(duration));
    let Project { seq, next_id, .. } = &mut s.project;
    let (start, old_end) = { let c = seq.clip(cid).unwrap(); (c.start, c.end()) };
    // A longer recording replaces what it now covers.
    if start + dur > old_end {
        seq.tracks[ti].clear(old_end, start + dur, next_id);
    }
    let c = seq.clip_mut(cid).unwrap();
    c.media = Some(mid);
    c.src_in = 0;
    c.speed = 1.0;
    c.dur = dur;
    c.name = spec.text.chars().take(40).collect();
    c.tts = Some(spec);
    seq.sort();
    Ok(json!({ "clip": cid, "duration": duration }))
}

fn inspect(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = spoken_clip(s, p)?;
    let t = s.project.seq.clip(cid).unwrap().tts.clone().unwrap();
    Ok(json!({ "clip": cid, "text": t.text, "voice": t.voice, "pitch": t.pitch, "pace": t.pace }))
}

// ---- voice-over ----------------------------------------------------------------------------

fn vo_settings(s: &mut Session, p: &Value) -> Result<Value> {
    let v = &mut s.project.voiceover;
    if let Some(x) = text(p, "source") { v.source = x.to_string(); }
    if let Some(x) = whole(p, "inputChannel") {
        if x < 1 || x > 32 {
            bail!("The input channel must be from 1 to 32.");
        }
        v.input_channel = x as u32;
    }
    if let Some(x) = text(p, "name") { v.name = x.to_string(); }
    if let Some(x) = flag(p, "countdownSoundCues") { v.countdown_cues = x; }
    if let Some(x) = num(p, "prerollSeconds") { v.preroll = x.clamp(0.0, 30.0); }
    if let Some(x) = num(p, "postrollSeconds") { v.postroll = x.clamp(0.0, 30.0); }
    Ok(json!({ "voiceover": v, "devices": p.get("devices") }))
}

fn vo_start(s: &mut Session, p: &Value) -> Result<Value> {
    if s.recording_voice.is_some() {
        bail!("A voice-over is already being recorded.");
    }
    if flag(p, "started") != Some(true) {
        bail!("Lara has to start the microphone first. Use this from the app or the command-line tool.");
    }
    let track = audio_track(s, text(p, "track"))?;
    let (ti, _) = (s.project.seq.tracks.iter().position(|t| t.id == track).unwrap(), 0);
    unlocked(&s.project.seq, ti)?;
    let at = time(s, p, "time").unwrap_or(s.playhead).max(0);
    let pre = num(p, "preroll").unwrap_or(s.project.voiceover.preroll).max(0.0);
    s.recording_voice = Some((track, at));
    s.playhead = (at - secs(pre)).max(0);
    Ok(json!({ "track": track, "at": to_secs(at), "preroll": pre }))
}

fn vo_sync(s: &mut Session, p: &Value) -> Result<Value> {
    let Some((track, _)) = s.recording_voice else { bail!("No voice-over is being recorded.") };
    let at = time(s, p, "time").unwrap_or(s.playhead).max(0);
    s.recording_voice = Some((track, at));
    Ok(json!({ "at": to_secs(at) }))
}

fn vo_stop(s: &mut Session, p: &Value) -> Result<Value> {
    let Some((track, at)) = s.recording_voice.take() else { bail!("No voice-over is being recorded.") };
    if flag(p, "discard") == Some(true) {
        return Ok(json!({ "discarded": true }));
    }
    let (path, duration) = rendered(p)?;
    let name = s.project.voiceover.name.clone();
    let m = super::media_add(s, &json!({ "path": path, "kind": "audio", "duration": duration, "name": name, "hasVideo": false, "hasAudio": true }))?;
    let mid = m["media"].as_u64().unwrap();
    let out = super::clip_add(s, &json!({ "media": mid, "at": to_secs(at), "mode": "overwrite", "track": track }))?;
    let cid = out["clips"][0].as_u64().unwrap();
    s.project.seq.clip_mut(cid).unwrap().name = name;
    Ok(json!({ "clip": cid, "duration": duration }))
}

fn toggle_scrubbing(s: &mut Session, _: &Value) -> Result<Value> {
    s.scrubbing = !s.scrubbing;
    Ok(json!({ "on": s.scrubbing }))
}
