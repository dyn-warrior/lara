//! Lara's editing engine. No windows, no files, no video decoding: only the project and the
//! commands that change it. Everything the app, the search box and the AI can do is a command
//! in [`commands`], so there is exactly one way to make each change and each one can be undone.

pub mod ai;
pub mod commands;
pub mod effects;
pub mod remix;
pub mod render_cache;
pub mod grade;
pub mod diag;
pub mod exporting;
pub mod graphics;
pub mod interchange;
pub mod multicam;
pub mod prefs;
pub mod model;
pub mod ops;
pub mod time;

use model::{Id, Project};
use serde_json::{json, Value};
use time::{Tick, TPS};

/// Something the user asked for could not be done. The text is shown to the user as is.
#[derive(Debug, Clone, PartialEq)]
pub struct EditError(pub String);

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for EditError {}

pub type Result<T> = std::result::Result<T, EditError>;

#[macro_export]
macro_rules! bail {
    ($($t:tt)*) => { return Err($crate::EditError(format!($($t)*))) };
}

/// A file open in the source monitor, with its own playhead and In and Out points.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub media: Id,
    pub playhead: Tick,
    pub mark_in: Option<Tick>,
    pub mark_out: Option<Tick>,
    /// Separate In and Out points for the picture and for the sound.
    pub split: model::SplitMarks,
}

/// Which side of a cut is being trimmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrimSide {
    /// The start of the clip after the cut.
    In,
    /// The end of the clip before the cut.
    Out,
    /// The cut itself.
    Both,
}

impl TrimSide {
    pub fn name(self) -> &'static str {
        match self {
            TrimSide::In => "in",
            TrimSide::Out => "out",
            TrimSide::Both => "both",
        }
    }
}

/// A cut chosen for trimming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrimPoint {
    pub track: Id,
    pub at: Tick,
    pub side: TrimSide,
}

/// Trimming by playing: the playhead moves at `speed` from the chosen cut.
#[derive(Clone, Copy, Debug)]
pub struct Dynamic {
    pub speed: f64,
    pub from: Tick,
}

struct Step {
    label: String,
    state: Project,
}

struct Group {
    label: String,
    before: Project,
    depth: u32,
}

/// One open project and everything about the editing session around it.
pub struct Session {
    pub project: Project,
    pub playhead: Tick,
    pub selection: Vec<Id>,
    /// Edges stick to nearby cuts, markers and the playhead while dragging.
    pub snapping: bool,
    pub path: Option<String>,
    pub dirty: bool,
    /// Goes up every time anything changes, so a window knows when to redraw.
    pub revision: u64,
    undo: Vec<Step>,
    redo: Vec<Step>,
    group: Option<Group>,
    /// Copied clips, each with the sort of track it came from and its row among those tracks.
    pub(crate) find_term: String,
    /// Captions picked in the caption list.
    pub caption_sel: Vec<Id>,
    /// Words picked in the transcript, as positions in the sequence transcript.
    pub word_sel: Option<(usize, usize)>,
    /// The file open in the source monitor.
    pub source: Option<Source>,
    /// A voice-over being recorded: (track id, timeline start).
    /// Layers picked in the graphic being edited.
    pub gfx_sel: Vec<usize>,
    /// The mask being edited: (clip, mask).
    pub mask_sel: Option<(Id, Id)>,
    /// How the camera grid looks.
    pub mc: multicam::McView,
    /// Live cutting: (multicam clip, where it began on the timeline).
    pub mc_rec: Option<(Id, Tick)>,
    /// Items picked in the library (files and folders).
    pub lib_sel: Vec<Id>,
    /// Settings of the person: preferences and keyboard shortcuts.
    pub prefs: prefs::Prefs,
    /// Where the file browser is and what is chosen in it.
    pub nav: commands::browser::Nav,
    /// Exports waiting to be done, being done and done.
    pub queue: Vec<commands::exporting::QueueItem>,
    pub queue_seq: u64,
    pub queue_active: bool,
    /// The log, background jobs and timings.
    pub diag: diag::Diag,
    pub recording_voice: Option<(Id, Tick)>,
    /// An empty stretch of a track picked on the timeline: (track, start, end).
    pub gap_sel: Option<(Id, Tick, Tick)>,
    /// The effect being worked on in the clip's settings: (clip, effect).
    pub effect_sel: Option<(Id, Id)>,
    /// Markers copied with the clips: (distance from the first copied clip, marker).
    pub(crate) clipboard_markers: Vec<(Tick, model::Marker)>,
    /// Sound plays briefly while the playhead is dragged.
    pub scrubbing: bool,
    pub(crate) trim_sel: Vec<TrimPoint>,
    pub(crate) dynamic: Option<Dynamic>,
    /// Mixer controls being held right now.
    pub(crate) touching: std::collections::HashSet<String>,
    /// Moves made while playing are being written as automation.
    pub recording: bool,
    pub(crate) clipboard: Vec<(model::TrackKind, usize, model::Clip)>,
}

