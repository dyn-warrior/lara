//! What a Lara project is made of.

use crate::time::{Fps, Tick, TPS};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Id = u64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub name: String,
    pub media: Vec<Media>,
    pub seq: Sequence,
    pub next_id: Id,
    /// When on, deleting a clip closes the hole it leaves.
    #[serde(default = "yes")]
    pub snap_together: bool,
    /// The change-over added by "add default transition".
    #[serde(default)]
    pub default_transition: Option<String>,
    /// Saved sound-type settings: name to (sound type, settings).
    #[serde(default)]
    pub sound_presets: BTreeMap<String, (String, BTreeMap<String, f64>)>,
    /// Colour tables brought in from files.
    #[serde(default)]
    pub luts: Vec<LutEntry>,
    /// Colours saved in the palette: (hex colour, name).
    #[serde(default)]
    pub custom_colors: Vec<(String, String)>,
    /// What each label colour is called.
    #[serde(default)]
    pub label_names: BTreeMap<String, String>,
    #[serde(default)]
    pub label_presets: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub effect_presets: BTreeMap<String, EffectPreset>,
    /// The colour space the sequence is edited in.
    #[serde(default = "rec709")]
    pub working_space: String,
    /// Voice-over recording settings.
    #[serde(default)]
    pub voiceover: VoiceOver,
    /// Graphics saved as templates.
    #[serde(default)]
    pub templates: BTreeMap<String, GraphicTemplate>,
    /// Folders of the library.
    #[serde(default)]
    pub bins: Vec<Bin>,
    /// Notes about the project.
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub lib: LibView,
    #[serde(default)]
    pub freeform: FreeForm,
    /// Saved ways of showing the library, in places 1 to 10.
    #[serde(default)]
    pub view_presets: BTreeMap<u32, ViewPreset>,
    /// Proxy files play in place of the originals while on.
    #[serde(default)]
    pub proxies_on: bool,
    #[serde(default)]
    pub ingest: Ingest,
    /// Folders chosen for the project's own files: captured, autoSave.
    #[serde(default)]
    pub scratch: BTreeMap<String, String>,
    /// Stretches of the timeline drawn ahead of time into files.
    #[serde(default)]
    pub render_cache: Vec<RenderEntry>,
    /// The other sequences. `seq` is the one open for editing; these wait their turn (or are nested inside others).
    #[serde(default)]
    pub others: Vec<Sequence>,
    /// The sequences open in timeline tabs, left to right (by sequence id). The one in `seq` is always among them.
    #[serde(default)]
    pub tabs: Vec<Id>,
}

/// A stretch of the timeline drawn into a file (picture) or a sound file, good while its fingerprint still matches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderEntry {
    pub id: Id,
    /// "video" or "audio".
    pub kind: String,
    pub start: Tick,
    pub end: Tick,
    /// The fingerprint of what it was made from, as text.
    pub signature: String,
    pub file: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    /// Whether the fingerprint still matches the timeline now.
    #[serde(default)]
    pub valid: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceOver {
    /// The microphone to record from; empty means the computer's default.
    pub source: String,
    pub input_channel: u32,
    pub name: String,
    pub countdown_cues: bool,
    pub preroll: f64,
    pub postroll: f64,
}

impl Default for VoiceOver {
    fn default() -> VoiceOver {
        VoiceOver { source: String::new(), input_channel: 1, name: "Voice-over".into(), countdown_cues: true, preroll: 3.0, postroll: 1.0 }
    }
}

pub fn rec709() -> String {
    "rec709".into()
}

fn yes() -> bool {
    true
}
fn one() -> f64 {
    1.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    pub id: Id,
    pub name: String,
    pub path: String,
    pub kind: MediaKind,
    pub duration: Tick,
    pub width: u32,
    pub height: u32,
    pub fps: Fps,
    pub has_video: bool,
    pub has_audio: bool,
    /// How the numbers in the file map to colour.
    #[serde(default = "rec709")]
    pub color_space: String,
    #[serde(default)]
    pub transcript: Option<Transcript>,
    /// The time of day (timecode) the file starts at, in seconds, when the camera wrote one.
    #[serde(default)]
    pub start: Option<f64>,
    /// The folder of the library it sits in.
    #[serde(default)]
    pub bin: Option<Id>,
    /// Notes about the file: Description, Scene, Shot, Log Note, Comment, Tape Name, Client, Camera Angle...
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// The part of the file marked in the library.
    #[serde(default)]
    pub mark_in: Option<Tick>,
    #[serde(default)]
    pub mark_out: Option<Tick>,
    /// Set aside on purpose: the clips stay on the timeline but show that the file is not there.
    #[serde(default)]
    pub offline: bool,
    /// A small stand-in file that plays instead of the original while proxies are on.
    #[serde(default)]
    pub proxy: Option<String>,
    /// Size in bytes and time of last change (seconds) when the file was brought in, to notice changes.
    #[serde(default)]
    pub stamp: Option<(u64, u64)>,
    /// Set on a subclip: the file it is a part of. The part is its In and Out marks.
    #[serde(default)]
    pub subclip_of: Option<Id>,
    /// Clips made from a subclip may not be trimmed outside its part.
    #[serde(default)]
    pub sub_restrict: bool,
    /// The moment of the file shown as its picture in the library.
    #[serde(default)]
    pub poster: Option<Tick>,
    /// Set on files Lara made itself: bars, black, matte:#rrggbb, transparent, adjustment, leader or demo:<scene>.
    #[serde(default)]
    pub generated: Option<String>,
    /// Set on the library item that stands for a sequence.
    #[serde(default)]
    pub seq: Option<Id>,
}

