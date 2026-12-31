//! Speech: writing down what is said (with the whisper.cpp engine inside FFmpeg), reading text aloud
//! (with the voices Windows has installed), and recording from a microphone.

use crate::ffmpeg::tool;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

/// Where Lara keeps models, recordings and speech files for every project.
pub fn data_dir() -> PathBuf {
    crate::settings::data_dir()
}

fn dir_in(name: &str, custom: Option<&str>) -> Result<PathBuf, String> {
    let d = custom.map(PathBuf::from).unwrap_or_else(|| data_dir().join(name));
    std::fs::create_dir_all(&d).map_err(|e| format!("Lara could not make the folder {} ({e}).", d.display()))?;
    Ok(d)
}

// ---- recognition ---------------------------------------------------------------------------

pub fn model_file(id: &str) -> String {
    format!("ggml-{id}.bin")
}

pub fn model_path(id: &str) -> PathBuf {
    data_dir().join("models").join(model_file(id))
}

pub fn installed_models() -> Vec<String> {
    lara_core::commands::MODEL_IDS.iter().filter(|id| model_path(id).is_file()).map(|s| s.to_string()).collect()
}

pub fn download_model(id: &str) -> Result<(), String> {
    let dir = dir_in("models", None)?;
    let file = model_file(id);
    let part = dir.join(format!("{file}.part"));
    let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{file}");
    let status = Command::new("curl").args(["-sL", "--fail", "-o"]).arg(&part).arg(&url).status().map_err(|e| format!("Lara could not start curl to download the model ({e})."))?;
    if !status.success() {
        let _ = std::fs::remove_file(&part);
        return Err("The model could not be downloaded. Check the internet connection.".into());
    }
    std::fs::rename(&part, dir.join(&file)).map_err(|e| e.to_string())
}

/// A path as the FFmpeg filter syntax wants it: forward slashes and escaped colons.
fn filter_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").replace(':', "\\:").replace('\'', "\\'")
}

/// One word and when it is said, in seconds from the start of the file.
#[derive(Clone, Debug)]
pub struct Heard {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// Parse the filter's word-by-word output: one JSON object per line, times in milliseconds.
/// Punctuation joins the word before it, and a word repeated at the same moment is kept once.
pub fn parse_words(text: &str) -> Vec<Heard> {
    let mut out: Vec<Heard> = vec![];
    let lines: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l.trim()).ok()).collect();
    // Where words are marked by the space before them, a piece without one belongs to the word before it.
    let spaced = lines.iter().any(|v| v["text"].as_str().is_some_and(|t| t.starts_with(' ')));
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphabetic() && c < '\u{2E80}');
    for v in &lines {
        let (Some(raw), Some(a), Some(b)) = (v["text"].as_str(), v["start"].as_f64(), v["end"].as_f64()) else { continue };
        let t = raw.trim();
        if t.is_empty() || (t.starts_with('[') && t.ends_with(']')) || (t.starts_with('(') && t.ends_with(')')) {
            continue; // sound descriptions such as [MUSIC]
        }
        let (a, b) = (a / 1000.0, b / 1000.0);
        let punctuation = t.chars().all(|c| !c.is_alphanumeric());
        match out.last_mut() {
            Some(last) if punctuation || (spaced && !raw.starts_with(' ') && joins(last.text.chars().last()) && joins(t.chars().next())) => {
                last.text.push_str(t);
                last.end = last.end.max(b);
            }
            Some(last) if last.text.trim_end_matches(|c: char| !c.is_alphanumeric()).eq_ignore_ascii_case(t.trim_end_matches(|c: char| !c.is_alphanumeric())) && a < last.end => {
                last.end = last.end.max(b);
            }
            _ => out.push(Heard { text: t.to_string(), start: a, end: b.max(a) }),
        }
    }
    out
}