impl Default for Session {
    fn default() -> Self {
        Session::new("Untitled")
    }
}

impl Session {
    pub fn new(name: &str) -> Session {
        Session {
            project: Project::new(name),
            playhead: 0,
            selection: vec![],
            snapping: true,
            path: None,
            dirty: false,
            revision: 0,
            undo: vec![],
            redo: vec![],
            group: None,
            find_term: String::new(),
            caption_sel: vec![],
            word_sel: None,
            source: None,
            gfx_sel: vec![],
            mask_sel: None,
            mc: multicam::McView::default(),
            mc_rec: None,
            lib_sel: vec![],
            prefs: prefs::Prefs::default(),
            nav: Default::default(),
            queue: vec![],
            queue_seq: 0,
            queue_active: false,
            diag: diag::Diag::default(),
            recording_voice: None,
            gap_sel: None,
            effect_sel: None,
            clipboard_markers: vec![],
            scrubbing: false,
            trim_sel: vec![],
            dynamic: None,
            touching: Default::default(),
            recording: false,
            clipboard: vec![],
        }
    }

    /// Run one command by its id. A command that fails leaves the project untouched.
    pub fn run(&mut self, id: &str, params: &Value) -> Result<Value> {
        let started = std::time::Instant::now();
        let was = self.playhead;
        let out = self.run_command(id, params);
        if out.is_ok() && self.playhead != was {
            self.follow_playhead();
        }
        self.diag.timed(id, started.elapsed().as_micros() as u64);
        match &out {
            Err(e) => self.diag.log("error", format!("{id}: {}", e.0)),
            Ok(v) => {
                for w in v.get("warnings").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                    self.diag.log("warning", format!("{id}: {w}"));
                }
            }
        }
        out
    }

    /// With "selection follows playhead" on, the clips under the playhead on targeted tracks are the selection.
    pub fn follow_playhead(&mut self) {
        if !self.project.seq.options.selection_follows_playhead {
            return;
        }
        let at = self.playhead;
        self.selection = self.project.seq.tracks.iter().filter(|t| t.target).flat_map(|t| t.clips.iter()).filter(|c| c.start <= at && at < c.end()).map(|c| c.id).collect();
    }

    fn run_command(&mut self, id: &str, params: &Value) -> Result<Value> {
        let Some(cmd) = commands::find(id) else { bail!("Lara has no command called \"{id}\".") };
        self.revision += 1;
        if !cmd.edits {
            return (cmd.run)(self, params);
        }
        let before = self.project.clone();
        match (cmd.run)(self, params) {
            Ok(v) => {
                if self.project != before {
                    self.record(cmd.title, before);
                }
                self.tidy();
                Ok(v)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    fn record(&mut self, label: &str, before: Project) {
        self.dirty = true;
        if self.group.is_some() {
            return;
        }
        self.undo.push(Step { label: label.to_string(), state: before });
        self.redo.clear();
    }

    /// Drop selected clips that no longer exist and keep the playhead on a frame.
    fn tidy(&mut self) {
        let seq = &self.project.seq;
        self.selection.retain(|id| seq.find(*id).is_some());
        self.playhead = seq.fps.snap(self.playhead.max(0));
        if self.project.media.iter().any(|m| m.seq.is_some()) {
            self.project.sync_sequence_items();
        }
        render_cache::refresh(&mut self.project);
    }

    /// Start a set of changes that will undo as one step (a drag, or one AI turn).
    pub fn begin_group(&mut self, label: &str) {
        match &mut self.group {
            Some(g) => g.depth += 1,
            None => self.group = Some(Group { label: label.to_string(), before: self.project.clone(), depth: 1 }),
        }
    }

    /// A set of changes is being collected into one undo step.
    pub fn grouping(&self) -> bool {
        self.group.is_some()
    }

    pub fn end_group(&mut self) {
        let Some(g) = &mut self.group else { return };
        g.depth -= 1;
        if g.depth > 0 {
            return;
        }
        let g = self.group.take().unwrap();
        if g.before != self.project {
            self.undo.push(Step { label: g.label, state: g.before });
            self.redo.clear();
        }
    }

    pub fn undo(&mut self) -> Result<String> {
        let Some(step) = self.undo.pop() else { bail!("There is nothing to undo.") };
        let now = std::mem::replace(&mut self.project, step.state);
        self.redo.push(Step { label: step.label.clone(), state: now });
        self.trim_sel.clear();
        self.dynamic = None;
        self.dirty = true;
        self.tidy();
        Ok(step.label)
    }

    /// What can be undone, newest first.
    pub fn history(&self) -> Vec<String> {
        self.undo.iter().rev().map(|s| s.label.clone()).collect()
    }

    pub fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn drop_redo(&mut self) {
        self.redo.clear();
    }

    pub fn redo(&mut self) -> Result<String> {
        let Some(step) = self.redo.pop() else { bail!("There is nothing to redo.") };
        let now = std::mem::replace(&mut self.project, step.state);
        self.undo.push(Step { label: step.label.clone(), state: now });
        self.trim_sel.clear();
        self.dynamic = None;
        self.dirty = true;
        self.tidy();
        Ok(step.label)
    }

    /// Everything a window needs to draw the editor.
    pub fn view(&self) -> Value {
        json!({
            "project": self.project,
            "playhead": self.playhead,
            "selection": self.selection,
            "snapping": self.snapping,
            "duration": self.project.seq.duration(),
            "canUndo": !self.undo.is_empty(),
            "canRedo": !self.redo.is_empty(),
            "undoLabel": self.undo.last().map(|s| s.label.clone()),
            "redoLabel": self.redo.last().map(|s| s.label.clone()),
            "canPaste": !self.clipboard.is_empty(),
            "trim": self.trim_sel.iter().map(|p| json!({"track": p.track, "at": p.at, "side": p.side.name()})).collect::<Vec<_>>(),
            "dynamic": self.dynamic.map(|d| d.speed),
            "captionSel": self.caption_sel,
            "wordSel": self.word_sel,
            "source": self.source.as_ref().map(|s| json!({"media": s.media, "playhead": s.playhead, "markIn": s.mark_in, "markOut": s.mark_out, "split": s.split})),
            "renderBar": render_cache::segments(&self.project, 0, self.project.seq.duration()).iter().filter(|x| x.state == "needs" || x.state == "rendered").map(|x| json!({"start": x.start, "end": x.end, "state": x.state})).collect::<Vec<_>>(),
            "gapSel": self.gap_sel.map(|(t, a, b)| json!({"track": t, "start": a, "end": b})),
            "effectSel": self.effect_sel,
            "throughEdits": if self.project.seq.options.show_through_edits { json!(commands::sequence::through_edits(&self.project.seq).iter().map(|(t, at)| json!({"track": t, "at": at})).collect::<Vec<_>>()) } else { json!([]) },
            "duplicateFrames": if self.project.seq.options.show_duplicate_frames { commands::sequence::duplicate_frames(&self.project) } else { json!([]) },
            "recordingVoice": self.recording_voice.map(|(t, at)| json!({"track": t, "at": at})),
            "scrubbing": self.scrubbing,
            "gfxSel": self.gfx_sel,
            "maskSel": self.mask_sel,
            "mc": self.mc,
            "mcRec": self.mc_rec,
            "libSel": self.lib_sel,
            "exportQueue": { "active": self.queue_active, "items": self.queue.iter().map(|q| q.json()).collect::<Vec<_>>() },
            "exportFavorites": self.prefs.export_favorites,
            "keys": self.prefs.shortcuts,
            "prefs": self.prefs.values,
            "dirty": self.dirty,
            "path": self.path,
            "revision": self.revision,
            "tps": TPS,
        })
    }

    /// Take another session's project and state, keeping what belongs to the person: settings, log and export queue.
    pub fn replace_with(&mut self, mut other: Session) {
        other.prefs = std::mem::take(&mut self.prefs);
        other.diag = std::mem::take(&mut self.diag);
        other.queue = std::mem::take(&mut self.queue);
        other.queue_seq = self.queue_seq;
        other.queue_active = self.queue_active;
        other.revision = self.revision + 1;
        commands::prefs::apply(&mut other, false);
        *self = other;
    }

    /// The project as text for an automatic copy: the same file, with where it came from.
    pub fn to_autosave_text(&self) -> String {
        serde_json::to_string(&json!({ "lara": 1, "project": self.project, "origin": self.path, "name": self.project.name })).unwrap_or_default()
    }

    /// The project as text, ready to write to a `.lara` file.
    pub fn to_file_text(&self) -> String {
        serde_json::to_string_pretty(&json!({ "lara": 1, "project": self.project })).unwrap_or_default()
    }

    pub fn from_file_text(text: &str) -> Result<Session> {
        let v: Value = serde_json::from_str(text).map_err(|_| EditError("This is not a Lara project file.".into()))?;
        if v.get("lara").and_then(Value::as_u64).is_none() {
            bail!("This is not a Lara project file.");
        }
        let project: Project = serde_json::from_value(v["project"].clone())
            .map_err(|e| EditError(format!("This project file is damaged or from a newer Lara ({e}).")))?;
        let mut s = Session::new("");
        s.project = project;
        render_cache::refresh(&mut s.project);
        Ok(s)
    }
}

#[cfg(test)]
mod tests;