impl Media {
    /// A file with every optional detail left out.
    pub fn new(id: Id, name: &str, path: &str, kind: MediaKind) -> Media {
        Media {
            id,
            name: name.to_string(),
            path: path.to_string(),
            kind,
            duration: 0,
            width: 0,
            height: 0,
            fps: Fps::new(30, 1),
            has_video: kind != MediaKind::Audio,
            has_audio: kind == MediaKind::Audio,
            color_space: rec709(),
            transcript: None,
            start: None,
            bin: None,
            fields: BTreeMap::new(),
            mark_in: None,
            mark_out: None,
            offline: false,
            proxy: None,
            stamp: None,
            subclip_of: None,
            sub_restrict: false,
            poster: None,
            generated: None,
            seq: None,
        }
    }

    /// The part of the file a clip made from it starts out with: the whole file, or the part a subclip stands for.
    pub fn default_range(&self) -> (Tick, Tick) {
        if self.subclip_of.is_some() {
            (self.mark_in.unwrap_or(0), self.mark_out.unwrap_or(self.duration).min(self.duration))
        } else {
            (0, self.duration)
        }
    }

    /// The part of the file a clip may be trimmed within.
    pub fn limit_range(&self) -> (Tick, Tick) {
        if self.subclip_of.is_some() && self.sub_restrict { self.default_range() } else { (0, self.duration) }
    }
}

/// A folder in the library. With a search it holds no files of its own: it shows the files that match.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bin {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub parent: Option<Id>,
    #[serde(default)]
    pub search: Option<Search>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchRow {
    pub column: String,
    /// contains, notContains, equals, startsWith, endsWith or isEmpty.
    pub operator: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Search {
    pub rows: Vec<SearchRow>,
    pub match_all: bool,
    pub case_sensitive: bool,
}

/// How the picture-sized "freeform" view of the library is arranged and drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FreeOptions {
    /// Spacing of the grid cards snap to, in pixels.
    pub grid: f64,
    pub snap: bool,
    pub show_names: bool,
    pub show_durations: bool,
    /// Width of a card at size 1, in pixels.
    pub card_size: f64,
}

impl Default for FreeOptions {
    fn default() -> FreeOptions {
        FreeOptions { grid: 20.0, snap: true, show_names: true, show_durations: false, card_size: 120.0 }
    }
}

/// Where cards sit and how big they are: top left corners in pixels, and a size multiplier for each.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Arrangement {
    pub positions: BTreeMap<Id, [f64; 2]>,
    pub sizes: BTreeMap<Id, f64>,
}

/// The cards of one folder (or of the top level), with the arrangements saved for it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FreeBin {
    pub now: Arrangement,
    pub saved: BTreeMap<String, Arrangement>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FreeForm {
    pub options: FreeOptions,
    /// By folder: its id, or "root" for the top level.
    pub bins: BTreeMap<String, FreeBin>,
}

/// A way of showing the library, kept in a numbered place to come back to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewPreset {
    pub name: String,
    pub view: LibView,
    pub options: FreeOptions,
}

/// How the library is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibView {
    /// list, icon or freeform.
    pub view: String,
    pub icon_size: f64,
    pub font_size: String,
    pub preview_area: bool,
    pub thumbnails: bool,
    pub thumbnails_show_effects: bool,
    pub hover_scrub: bool,
    pub thumbnail_controls_all_devices: bool,
    pub sort_column: String,
    pub descending: bool,
    pub columns: Vec<(String, f64)>,
}

impl Default for LibView {
    fn default() -> LibView {
        LibView {
            view: "list".into(),
            icon_size: 1.0,
            font_size: "medium".into(),
            preview_area: true,
            thumbnails: true,
            thumbnails_show_effects: false,
            hover_scrub: true,
            thumbnail_controls_all_devices: false,
            sort_column: "Name".into(),
            descending: false,
            columns: ["Name", "Type", "Duration", "Size", "Frame rate", "Description"].iter().map(|c| (c.to_string(), 120.0)).collect(),
        }
    }
}

/// What happens to files as they are brought in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ingest {
    pub enabled: bool,
    /// copy, transcode, createProxies or copyAndCreateProxies.
    pub action: String,
    pub destination: String,
    pub preset: String,
}