/// Listen to a file and write down every word.
pub fn transcribe(path: &str, model: &str, language: &str) -> Result<Vec<Heard>, String> {
    let model_file = model_path(model);
    if !model_file.is_file() {
        return Err(format!("The recognition model \"{model}\" is not installed. Download it first."));
    }
    let out = std::env::temp_dir().join(format!("lara-words-{}-{}-{}.json", std::process::id(), crate::agent::unique(), model.replace('.', "-")));
    let _ = std::fs::remove_file(&out);
    let lang = if model.ends_with(".en") { "en" } else { language };
    if let Some(engine) = whisper_program() {
        return transcribe_with(&engine, path, &model_file, lang);
    }
    let filter = format!("whisper=model='{}':language={lang}:queue=3:format=json:max_len=1:destination='{}':use_gpu=false", filter_path(&model_file), filter_path(&out));
    let status = tool("ffmpeg")
        .args(["-y", "-v", "error", "-i", path, "-vn", "-ac", "1", "-ar", "16000", "-af", &filter, "-f", "null", "-"])
        .status()
        .map_err(|e| format!("Lara could not start FFmpeg to listen to the speech ({e})."))?;
    if !status.success() {
        return Err("Lara could not listen to this file.".into());
    }
    let bytes = std::fs::read(&out).map_err(|_| "The speech recogniser gave no answer.".to_string())?;
    let _ = std::fs::remove_file(&out);
    Ok(parse_words(&mend(&bytes)))
}

/// The whisper.cpp program installed with Lara on Macs, where the FFmpeg builds come without that engine.
fn whisper_program() -> Option<PathBuf> {
    crate::settings::install_dir().map(|d| d.join("whisper").join("whisper-cli")).filter(|p| p.is_file())
}

fn transcribe_with(engine: &Path, path: &str, model: &Path, lang: &str) -> Result<Vec<Heard>, String> {
    let base = std::env::temp_dir().join(format!("lara-words-{}-{}", std::process::id(), crate::agent::unique()));
    let (wav, json) = (base.with_extension("wav"), base.with_extension("json"));
    let ready = tool("ffmpeg").args(["-y", "-v", "error", "-i", path, "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"]).arg(&wav).status();
    let heard = ready.is_ok_and(|s| s.success())
        && Command::new(engine)
            .arg("-m").arg(model).arg("-f").arg(&wav).args(["-l", lang, "-ml", "1", "-oj", "-np", "-of"]).arg(&base)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .status().is_ok_and(|s| s.success());
    let bytes = std::fs::read(&json);
    let _ = std::fs::remove_file(&wav);
    let _ = std::fs::remove_file(&json);
    if !heard {
        return Err("Lara could not listen to this file.".into());
    }
    Ok(parse_words(&mend(&token_lines(&bytes.map_err(|_| "The speech recogniser gave no answer.".to_string())?))))
}

/// whisper.cpp's own JSON as the lines FFmpeg's filter writes. Worked on as bytes: a token can hold half a character.
fn token_lines(json: &[u8]) -> Vec<u8> {
    let (mut out, mut from, mut to) = (vec![], None, None);
    for line in json.split(|b| *b == b'\n').map(<[u8]>::trim_ascii) {
        let number = |key: &[u8]| std::str::from_utf8(line.strip_prefix(key)?).ok()?.trim_matches([',', ' ']).parse::<i64>().ok();
        if let Some(n) = number(b"\"from\":") {
            from = Some(n);
        } else if let Some(n) = number(b"\"to\":") {
            to = Some(n);
        } else if let Some(text) = line.strip_prefix(b"\"text\": \"") {
            if let (Some(a), Some(b), Some(end)) = (from.take(), to.take(), text.iter().rposition(|c| *c == b'"')) {
                out.extend_from_slice(format!("{{\"start\":{a},\"end\":{b},\"text\":\"").as_bytes());
                out.extend_from_slice(&text[..end]);
                out.extend_from_slice(b"\"}\n");
            }
        }
    }
    out
}

/// Whisper writes one token per line, and in scripts such as Hindi, Urdu or Arabic a token can be part of a
/// character, so a line can hold half a character. The pieces of a character
/// are joined before the lines are read, because the file is not valid text until then.
pub fn mend(bytes: &[u8]) -> String {
    fn find(h: &[u8], n: &[u8]) -> Option<usize> {
        h.windows(n.len()).position(|w| w == n)
    }
    fn number(head: &str, key: &str) -> f64 {
        head.split(&format!("\"{key}\":")).nth(1).and_then(|r| r.split(|c: char| c == ',' || c == '}').next()).and_then(|n| n.trim().parse().ok()).unwrap_or(0.0)
    }
    // The text between the quotes, with JSON's escapes undone, as bytes.
    fn unescape(b: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\\' && i + 1 < b.len() {
                match b[i + 1] {
                    b'n' => out.push(b'\n'),
                    b't' => out.push(b'\t'),
                    b'r' => {}
                    b'u' if i + 5 < b.len() => {
                        if let Some(c) = std::str::from_utf8(&b[i + 2..i + 6]).ok().and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32) {
                            let mut tmp = [0u8; 4];
                            out.extend_from_slice(c.encode_utf8(&mut tmp).as_bytes());
                        }
                        i += 6;
                        continue;
                    }
                    other => out.push(other),
                }
                i += 2;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        out
    }
    let mut text = String::new();
    let mut pending: Option<(f64, f64, Vec<u8>)> = None;
    let emit = |text: &mut String, a: f64, e: f64, t: &str| {
        text.push_str(&serde_json::json!({ "start": a, "end": e, "text": t }).to_string());
        text.push('\n');
    };
    for line in bytes.split(|b| *b == b'\n') {
        let Some(at) = find(line, b"\"text\":\"") else { continue };
        let Some(close) = line.iter().rposition(|b| *b == b'"').filter(|c| *c >= at + 8) else { continue };
        let head = String::from_utf8_lossy(&line[..at]);
        let (a, e) = (number(&head, "start"), number(&head, "end"));
        let piece = unescape(&line[at + 8..close]);
        let (a0, mut buf) = match pending.take() {
            Some((a0, _, mut b)) => {
                b.extend_from_slice(&piece);
                (a0, b)
            }
            None => (a, piece),
        };
        match std::str::from_utf8(&buf) {
            Ok(t) => emit(&mut text, a0, e, t),
            // Cut in the middle of a character: wait for the rest.
            Err(x) if x.error_len().is_none() => {
                pending = Some((a0, e, std::mem::take(&mut buf)));
            }
            Err(_) => emit(&mut text, a0, e, &String::from_utf8_lossy(&buf)),
        }
    }
    if let Some((a0, e, b)) = pending {
        emit(&mut text, a0, e, &String::from_utf8_lossy(&b));
    }
    text
}

// ---- talking to Ask Lara ----------------------------------------------------------------------

/// The recognition model to use for talking to Lara: the most accurate one installed, English ones first.
pub fn dictation_model() -> Option<String> {
    ["small.en", "base.en", "small", "base", "tiny.en", "tiny"].iter().find(|m| model_path(m).is_file()).map(|m| m.to_string())
}

/// Words as one line of text.
pub fn words_to_text(words: &[Heard]) -> String {
    let mut out = String::new();
    for t in words.iter().map(|w| w.text.trim()).filter(|t| !t.is_empty()) {
        // "I" + "'m" is one word; so are "don" + "'t".
        if !out.is_empty() && !t.starts_with(['\'', '\u{2019}']) {
            out.push(' ');
        }
        out.push_str(t);
    }
    out
}

/// Write down what is said in a recording, for the chat box.
pub fn dictate(path: &str) -> Result<String, String> {
    let model = dictation_model().ok_or("No speech recognition model is installed yet. Download one in the Speech tab (base.en is a good choice), then try again.")?;
    let text = words_to_text(&transcribe(path, &model, "auto")?);
    // Whisper writes silence as a marker such as [BLANK_AUDIO], sometimes broken into pieces.
    let letters: String = text.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_uppercase();
    if text.trim().is_empty() || matches!(letters.as_str(), "BLANKAUDIO" | "SILENCE" | "NOSPEECH" | "MUSIC") {
        return Err("I did not catch anything. Check the microphone and speak a little closer.".into());
    }
    Ok(text)
}

// ---- reading text aloud --------------------------------------------------------------------