impl Default for Ingest {
    fn default() -> Ingest {
        Ingest { enabled: false, action: "copy".into(), destination: String::new(), preset: "h264_half".into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    Video,
    Audio,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: Id,
    pub kind: TrackKind,
    pub name: String,
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub hidden: bool,
    /// Targeted tracks receive new clips and cuts made without a selection.
    #[serde(default = "yes")]
    pub target: bool,
    /// The mixer strip of a sound track.
    #[serde(default)]
    pub strip: Strip,
    /// Which submix this track plays through. None means straight to the main output.
    #[serde(default)]
    pub output: Option<Id>,
    #[serde(default)]
    pub sends: Vec<Send>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextBody {
    pub content: String,
    /// Height of the letters as a fraction of the frame height.
    pub size: f64,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: Id,
    pub name: String,
    /// The file this clip plays. Empty for text.
    pub media: Option<Id>,
    /// Where the clip starts on the timeline.
    pub start: Tick,
    /// How long it lasts on the timeline.
    pub dur: Tick,
    /// Where in the file it starts playing.
    pub src_in: Tick,
    #[serde(default = "one")]
    pub speed: f64,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Clips that share a link move and trim together (a video and its sound).
    #[serde(default)]
    pub link: Option<Id>,
    /// Position of the centre as a fraction of the frame, measured from the middle.
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    /// 1 fills the frame as far as it can without cropping.
    #[serde(default = "one")]
    pub scale: f64,
    /// Degrees, clockwise.
    #[serde(default)]
    pub rotation: f64,
    /// 0 to 1.
    #[serde(default = "one")]
    pub opacity: f64,
    /// Loudness change in decibels. 0 leaves the sound as recorded.
    #[serde(default)]
    pub volume: f64,
    #[serde(default)]
    pub fade_in: Tick,
    #[serde(default)]
    pub fade_out: Tick,
    #[serde(default)]
    pub text: Option<TextBody>,
    /// A colour tag for finding clips again.
    #[serde(default)]
    pub label: Option<String>,
    /// Grouped clips are selected together.
    #[serde(default)]
    pub group: Option<Id>,
    /// Settings that change over time: "x", "y", "scale", "rotation", "opacity", "volume".
    #[serde(default)]
    pub keys: BTreeMap<String, Vec<Key>>,
    /// Looks and fixes applied to this clip, first to last.
    #[serde(default)]
    pub effects: Vec<Effect>,
    /// How the picture (or sound) changes over from the clip before this one.
    #[serde(default)]
    pub transition: Option<Transition>,
    /// Left to right, -100 to 100. 0 leaves the sound as recorded.
    #[serde(default)]
    pub pan: f64,
    /// How the mixer treats this clip's loudness and pan lanes while changing them: off, read, write, touch or latch.
    #[serde(default = "read_mode")]
    pub mix_mode: String,
    /// What the sound is: dialogue, music, sfx or ambience.
    #[serde(default)]
    pub sound_type: Option<String>,
    /// Sound-type settings for this clip.
    #[serde(default)]
    pub sound_settings: BTreeMap<String, f64>,
    /// Colour grade.
    #[serde(default)]
    pub grade: Option<Grade>,
    /// Set on clips made from typed text.
    #[serde(default)]
    pub tts: Option<Tts>,
    /// Set on graphics: pictures built from layers.
    #[serde(default)]
    pub graphic: Option<Graphic>,
    #[serde(default)]
    pub masks: Vec<Mask>,
    /// Set on multicam clips: several cameras with a record of which is shown.
    #[serde(default)]
    pub multicam: Option<Multicam>,
    /// Notes about the clip.
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// The picture is frozen on this moment of the file (the sound is not).
    #[serde(default)]
    pub hold: Option<Tick>,
    /// The frozen picture also freezes the clip's effects.
    #[serde(default)]
    pub hold_filters: bool,
    /// How in-between pictures are made when the speed is not 1: empty for the nearest frame, or "frameBlending".
    #[serde(default)]
    pub interp: String,
    /// Which file channel feeds each side (0 left, 1 right, -1 both mixed). None leaves the sound as it is.
    #[serde(default)]
    pub audio_map: Option<[i8; 2]>,
    /// How interlaced footage is read.
    #[serde(default)]
    pub field: Option<FieldOptions>,
    /// Set when the music has been rearranged to fit a new length.
    #[serde(default)]
    pub remix: Option<Remix>,
}

/// How a clip's interlaced picture is read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldOptions {
    /// The other field comes first.
    #[serde(default)]
    pub reverse: bool,
    /// "none", "alwaysDeinterlace" or "flickerRemoval".
    pub processing: String,
}

/// Music rearranged to a new length: which stretches of the file play, one after another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Remix {
    /// The length asked for, in seconds, if one was set.
    #[serde(default)]
    pub target: Option<f64>,
    /// 0 to 100: how finely the music is cut up.
    pub segments: f64,
    /// 0 to 100: how much the order is shuffled.
    pub variations: f64,
    /// Stretches of the file in seconds (from, to), played one after another with a short crossfade. Empty before the first remix.
    #[serde(default)]
    pub pieces: Vec<(f64, f64)>,
    /// How long the clip was before it was remixed.
    pub original: Tick,
}

pub fn read_mode() -> String {
    "read".into()
}

/// Colour grade of a picture clip: what each control is set to, which sections are on, and the curves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grade {
    /// Sections switched off; a missing section is on.
    #[serde(default)]
    pub sections: BTreeMap<String, bool>,
    /// Controls by key, as listed in [`crate::grade::PARAMS`]. A missing control has its starting value.
    #[serde(default)]
    pub values: BTreeMap<String, f64>,
    /// Curve points (x, y from 0 to 1) for "master", "red", "green" and "blue".
    #[serde(default)]
    pub curves: BTreeMap<String, Vec<[f64; 2]>>,
    /// A colour table applied before the grade: "lib:<id>" or "builtin:<id>".
    #[serde(default)]
    pub input_lut: Option<String>,
    /// A colour table applied after the grade.
    #[serde(default)]
    pub look: Option<String>,
    #[serde(default = "hundred")]
    pub look_amount: f64,
}

fn hundred() -> f64 {
    100.0
}

impl Default for Grade {
    fn default() -> Grade {
        Grade { sections: BTreeMap::new(), values: BTreeMap::new(), curves: BTreeMap::new(), input_lut: None, look: None, look_amount: 100.0 }
    }
}

impl Grade {
    pub fn value(&self, key: &str) -> f64 {
        self.values.get(key).copied().unwrap_or_else(|| crate::grade::default_of(key))
    }
    pub fn on(&self, section: &str) -> bool {
        self.sections.get(section) != Some(&false)
    }
    /// True when nothing would change in the picture.
    pub fn is_plain(&self) -> bool {
        self.input_lut.is_none()
            && self.look.is_none()
            && self.curves.values().all(|c| c.len() < 2 || c.iter().all(|p| (p[0] - p[1]).abs() < 1e-9))
            && crate::grade::PARAMS.iter().all(|p| !self.on(p.section) || (self.value(p.key) - p.default).abs() < 1e-9)
    }
}

/// A colour lookup table kept in the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LutEntry {
    pub id: String,
    pub name: String,
    pub size: usize,
    /// Red changes fastest, then green, then blue.
    pub data: Vec<f32>,
}

/// Effects saved under a name, to put on other clips.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EffectPreset {
    #[serde(default)]
    pub description: String,
    pub effects: Vec<Effect>,
    /// Whether the keys are kept when the preset is used: "none" or "all".
    #[serde(default)]
    pub keyframes: String,
    #[serde(default)]
    pub audio: bool,
}

/// One camera of a multicam clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Angle {
    pub name: String,
    pub media: Id,
    /// Where the start of this camera's file sits on the multicam's own time line.
    pub offset: Tick,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// From this moment (on the multicam's own time line) show this camera and hear that one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    pub at: Tick,
    pub video: usize,
    pub audio: usize,
}

/// Several cameras that were filming the same thing, lined up, with a record of which one is shown when.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Multicam {
    pub name: String,
    pub angles: Vec<Angle>,
    /// Sorted, the first at 0.
    pub cuts: Vec<Cut>,
    /// camera1 (always the first camera's sound), all (every camera's sound) or switch (follows the cuts).
    pub audio: String,
    /// New cuts take the sound of the camera they switch to.
    #[serde(default = "yes")]
    pub audio_follows: bool,
    /// Switching cameras is allowed while on.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// How long the lined-up cameras last, together.
    pub length: Tick,
}

/// A style for part of a text layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct CharStyle {
    pub start: usize,
    pub end: usize,
    /// Anything left out keeps the layer's own value.
    #[serde(default)]
    pub values: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    /// "frame" or the name of another layer.
    pub to: String,
    pub edges: Vec<String>,
    /// How far each pinned edge was from the edge it follows when the pin was made.
    pub offsets: BTreeMap<String, f64>,
}

/// One thing in a graphic: words, a shape or a picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: Id,
    pub name: String,
    /// "text", "rectangle", "ellipse", "polygon", "path" or "image".
    pub kind: String,
    /// Numbers by name: x, y (centre, in picture pixels), scale, rotation, opacity, size, tracking, width, height...
    #[serde(default)]
    pub nums: BTreeMap<String, f64>,
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    #[serde(default)]
    pub flags: BTreeMap<String, bool>,
    /// Words, font, alignment and the like.
    #[serde(default)]
    pub texts: BTreeMap<String, String>,
    #[serde(default)]
    pub styles: Vec<CharStyle>,
    /// Corner points of a path or polygon, in the layer's own pixels around its centre.
    #[serde(default)]
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub pin: Option<Pin>,
    /// Numbers that change over time (time since the clip began, before any responsive-time stretching).
    #[serde(default)]
    pub keys: BTreeMap<String, Vec<Key>>,
}

/// Scrolling credits or a crawling line of text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Roll {
    /// off, roll, crawlLeft or crawlRight.
    pub mode: String,
    pub start_off: bool,
    pub end_off: bool,
    pub preroll: Tick,
    pub ease_in: Tick,
    pub ease_out: Tick,
    pub postroll: Tick,
}

impl Default for Roll {
    fn default() -> Roll {
        Roll { mode: "off".into(), start_off: true, end_off: true, preroll: 0, ease_in: 0, ease_out: 0, postroll: 0 }
    }
}

/// A control a template offers: which layer setting it changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub id: String,
    pub name: String,
    /// text, color, slider, checkbox, font or position.
    pub kind: String,
    /// The layer's name.
    pub layer: String,
    /// content, fill_color, size, font, x/y (position), visible, ...
    pub param: String,
    #[serde(default)]
    pub min: f64,
    #[serde(default)]
    pub max: f64,
}

/// A picture, built from layers, that is a clip on the timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Graphic {
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub roll: Roll,
    /// Time at the start and the end that does not stretch when the clip is made longer or shorter.
    #[serde(default)]
    pub intro: Tick,
    #[serde(default)]
    pub outro: Tick,
    /// The clip's length when the intro and outro were set.
    #[serde(default)]
    pub authored: Tick,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub controls: Vec<Control>,
}

/// A saved graphic, ready to be put on a timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphicTemplate {
    pub id: String,
    pub name: String,
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub graphic: Graphic,
    /// How long it lasts when first put on the timeline.
    pub duration: f64,
}

/// A line of masks; see [`Mask`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vertex {
    pub p: [f64; 2],
    /// Handles, relative to the point.
    #[serde(rename = "in")]
    pub handle_in: [f64; 2],
    #[serde(rename = "out")]
    pub handle_out: [f64; 2],
    #[serde(default)]
    pub smooth: bool,
}

/// An outline that shows or hides part of a clip's picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    pub id: Id,
    pub name: String,
    pub vertices: Vec<Vertex>,
    #[serde(default)]
    pub inverted: bool,
    /// none, add, subtract, intersect, lighten, darken or difference.
    pub mode: String,
    #[serde(default)]
    pub feather: f64,
    pub opacity: f64,
    #[serde(default)]
    pub expansion: f64,
    pub track_method: String,
    /// Where the mask has moved to by following the picture: (moment in the file, across, down).
    #[serde(default)]
    pub track: Vec<(Tick, f64, f64)>,
    /// The effect this mask limits. None means the whole clip.
    #[serde(default)]
    pub effect: Option<Id>,
}