fn powershell(script: &str) -> Result<String, String> {
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().map_err(|e| format!("Lara could not start PowerShell to use the computer's voices ({e})."))?;
    if !out.status.success() {
        return Err(format!("The computer's voice failed: {}", String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("no reason given")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Natural neural voices (Piper, free and offline): models in Lara's voices folder, spoken by Lara's own Piper.
const NEURAL: &str = "Neural: ";

fn voices_dir() -> std::path::PathBuf {
    crate::settings::data_dir().join("voices")
}

fn piper_exe() -> Option<std::path::PathBuf> {
    let p = crate::settings::data_dir().join("tools").join("py").join(if cfg!(windows) { "Scripts/piper.exe" } else { "bin/piper" });
    p.is_file().then_some(p)
}

/// The neural voices installed: (name shown, model file, language code).
fn neural_voices() -> Vec<(String, std::path::PathBuf, String)> {
    if piper_exe().is_none() {
        return vec![];
    }
    let mut v: Vec<(String, std::path::PathBuf, String)> = std::fs::read_dir(voices_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "onnx") && p.with_extension("onnx.json").is_file())
        .map(|p| {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let lang = stem.split('-').next().unwrap_or("").replace('_', "-");
            (format!("{NEURAL}{stem}"), p, lang)
        })
        .collect();
    v.sort();
    v
}

/// The voices of an installed add-on, as it lists them: id, name, culture and gender. Asked once for each install.
fn addon_voices() -> Vec<Value> {
    static KNOWN: Mutex<Option<(Value, Vec<Value>)>> = Mutex::new(None);
    let Some(addon) = crate::addons::provider("voice-list") else { return vec![] };
    let key = json!([addon["id"], addon["installedAt"]]);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if known.as_ref().is_none_or(|(k, _)| *k != key) {
        let said = crate::addons::job("voice-list", &[]).and_then(|mut c| c.output().ok()).filter(|o| o.status.success());
        let list: Vec<Value> = said.and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
        if list.is_empty() {
            return vec![];
        }
        *known = Some((key, list));
    }
    known.as_ref().map(|(_, l)| l.clone()).unwrap_or_default()
}

/// The add-on voice with this name. With no name: its first one for the language of the words.
fn addon_voice(name: &str, text: &str) -> Option<Value> {
    let list = addon_voices();
    if name.is_empty() {
        let hindi = text.chars().any(|c| ('\u{0900}'..='\u{097F}').contains(&c));
        return list.iter().find(|v| !hindi || v["culture"] == "hi-IN").cloned();
    }
    list.into_iter().find(|v| v["name"] == name)
}

pub fn voices() -> Result<Value, String> {
    // Natural neural voices first: they sound like a person; the system voices sound like a machine.
    let mut list: Vec<Value> = addon_voices().into_iter().map(|v| json!({ "name": v["name"], "culture": v["culture"], "gender": v["gender"], "quality": "natural (neural)" })).collect();
    list.extend(neural_voices().into_iter().map(|(n, _, lang)| json!({ "name": n, "culture": lang, "gender": "", "quality": "natural (neural)" })));
    let out = if cfg!(target_os = "macos") { list.extend(mac_voices()); String::new() } else { powershell("Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.GetInstalledVoices() | ForEach-Object { $_.VoiceInfo.Name + '|' + $_.VoiceInfo.Culture + '|' + $_.VoiceInfo.Gender }").unwrap_or_default() };
    list.extend(out.lines().filter_map(|l| {
        let p: Vec<&str> = l.trim().split('|').collect();
        (p.len() == 3).then(|| json!({ "name": p[0], "culture": p[1], "gender": p[2], "quality": "robotic (system)" }))
    }));
    if list.is_empty() {
        return Err("No voices are installed on this computer.".into());
    }
    Ok(json!(list))
}

/// The voices that come with macOS, from lines such as `Samantha            en_US    # Hello! My name is Samantha.`
fn mac_voices() -> Vec<Value> {
    let out = Command::new("say").args(["-v", "?"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let mut list: Vec<Value> = out.lines().filter_map(|l| {
        let (name, lang) = l.split('#').next()?.trim().rsplit_once(char::is_whitespace)?;
        Some(json!({ "name": name.trim(), "culture": lang.replace('_', "-"), "gender": "", "quality": "system" }))
    }).collect();
    // English first, and the voices made for fun or for old Macs last.
    const NOVELTY: &[&str] = &["Albert", "Bad News", "Bahh", "Bells", "Boing", "Bubbles", "Cellos", "Fred", "Good News", "Jester", "Junior", "Kathy", "Organ", "Ralph", "Superstar", "Trinoids", "Whisper", "Wobble", "Zarvox"];
    list.sort_by_key(|v| (NOVELTY.contains(&v["name"].as_str().unwrap_or("")), !v["culture"].as_str().unwrap_or("").starts_with("en")));
    list
}

/// Read text aloud with a macOS voice.
fn mac_say(text: &str, voice: &str, pitch: &str, pace: f64, wav: &Path) -> Result<(), String> {
    let words = std::env::temp_dir().join(format!("lara-words-{}-{}.txt", std::process::id(), crate::agent::unique()));
    // The voices read [[...]] as instructions, so none may come from the text itself.
    let plain = text.replace("[[", "[ [");
    let tune = match pitch { "extraLow" => "[[pbas -12]] ", "low" => "[[pbas -6]] ", "high" => "[[pbas +6]] ", "extraHigh" => "[[pbas +12]] ", _ => "" };
    std::fs::write(&words, format!("{tune}{plain}")).map_err(|e| e.to_string())?;
    let mut c = Command::new("say");
    if !voice.is_empty() {
        c.args(["-v", voice]);
    }
    let out = c.args(["-r", &format!("{:.0}", 175.0 * pace.clamp(0.5, 2.0)), "--file-format=WAVE", "--data-format=LEI16@22050", "-o"]).arg(wav).arg("-f").arg(&words).output();
    let _ = std::fs::remove_file(&words);
    let out = out.map_err(|e| format!("Lara could not use the computer's voices ({e})."))?;
    if out.status.success() && wav.is_file() { Ok(()) } else { Err(format!("The computer's voice failed: {}", String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("no reason given"))) }
}

fn xml(x: &str) -> String {
    x.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Read text aloud into a .wav file. Returns the path and the length in seconds.
pub fn speak(text: &str, voice: &str, pitch: &str, pace: f64, dir: Option<&str>) -> Result<(String, f64), String> {
    let folder = dir_in("speech", dir)?;
    let tag = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (text, voice, pitch, (pace * 1000.0) as i64).hash(&mut h);
        h.finish()
    };
    let wav = folder.join(format!("speech-{tag:016x}.wav"));
    if let Some(v) = addon_voice(voice, text) {
        if !wav.is_file() {
            let words = std::env::temp_dir().join(format!("lara-words-{}-{}.txt", std::process::id(), crate::agent::unique()));
            std::fs::write(&words, text).map_err(|e| e.to_string())?;
            let vars = [("text", words.display().to_string()), ("out", wav.display().to_string()), ("voice", v["id"].as_str().unwrap_or("").to_string()), ("pace", format!("{:.2}", pace.clamp(0.5, 2.0)))];
            let made = crate::addons::run_job("voice-make", &vars, &std::sync::atomic::AtomicBool::new(false), &mut |_| {});
            let _ = std::fs::remove_file(&words);
            if let Err(e) = made {
                let _ = std::fs::remove_file(&wav);
                return Err(format!("The voice failed: {e}"));
            }
        }
        let info = crate::ffmpeg::probe(&wav.to_string_lossy())?;
        return Ok((wav.to_string_lossy().to_string(), info["duration"].as_f64().unwrap_or(0.0)));
    }
    // A neural voice: Piper reads the text (pace is the inverse of its phoneme length; pitch is the model's own).
    if let Some(name) = voice.strip_prefix(NEURAL) {
        if !wav.is_file() {
            let model = voices_dir().join(format!("{name}.onnx"));
            let exe = piper_exe().ok_or("The neural voices need the Piper in Lara's tools folder; it is not installed.")?;
            if !model.is_file() {
                return Err(format!("There is no neural voice called {name}."));
            }
            let mut child = std::process::Command::new(exe)
                .arg("-m").arg(&model).arg("-f").arg(&wav)
                .args(["--length-scale", &format!("{:.3}", 1.0 / pace.clamp(0.5, 2.0)), "--sentence-silence", "0.25"])
                .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped())
                .spawn().map_err(|e| e.to_string())?;
            child.stdin.take().ok_or("Piper did not start.")?.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            let out = child.wait_with_output().map_err(|e| e.to_string())?;
            if !out.status.success() || !wav.is_file() {
                let _ = std::fs::remove_file(&wav);
                return Err(format!("The neural voice failed: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")));
            }
        }
        let info = crate::ffmpeg::probe(&wav.to_string_lossy())?;
        return Ok((wav.to_string_lossy().to_string(), info["duration"].as_f64().unwrap_or(0.0)));
    }
    if cfg!(target_os = "macos") && !wav.is_file() {
        mac_say(text, voice, pitch, pace, &wav).inspect_err(|_| { let _ = std::fs::remove_file(&wav); })?;
    }
    if !wav.is_file() {
        let pitch_name = match pitch { "extraLow" => "x-low", "low" => "low", "high" => "high", "extraHigh" => "x-high", _ => "medium" };
        let ssml = format!("<speak version=\"1.0\" xmlns=\"http://www.w3.org/2001/10/synthesis\" xml:lang=\"en-US\"><prosody pitch=\"{pitch_name}\">{}</prosody></speak>", xml(text));
        let ssml_file = std::env::temp_dir().join(format!("lara-ssml-{}.xml", std::process::id()));
        std::fs::File::create(&ssml_file).and_then(|mut f| f.write_all(ssml.as_bytes())).map_err(|e| e.to_string())?;
        let rate = (pace.clamp(0.5, 2.0).log2() * 5.0).round() as i32;
        let select = if voice.is_empty() { String::new() } else { format!("$s.SelectVoice('{}');", voice.replace('\'', "''")) };
        let script = format!(
            "Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; {select} $s.Rate={rate}; $s.SetOutputToWaveFile('{}'); $s.SpeakSsml([IO.File]::ReadAllText('{}')); $s.Dispose()",
            wav.display().to_string().replace('\'', "''"),
            ssml_file.display().to_string().replace('\'', "''")
        );
        let r = powershell(&script);
        let _ = std::fs::remove_file(&ssml_file);
        r.map_err(|e| { let _ = std::fs::remove_file(&wav); e })?;
    }
    let info = crate::ffmpeg::probe(&wav.to_string_lossy())?;
    Ok((wav.to_string_lossy().to_string(), info["duration"].as_f64().unwrap_or(0.0)))
}

// ---- recording -----------------------------------------------------------------------------

pub struct Recorder {
    child: Child,
    path: PathBuf,
}

static RECORDING: Mutex<Option<Recorder>> = Mutex::new(None);

/// Names of the microphones FFmpeg can see.
pub fn microphones() -> Vec<String> {
    if cfg!(target_os = "macos") {
        let out = tool("ffmpeg").args(["-hide_banner", "-f", "avfoundation", "-list_devices", "true", "-i", ""]).stderr(Stdio::piped()).output();
        return out.map(|o| mac_microphones(&String::from_utf8_lossy(&o.stderr))).unwrap_or_default();
    }
    let out = tool("ffmpeg").args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"]).stderr(Stdio::piped()).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stderr).to_string()).unwrap_or_default();
    text.lines().filter(|l| l.contains("(audio)")).filter_map(|l| {
        let a = l.find('"')? + 1;
        let b = l[a..].find('"')? + a;
        Some(l[a..b].to_string())
    }).collect()
}

/// The names under "AVFoundation audio devices:", from lines such as `[AVFoundation indev @ 0x1] [0] MacBook Pro Microphone`.
fn mac_microphones(said: &str) -> Vec<String> {
    said.lines().skip_while(|l| !l.contains("audio devices")).skip(1).filter_map(|l| {
        let (n, name) = l.split_once("] [")?.1.split_once("] ")?;
        n.parse::<u32>().ok().map(|_| name.trim().to_string())
    }).collect()
}

/// Start recording. `source` is a microphone name; "lavfi:..." records a generated test sound instead.
pub fn start_recording(source: &str, dir: Option<&str>) -> Result<(), String> {
    let mut slot = RECORDING.lock().unwrap();
    if slot.is_some() {
        return Err("A recording is already running.".into());
    }
    let folder = dir_in("recordings", dir)?;
    let path = folder.join(format!("voice-over-{}.wav", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)));
    let mut cmd = tool("ffmpeg");
    cmd.args(["-y", "-v", "error"]);
    if let Some(gen) = source.strip_prefix("lavfi:") {
        cmd.args(["-re", "-f", "lavfi", "-i", gen]);
    } else {
        let device = if source.is_empty() { microphones().into_iter().next().ok_or("No microphone was found.")? } else { source.to_string() };
        if cfg!(target_os = "macos") {
            cmd.args(["-f", "avfoundation", "-i", &format!(":{device}")]);
        } else {
            cmd.args(["-f", "dshow", "-i", &format!("audio={device}")]);
        }
    }
    cmd.args(["-ar", "48000", "-ac", "2"]).arg(&path).stdin(Stdio::piped());
    let child = cmd.spawn().map_err(|e| format!("Lara could not start the recording ({e})."))?;
    *slot = Some(Recorder { child, path });
    Ok(())
}

/// Stop recording. Returns the file and its length, or None when `discard` is set.
pub fn stop_recording(discard: bool) -> Result<Option<(String, f64)>, String> {
    let Some(mut r) = RECORDING.lock().unwrap().take() else { return Err("No recording is running.".into()) };
    if let Some(mut stdin) = r.child.stdin.take() {
        let _ = stdin.write_all(b"q");
    }
    let _ = r.child.wait();
    if discard {
        let _ = std::fs::remove_file(&r.path);
        return Ok(None);
    }
    let info = crate::ffmpeg::probe(&r.path.to_string_lossy()).map_err(|_| "Nothing was recorded.".to_string())?;
    Ok(Some((r.path.to_string_lossy().to_string(), info["duration"].as_f64().unwrap_or(0.0))))
}

pub fn recording() -> bool {
    RECORDING.lock().unwrap().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_characters_from_the_recogniser_are_joined() {
        // Two whole Urdu words, then one character cut in two across lines, as whisper writes them a token at a time.
        let mut b: Vec<u8> = vec![];
        b.extend_from_slice("{\"start\":0,\"end\":270,\"text\":\"\u{6a9}\u{6cc}\"}\n".as_bytes());
        b.extend_from_slice("{\"start\":270,\"end\":480,\"text\":\"\u{627}\"}\n".as_bytes());
        let m = "\u{645}".as_bytes();
        b.extend_from_slice(b"{\"start\":480,\"end\":600,\"text\":\"");
        b.push(m[0]);
        b.extend_from_slice(b"\"}\n{\"start\":600,\"end\":700,\"text\":\"");
        b.push(m[1]);
        b.extend_from_slice(b"\"}\n");
        let words = parse_words(&mend(&b));
        let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["\u{6a9}\u{6cc}", "\u{627}", "\u{645}"], "{words:?}");
        assert_eq!((words[2].start, words[2].end), (0.48, 0.7));
        // Plain English is read as before.
        let en = parse_words(&mend(b"{\"start\":0,\"end\":500,\"text\":\" Hello\"}\n{\"start\":500,\"end\":600,\"text\":\",\"}\n"));
        assert_eq!(en.len(), 1);
        assert_eq!(en[0].text, "Hello,");
    }

    #[test]
    fn what_mac_programs_say_is_read() {
        let mics = "[AVFoundation indev @ 0x1] AVFoundation video devices:\n[AVFoundation indev @ 0x1] [0] FaceTime HD Camera\n[AVFoundation indev @ 0x1] AVFoundation audio devices:\n[AVFoundation indev @ 0x1] [0] MacBook Pro Microphone\n[AVFoundation indev @ 0x1] [1] Mic [USB]\n: Input/output error\n";
        assert_eq!(mac_microphones(mics), ["MacBook Pro Microphone", "Mic [USB]"]);
        let m = "\u{645}".as_bytes();
        let token = |a: u32, b: u32, t: &[u8]| [format!("\t\t{{\n\t\t\t\"timestamps\": {{\n\t\t\t\t\"from\": \"00:00:00,000\",\n\t\t\t\t\"to\": \"00:00:00,290\"\n\t\t\t}},\n\t\t\t\"offsets\": {{\n\t\t\t\t\"from\": {a},\n\t\t\t\t\"to\": {b}\n\t\t\t}},\n\t\t\t\"text\": \"").as_bytes(), t, b"\"\n\t\t},\n"].concat();
        let all = [token(0, 290, b" Hello"), token(290, 400, b","), token(400, 500, &m[..1]), token(500, 600, &m[1..])].concat();
        let words = parse_words(&mend(&token_lines(&all)));
        assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["Hello,", "\u{645}"]);
        assert_eq!((words[1].start, words[1].end), (0.4, 0.6));
        // A rare word comes in pieces; the space before a piece says where the next word starts.
        let all = [token(0, 100, b" from"), token(100, 200, b" L"), token(200, 300, b"ira"), token(300, 350, b","), token(350, 400, b" the")].concat();
        let words = parse_words(&mend(&token_lines(&all)));
        assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["from", "Lira,", "the"]);
        assert_eq!((words[1].start, words[1].end), (0.1, 0.35));
    }

    /// Speak a sentence with the computer's voice, then let Whisper write it down, as the chat's microphone does.
    #[test]
    fn what_is_said_comes_back_as_text() {
        if dictation_model().is_none() || voices().is_err() {
            eprintln!("no recognition model or no system voice; skipping");
            return;
        }
        let dir = std::env::temp_dir().join(format!("lara-dictate-{}", std::process::id()));
        let (wav, _) = speak("Cut the first clip at two seconds.", "", "medium", 1.0, Some(&dir.to_string_lossy())).unwrap();
        let text = dictate(&wav).unwrap().to_lowercase();
        assert!(text.contains("cut") && text.contains("clip") && text.contains("second"), "{text}");
        // Silence gives a plain message rather than an empty box.
        let quiet = dir.join("quiet.wav");
        tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=16000:cl=mono", "-t", "2"]).arg(&quiet).status().unwrap();
        let e = dictate(&quiet.to_string_lossy()).unwrap_err();
        assert!(e.contains("did not catch"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spoken_words_join_into_a_sentence() {
        let w = |t: &str| Heard { text: t.into(), start: 0.0, end: 0.0 };
        assert_eq!(words_to_text(&[w("I"), w("'m"), w("ready,"), w("don"), w("'t"), w(" wait.")]), "I'm ready, don't wait.");
    }

    #[test]
    fn recognised_words_are_tidied() {
        let raw = "{\"start\":150,\"end\":300,\"text\":\"Hello\"}\n{\"start\":300,\"end\":780,\"text\":\"everyone\"}\n{\"start\":780,\"end\":960,\"text\":\".\"}\n{\"start\":960,\"end\":1200,\"text\":\"[MUSIC]\"}\n{\"start\":2900,\"end\":3040,\"text\":\"we\"}\n{\"start\":2971,\"end\":3131,\"text\":\"we\"}\n{\"start\":3131,\"end\":3371,\"text\":\"are\"}\nnot json\n";
        let w = parse_words(raw);
        let texts: Vec<&str> = w.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, vec!["Hello", "everyone.", "we", "are"]);
        assert_eq!((w[1].start, w[1].end), (0.3, 0.96));
        assert_eq!(w[2].end, 3.131, "the repeat was folded in");
    }

    #[test]
    fn a_computer_voice_reads_text_and_a_recording_can_be_made() {
        // These need Windows voices and FFmpeg; skip quietly where they are missing.
        let Ok(list) = voices() else { return };
        assert!(!list.as_array().unwrap().is_empty());
        let dir = std::env::temp_dir().join("lara-speech-test");
        let (path, dur) = speak("Testing one two three.", "", "default", 1.0, dir.to_str()).unwrap();
        assert!(dur > 1.0 && dur < 6.0, "{dur}");
        let (_, faster) = speak("Testing one two three.", "", "default", 2.0, dir.to_str()).unwrap();
        assert!(faster < dur * 0.85, "{faster} vs {dur}");
        assert!(Path::new(&path).is_file());

        start_recording("lavfi:sine=frequency=440:duration=10", dir.to_str()).unwrap();
        assert!(start_recording("lavfi:sine", dir.to_str()).is_err());
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let (file, secs) = stop_recording(false).unwrap().unwrap();
        assert!(secs > 0.8 && secs < 3.0, "{secs}");
        assert!(Path::new(&file).is_file());
        start_recording("lavfi:sine", dir.to_str()).unwrap();
        assert!(stop_recording(true).unwrap().is_none());
        assert!(!recording());
    }
}

#[cfg(test)]
mod neural_tests {
    #[test]
    #[ignore]
    fn live_neural_voice_speaks() {
        let v = super::voices().unwrap();
        let first = v[0]["name"].as_str().unwrap().to_string();
        assert!(first.starts_with(super::NEURAL), "neural voices come first: {v}");
        let (wav, secs) = super::speak("Sunlight enters a single drop of rain.", &format!("{}en_US-ryan-high", super::NEURAL), "default", 1.0, None).unwrap();
        assert!(secs > 1.0, "{wav} {secs}");
        println!("{wav} {secs}");
    }
}