/// How captions look on screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptionStyle {
    pub font: String,
    pub font_style: String,
    /// Letter height as a fraction of the picture height.
    pub size: f64,
    pub color: String,
    pub background: bool,
    pub background_color: String,
    /// left, center or right.
    pub align: String,
    /// top, middle or bottom.
    pub anchor: String,
    /// Distance from the edge, as a fraction of the picture height.
    pub margin: f64,
    pub line_spacing: f64,
    pub outline: f64,
    pub outline_color: String,
}

impl Default for CaptionStyle {
    fn default() -> CaptionStyle {
        CaptionStyle {
            font: "Segoe UI".into(),
            font_style: "SemiBold".into(),
            size: 0.055,
            color: "#FFFFFF".into(),
            background: true,
            background_color: "#000000B3".into(),
            align: "center".into(),
            anchor: "bottom".into(),
            margin: 0.06,
            line_spacing: 1.0,
            outline: 0.0,
            outline_color: "#000000".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub id: Id,
    pub start: Tick,
    pub end: Tick,
    pub text: String,
    #[serde(default)]
    pub speaker: Option<String>,
}

/// A row of captions: one language or one caption service.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptionTrack {
    pub id: Id,
    pub name: String,
    /// Subtitle, CEA-608, CEA-708 or Teletext.
    pub format: String,
    pub language: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default = "yes")]
    pub sync_lock: bool,
    #[serde(default)]
    pub show_active_only: bool,
    #[serde(default)]
    pub style: CaptionStyle,
    pub captions: Vec<Caption>,
}

/// One spoken word and when it is said in the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: Tick,
    pub end: Tick,
    #[serde(default)]
    pub speaker: Option<usize>,
}

/// What is said in a file, word by word.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub language: String,
    #[serde(default)]
    pub speakers: Vec<String>,
    pub words: Vec<Word>,
}

/// How a spoken clip was made, so it can be changed later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tts {
    pub text: String,
    pub voice: String,
    pub pitch: String,
    pub pace: f64,
}

/// A change-over centred on the cut where its clip begins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub kind: String,
    /// Total length, half before the cut and half after (when there is a clip before).
    pub dur: Tick,
    #[serde(default)]
    pub params: BTreeMap<String, f64>,
}

/// A value fixed at one moment. Between two keys the value glides from one to the other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Moment in the clip's own material (its source time), so keys stay with the picture when the clip is trimmed or moved.
    pub t: Tick,
    pub v: f64,
    /// How the value leaves this key: "linear", "smooth", "slow-start", "slow-end" or "hold".
    #[serde(default = "linear")]
    pub ease: String,
}

fn linear() -> String {
    "linear".into()
}

/// Value of an animated setting at source time `t`. `base` is used with no keys.
pub fn glide(keys: &[Key], t: Tick, base: f64) -> f64 {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else { return base };
    if t <= first.t {
        return first.v;
    }
    if t >= last.t {
        return last.v;
    }
    let i = keys.iter().rposition(|k| k.t <= t).unwrap_or(0);
    let (a, b) = (&keys[i], &keys[i + 1]);
    let x = (t - a.t) as f64 / (b.t - a.t).max(1) as f64;
    let x = match a.ease.as_str() {
        "hold" => return a.v,
        "smooth" => x * x * (3.0 - 2.0 * x),
        "slow-start" => x * x,
        "slow-end" => 1.0 - (1.0 - x) * (1.0 - x),
        _ => x,
    };
    a.v + (b.v - a.v) * x
}

/// One effect on one clip, with its current settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub id: Id,
    /// Which effect, as listed in [`crate::effects::EFFECTS`].
    pub kind: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub params: BTreeMap<String, f64>,
    /// Settings that change over time.
    #[serde(default)]
    pub keys: BTreeMap<String, Vec<Key>>,
    /// Set when the sound-type settings made this effect and own it.
    #[serde(default)]
    pub origin: Option<String>,
    /// The words, for effects that show some (text, burn-in).
    #[serde(default)]
    pub text: String,
    /// What was found by watching the footage (for the stabiliser and auto reframe).
    #[serde(default)]
    pub track: Option<MotionTrack>,
}

/// Pairs of numbers found by watching a clip's footage, one pair for each sample.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotionTrack {
    /// Where in the file the first sample is, in seconds.
    pub start: f64,
    /// Samples per second.
    pub rate: f64,
    /// x, y, x, y, ...
    pub values: Vec<f32>,
}

/// The controls of one channel strip in the mixer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Strip {
    /// Loudness change, dB.
    #[serde(default)]
    pub volume: f64,
    /// Left to right, -100 to 100.
    #[serde(default)]
    pub pan: f64,
    /// Sound effects on the whole strip, first to last.
    #[serde(default)]
    pub effects: Vec<Effect>,
    /// Changes over time (timeline time): "volume", "pan", "send.<id>".
    #[serde(default)]
    pub keys: BTreeMap<String, Vec<Key>>,
    /// Per control: off, read, write, touch or latch. Missing means read.
    #[serde(default)]
    pub modes: BTreeMap<String, String>,
}

impl Strip {
    /// A control's value at timeline time `t`.
    pub fn at(&self, param: &str, t: Tick, fallback: f64) -> f64 {
        let base = match param {
            "volume" => self.volume,
            "pan" => self.pan,
            _ => fallback,
        };
        match self.keys.get(param) {
            Some(k) if !k.is_empty() => glide(k, t, base),
            _ => base,
        }
    }
}

/// A feed from a track to a submix, taken after the track's fader.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Send {
    pub id: Id,
    pub bus: Id,
    pub level: f64,
}

/// A submix: several tracks played through one strip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bus {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub strip: Strip,
}

impl Effect {
    /// Setting `name` at source time `t` of the clip carrying this effect.
    pub fn value(&self, name: &str, t: Tick) -> f64 {
        let base = self.params.get(name).copied().unwrap_or(0.0);
        match self.keys.get(name) {
            Some(k) if !k.is_empty() => glide(k, t, base),
            _ => base,
        }
    }
}

impl Clip {
    /// A picture or sound setting at timeline time `t`, following its keys if it has any.
    pub fn at(&self, prop: &str, t: Tick) -> f64 {
        let base = match prop {
            "x" => self.x,
            "y" => self.y,
            "scale" => self.scale,
            "rotation" => self.rotation,
            "opacity" => self.opacity,
            "volume" => self.volume,
            "pan" => self.pan,
            _ => 0.0,
        };
        match self.keys.get(prop) {
            Some(k) if !k.is_empty() => glide(k, self.src_time(t), base),
            _ => base,
        }
    }

    pub fn end(&self) -> Tick {
        self.start + self.dur
    }
    /// Length in the file that a timeline length covers at this clip's speed.
    pub fn src_len(&self, timeline_len: Tick) -> Tick {
        (timeline_len as f64 * self.speed).round() as Tick
    }
    /// Time in the file that is showing at timeline time `t`.
    pub fn src_time(&self, t: Tick) -> Tick {
        self.src_in + self.src_len(t - self.start)
    }
    /// The moment of the file whose picture is drawn at `t`: the held frame if there is one.
    pub fn picture_time(&self, t: Tick) -> Tick {
        self.hold.unwrap_or_else(|| self.src_time(t))
    }
    /// The moment of the file shown at `t` when a time-remapping effect is on the clip: its speed (percent, which may change over the clip,
    /// and may be negative) is added up from the start of the clip. None when there is no such effect.
    pub fn remapped_src(&self, t: Tick) -> Option<Tick> {
        let e = self.effects.iter().find(|e| e.enabled && e.kind == "time_remap")?;
        let into = (t - self.start).max(0);
        // Settings are looked up by the moment of the file at normal speed, so keys sit where the footage is.
        let at = |u: Tick| e.value("speed", self.src_in + u) / 100.0;
        if e.keys.get("speed").map_or(true, |k| k.is_empty()) {
            return Some(self.src_in + (into as f64 * at(0)).round() as Tick);
        }
        let steps = ((into as f64 / (crate::time::TPS as f64 / 30.0)).ceil() as i64).clamp(1, 4096);
        let h = into as f64 / steps as f64;
        // Trapezoids along the speed curve.
        let mut sum = 0.0;
        for i in 0..steps {
            let (a, b) = ((i as f64 * h) as Tick, ((i + 1) as f64 * h) as Tick);
            sum += (at(a) + at(b)) / 2.0 * h;
        }
        Some(self.src_in + sum.round() as Tick)
    }
    /// For remixed music: the places in the file heard `off` seconds into the clip, each with how loud (0 to 1). A join between two stretches
    /// is a short crossfade, so then both stretches are heard. Empty past the end.
    pub fn remix_taps(&self, off: f64) -> Option<Vec<(f64, f32)>> {
        let r = self.remix.as_ref().filter(|r| !r.pieces.is_empty())?;
        let mut at = 0.0;
        for (i, (from, to)) in r.pieces.iter().enumerate() {
            let d = to - from;
            if off < at + d {
                let x = off - at;
                let mut taps = vec![];
                if i > 0 && x < crate::remix::JOIN {
                    let k = (x / crate::remix::JOIN) as f32;
                    let (pf, pt) = r.pieces[i - 1];
                    // The stretch before carries on a little past its end while it fades out.
                    taps.push((pt + x, ((1.0 - k) * std::f32::consts::FRAC_PI_2).sin()));
                    taps.push((from + x, (k * std::f32::consts::FRAC_PI_2).sin()));
                    let _ = pf;
                } else {
                    taps.push((from + x, 1.0));
                }
                return Some(taps);
            }
            at += d;
        }
        Some(vec![])
    }
    /// The moment effects are worked out for: frozen too when the hold takes the effects with it.
    pub fn look_time(&self, t: Tick) -> Tick {
        match self.hold {
            Some(h) if self.hold_filters => h,
            _ => self.src_time(t),
        }
    }
    /// How visible (or loud) the clip is at `t` because of its fades, 0 to 1.
    pub fn fade_at(&self, t: Tick) -> f64 {
        let mut g = 1.0f64;
        let into = t - self.start;
        let left = self.end() - t;
        if self.fade_in > 0 && into < self.fade_in {
            g = g.min(into.max(0) as f64 / self.fade_in as f64);
        }
        if self.fade_out > 0 && left < self.fade_out {
            g = g.min(left.max(0) as f64 / self.fade_out as f64);
        }
        g
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    pub id: Id,
    pub at: Tick,
    pub name: String,
    pub color: String,
    /// Length of a range marker; 0 for a single point.
    #[serde(default)]
    pub dur: Tick,
    /// "comment", "chapter" or "flash".
    #[serde(default = "comment")]
    pub kind: String,
}

fn comment() -> String {
    "comment".into()
}

/// Separate In and Out points for the picture and for the sound.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SplitMarks {
    pub video_in: Option<Tick>,
    pub video_out: Option<Tick>,
    pub audio_in: Option<Tick>,
    pub audio_out: Option<Tick>,
}

impl SplitMarks {
    pub fn any(&self) -> bool {
        self.video_in.is_some() || self.video_out.is_some() || self.audio_in.is_some() || self.audio_out.is_some()
    }
    pub fn slot(&mut self, part: &str) -> Option<&mut Option<Tick>> {
        match part {
            "videoIn" => Some(&mut self.video_in),
            "videoOut" => Some(&mut self.video_out),
            "audioIn" => Some(&mut self.audio_in),
            "audioOut" => Some(&mut self.audio_out),
            _ => None,
        }
    }
}

/// Choices about how the timeline is shown and how markers behave.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SeqOptions {
    /// Markers move along when edits open or close room.
    pub ripple_markers: bool,
    /// Copying clips copies the markers that sit under them.
    pub markers_travel_with_clips: bool,
    /// Marker colours that are not shown.
    pub hidden_marker_colors: Vec<String>,
    pub work_bar_hidden: bool,
    /// Moving the playhead selects the clips under it.
    pub selection_follows_playhead: bool,
    pub show_through_edits: bool,
    /// Putting a sequence on the timeline puts its clips in one by one instead of as one nested clip.
    #[serde(default)]
    pub flatten_sequences: bool,
    pub show_duplicate_frames: bool,
    pub split: SplitMarks,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sequence {
    pub width: u32,
    pub height: u32,
    pub fps: Fps,
    pub sample_rate: u32,
    /// Top to bottom, as shown. Video tracks higher in the list cover the ones below.
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    #[serde(default)]
    pub mark_in: Option<Tick>,
    #[serde(default)]
    pub mark_out: Option<Tick>,
    #[serde(default)]
    pub buses: Vec<Bus>,
    /// The main output strip.
    #[serde(default)]
    pub master: Strip,
    #[serde(default)]
    pub captions: Vec<CaptionTrack>,
    /// The part of the timeline that is worked on and rendered or exported when asked for.
    #[serde(default)]
    pub work_in: Option<Tick>,
    #[serde(default)]
    pub work_out: Option<Tick>,
    #[serde(default)]
    pub options: SeqOptions,
    /// Which sequence this is, and what it is called, once a project has more than one.
    #[serde(default)]
    pub id: Id,
    #[serde(default)]
    pub name: String,
}

impl Sequence {
    pub fn duration(&self) -> Tick {
        self.clips().map(Clip::end).max().unwrap_or(0)
    }
    /// (track index, clip index) of a clip.
    pub fn find(&self, id: Id) -> Option<(usize, usize)> {
        for (ti, t) in self.tracks.iter().enumerate() {
            if let Some(ci) = t.clips.iter().position(|c| c.id == id) {
                return Some((ti, ci));
            }
        }
        None
    }
    pub fn clip(&self, id: Id) -> Option<&Clip> {
        self.find(id).map(|(t, c)| &self.tracks[t].clips[c])
    }
    pub fn clip_mut(&mut self, id: Id) -> Option<&mut Clip> {
        self.find(id).map(|(t, c)| &mut self.tracks[t].clips[c])
    }
    pub fn clips(&self) -> impl Iterator<Item = &Clip> {
        self.tracks.iter().flat_map(|t| t.clips.iter())
    }
    /// The given clips plus everything linked to them.
    pub fn with_links(&self, ids: &[Id]) -> Vec<Id> {
        let links: Vec<Id> = ids.iter().filter_map(|id| self.clip(*id).and_then(|c| c.link)).collect();
        let mut out: Vec<Id> = ids.to_vec();
        for c in self.clips() {
            if let Some(l) = c.link {
                if links.contains(&l) && !out.contains(&c.id) {
                    out.push(c.id);
                }
            }
        }
        out
    }
    /// Every cut point (clip starts and ends), sorted, without repeats.
    pub fn cuts(&self) -> Vec<Tick> {
        let mut v: Vec<Tick> = self.clips().flat_map(|c| [c.start, c.end()]).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

impl Project {
    /// The project without its footage, clips and markers: the settings, tracks and saved choices to start new work from.
    pub fn as_template(&self, name: &str) -> Project {
        let mut p = self.clone();
        p.name = name.to_string();
        p.media.clear();
        p.bins.clear();
        p.notes.clear();
        for t in &mut p.seq.tracks {
            t.clips.clear();
        }
        p.seq.markers.clear();
        p.seq.captions.clear();
        p.seq.mark_in = None;
        p.seq.mark_out = None;
        p.seq.work_in = None;
        p.seq.work_out = None;
        p.seq.options.split = Default::default();
        p
    }

    pub fn new(name: &str) -> Project {
        let mut p = Project {
            name: name.to_string(),
            media: vec![],
            seq: Sequence {
                width: 1920,
                height: 1080,
                fps: Fps::new(30, 1),
                sample_rate: 48_000,
                tracks: vec![],
                markers: vec![],
                mark_in: None,
                mark_out: None,
                buses: vec![],
                master: Strip::default(),
                captions: vec![],
                work_in: None,
                work_out: None,
                options: SeqOptions::default(),
                id: 0,
                name: String::new(),
            },
            next_id: 1,
            snap_together: true,
            default_transition: None,
            sound_presets: BTreeMap::new(),
            luts: vec![],
            custom_colors: vec![],
            label_names: BTreeMap::new(),
            label_presets: BTreeMap::new(),
            effect_presets: BTreeMap::new(),
            working_space: rec709(),
            voiceover: VoiceOver::default(),
            templates: BTreeMap::new(),
            bins: vec![],
            notes: String::new(),
            lib: LibView::default(),
            freeform: FreeForm::default(),
            view_presets: BTreeMap::new(),
            proxies_on: false,
            ingest: Ingest::default(),
            scratch: BTreeMap::new(),
            render_cache: vec![],
            others: vec![],
            tabs: vec![],
        };
        for (kind, name) in [
            (TrackKind::Video, "Text and overlays"),
            (TrackKind::Video, "Video"),
            (TrackKind::Audio, "Sound"),
            (TrackKind::Audio, "Music"),
        ] {
            let id = p.new_id();
            p.seq.tracks.push(new_track(id, kind, name));
        }
        p
    }
    pub fn new_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
    pub fn media(&self, id: Id) -> Option<&Media> {
        self.media.iter().find(|m| m.id == id)
    }

    /// Give the open sequence an id and a name, and list it in the tabs, if it has none yet.
    pub fn ensure_sequences(&mut self) {
        if self.seq.id == 0 {
            self.seq.id = self.new_id();
        }
        if self.seq.name.is_empty() {
            self.seq.name = "Sequence 01".into();
        }
        for i in 0..self.others.len() {
            if self.others[i].id == 0 {
                self.others[i].id = self.new_id();
            }
        }
        let open = self.seq.id;
        self.tabs.retain(|t| *t == open || self.others.iter().any(|o| o.id == *t));
        if !self.tabs.contains(&open) {
            self.tabs.insert(0, open);
        }
    }
    /// A sequence by its id: the open one or another.
    pub fn sequence(&self, id: Id) -> Option<&Sequence> {
        if self.seq.id == id { Some(&self.seq) } else { self.others.iter().find(|o| o.id == id) }
    }
    pub fn sequence_mut(&mut self, id: Id) -> Option<&mut Sequence> {
        if self.seq.id == id { Some(&mut self.seq) } else { self.others.iter_mut().find(|o| o.id == id) }
    }
    /// Every sequence, the open one first.
    pub fn all_sequences(&self) -> impl Iterator<Item = &Sequence> {
        std::iter::once(&self.seq).chain(self.others.iter())
    }
    /// Make another sequence the open one: the two trade places. False if there is no such sequence.
    pub fn open_sequence(&mut self, id: Id) -> bool {
        if self.seq.id == id {
            return true;
        }
        let Some(i) = self.others.iter().position(|o| o.id == id) else { return false };
        std::mem::swap(&mut self.seq, &mut self.others[i]);
        if !self.tabs.contains(&id) {
            self.tabs.push(id);
        }
        true
    }
    /// The library item that stands for a sequence, made if there is none yet.
    pub fn sequence_item(&mut self, id: Id) -> Option<Id> {
        if let Some(m) = self.media.iter().find(|m| m.seq == Some(id)) {
            return Some(m.id);
        }
        let seq = self.sequence(id)?;
        let (name, w, h, fps, dur) = (seq.name.clone(), seq.width, seq.height, seq.fps, seq.duration());
        let mid = self.new_id();
        let mut m = Media::new(mid, &name, "", MediaKind::Video);
        m.seq = Some(id);
        m.generated = Some("sequence".into());
        (m.width, m.height, m.fps, m.duration, m.has_video, m.has_audio) = (w, h, fps, dur, true, true);
        self.media.push(m);
        Some(mid)
    }
    /// Keep the library items of sequences in step with the sequences (name, size, length).
    pub fn sync_sequence_items(&mut self) {
        let info: Vec<(Id, String, u32, u32, Fps, Tick)> = self.all_sequences().map(|s| (s.id, s.name.clone(), s.width, s.height, s.fps, s.duration())).collect();
        self.media.retain(|m| m.seq.map_or(true, |s| info.iter().any(|i| i.0 == s)));
        for m in self.media.iter_mut() {
            if let Some(s) = m.seq {
                if let Some(i) = info.iter().find(|i| i.0 == s) {
                    (m.name, m.width, m.height, m.fps, m.duration) = (i.1.clone(), i.2, i.3, i.4, i.5.max(1));
                }
            }
        }
    }
    /// Whether putting `inner` inside `outer` would make a sequence contain itself.
    pub fn would_loop(&self, outer: Id, inner: Id) -> bool {
        if outer == inner {
            return true;
        }
        let Some(seq) = self.sequence(inner) else { return false };
        seq.clips().filter_map(|c| c.media).filter_map(|m| self.media(m)).filter_map(|m| m.seq).any(|nested| self.would_loop(outer, nested))
    }
}

pub fn new_track(id: Id, kind: TrackKind, name: &str) -> Track {
    Track { id, kind, name: name.to_string(), clips: vec![], locked: false, muted: false, solo: false, hidden: false, target: true, strip: Strip::default(), output: None, sends: vec![] }
}

/// A brand-new clip with every setting at its starting value.
pub fn blank_clip(id: Id, name: &str, start: Tick, dur: Tick) -> Clip {
    Clip {
        id,
        name: name.to_string(),
        media: None,
        start,
        dur,
        src_in: 0,
        speed: 1.0,
        enabled: true,
        link: None,
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        rotation: 0.0,
        opacity: 1.0,
        volume: 0.0,
        fade_in: 0,
        fade_out: 0,
        text: None,
        label: None,
        group: None,
        keys: BTreeMap::new(),
        effects: vec![],
        transition: None,
        pan: 0.0,
        mix_mode: read_mode(),
        sound_type: None,
        sound_settings: BTreeMap::new(),
        grade: None,
        tts: None,
        graphic: None,
        masks: vec![],
        multicam: None,
        fields: BTreeMap::new(),
        hold: None,
        hold_filters: false,
        interp: String::new(),
        audio_map: None,
        field: None,
        remix: None,
    }
}

pub const DEFAULT_STILL: Tick = 5 * TPS;
pub const DEFAULT_TEXT: Tick = 3 * TPS;
