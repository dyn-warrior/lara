//! Multicam: several cameras that filmed the same thing, lined up so you can cut between them.
//! A multicam clip carries the cameras and a list of cuts. To draw or play it, it is turned into
//! ordinary clips (one piece for each stretch between cuts); that is also what "flatten" keeps.

use crate::model::*;
use crate::time::Tick;
use serde::{Deserialize, Serialize};

/// Ids of the pieces made for drawing and playing start here, far above any real id.
pub const BASE: Id = 1 << 50;

/// How the camera grid is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McView {
    /// auto, 2x2, 3x3 or 4x4.
    pub layout: String,
    pub page: usize,
    /// Camera 1 is the first camera (on) or the last (off).
    pub top_down: bool,
    pub preview: bool,
    pub auto_quality: bool,
    /// The grid fills the whole window.
    pub transmit: bool,
}

impl Default for McView {
    fn default() -> McView {
        McView { layout: "auto".into(), page: 0, top_down: true, preview: true, auto_quality: true, transmit: false }
    }
}

impl McView {
    /// (columns, rows, cameras on a page) for this many cameras.
    pub fn shape(&self, cameras: usize) -> (usize, usize, usize) {
        let n = cameras.max(1);
        let per = match self.layout.as_str() { "2x2" => 4, "3x3" => 9, "4x4" => 16, _ => n.min(16) };
        let shown = n.min(per);
        let cols = match self.layout.as_str() { "2x2" => 2, "3x3" => 3, "4x4" => 4, _ => (shown as f64).sqrt().ceil() as usize };
        (cols, shown.div_ceil(cols), per)
    }

    pub fn pages(&self, cameras: usize) -> usize {
        let (_, _, per) = self.shape(cameras);
        cameras.max(1).div_ceil(per)
    }
}

impl Multicam {
    fn section(&self, m: Tick) -> &Cut {
        self.cuts.iter().rev().find(|c| c.at <= m).unwrap_or(&self.cuts[0])
    }
    /// The camera shown at multicam time `m`.
    pub fn video_at(&self, m: Tick) -> usize {
        self.section(m).video
    }
    /// The camera heard at `m` when sound follows the cuts.
    pub fn audio_at(&self, m: Tick) -> usize {
        self.section(m).audio
    }
    /// Which camera a camera number on a button means (1 is the first shown).
    pub fn angle_of(&self, view: &McView, camera: usize) -> Option<usize> {
        let n = self.angles.len();
        if camera == 0 || camera > n {
            return None;
        }
        Some(if view.top_down { camera - 1 } else { n - camera })
    }
    /// The camera number a camera has on the buttons.
    pub fn camera_of(&self, view: &McView, angle: usize) -> usize {
        let n = self.angles.len();
        if view.top_down { angle + 1 } else { n - angle }
    }
    /// The multicam time the clip starts and ends at.
    pub fn span(&self, c: &Clip) -> (Tick, Tick) {
        (c.src_in, c.src_in + c.src_len(c.dur))
    }
    /// Make the list of cuts tidy: sorted, starting at 0, with no cut that changes nothing.
    pub fn tidy(&mut self) {
        self.cuts.sort_by_key(|c| c.at);
        self.cuts.dedup_by_key(|c| c.at);
        if self.cuts.first().map_or(true, |c| c.at > 0) {
            let first = self.cuts.first().cloned().unwrap_or(Cut { at: 0, video: 0, audio: 0 });
            self.cuts.insert(0, Cut { at: 0, ..first });
        }
        let mut out: Vec<Cut> = vec![];
        for c in self.cuts.drain(..) {
            if out.last().map_or(true, |p| (p.video, p.audio) != (c.video, c.audio)) {
                out.push(c);
            }
        }
        self.cuts = out;
    }
}

/// Where a camera's picture shows, on the multicam's time line, clipped to the stretch `a..b`.
fn within(mc: &Multicam, project: &Project, k: usize, a: Tick, b: Tick) -> Option<(Tick, Tick)> {
    let angle = &mc.angles[k];
    let dur = project.media(angle.media)?.duration;
    let (a, b) = (a.max(angle.offset), b.min(angle.offset + dur));
    (a < b).then_some((a, b))
}

fn piece(c: &Clip, mc: &Multicam, k: usize, a: Tick, b: Tick, id: Id, first: bool, last: bool) -> Clip {
    let (m0, _) = mc.span(c);
    let offset = mc.angles[k].offset;
    let mut p = c.clone();
    p.id = id;
    p.link = None;
    p.group = None;
    p.multicam = None;
    p.transition = None;
    p.media = Some(mc.angles[k].media);
    p.start = c.start + ((a - m0) as f64 / c.speed).round() as Tick;
    p.dur = (((b - a) as f64) / c.speed).round() as Tick;
    p.src_in = a - offset;
    p.fade_in = if first { c.fade_in } else { 0 };
    p.fade_out = if last { c.fade_out } else { 0 };
    // Settings that change over time are kept against the camera's own file time.
    for keys in p.keys.values_mut() {
        keys.iter_mut().for_each(|k| k.t -= offset);
    }
    for e in &mut p.effects {
        for keys in e.keys.values_mut() {
            keys.iter_mut().for_each(|k| k.t -= offset);
        }
    }
    p
}

/// The stretches between cuts of a multicam clip, in order: (camera, start, end) on the multicam's time line.
fn runs(c: &Clip, mc: &Multicam, pick: impl Fn(&Cut) -> usize) -> Vec<(usize, Tick, Tick)> {
    let (m0, m1) = mc.span(c);
    let mut bounds: Vec<Tick> = vec![m0];
    bounds.extend(mc.cuts.iter().map(|x| x.at).filter(|t| *t > m0 && *t < m1));
    bounds.push(m1);
    let mut out: Vec<(usize, Tick, Tick)> = vec![];
    for w in bounds.windows(2) {
        let cut = mc.cuts.iter().rev().find(|x| x.at <= w[0]).unwrap_or(&mc.cuts[0]);
        let k = pick(cut);
        match out.last_mut() {
            Some(last) if last.0 == k && last.2 == w[0] => last.2 = w[1],
            _ => out.push((k, w[0], w[1])),
        }
    }
    out
}

/// The picture of a multicam clip as ordinary clips, one for each stretch between cuts.
pub fn video_pieces(c: &Clip, project: &Project) -> Vec<Clip> {
    let Some(mc) = &c.multicam else { return vec![] };
    if mc.angles.is_empty() || mc.cuts.is_empty() {
        return vec![];
    }
    let (m0, m1) = mc.span(c);
    let mut out = vec![];
    for (k, a, b) in runs(c, mc, |x| x.video) {
        let Some(m) = project.media(mc.angles[k].media).filter(|m| m.has_video) else { continue };
        let _ = m;
        let Some((a2, b2)) = within(mc, project, k, a, b) else { continue };
        out.push(piece(c, mc, k, a2, b2, BASE + (c.id << 4) + k as Id, a2 == m0, b2 == m1));
    }
    out
}

/// The sound of a multicam clip as ordinary clips: (camera, clip).
pub fn sound_pieces(c: &Clip, project: &Project) -> Vec<(usize, Clip)> {
    let Some(mc) = &c.multicam else { return vec![] };
    if mc.angles.is_empty() || mc.cuts.is_empty() {
        return vec![];
    }
    let (m0, m1) = mc.span(c);
    let ways: Vec<(usize, Tick, Tick)> = match mc.audio.as_str() {
        "all" => (0..mc.angles.len()).filter(|k| mc.angles[*k].enabled).map(|k| (k, m0, m1)).collect(),
        "camera1" => vec![(0, m0, m1)],
        _ => runs(c, mc, |x| x.audio),
    };
    let mut out = vec![];
    for (n, (k, a, b)) in ways.into_iter().enumerate() {
        if !project.media(mc.angles[k].media).map_or(false, |m| m.has_audio) {
            continue;
        }
        let Some((a2, b2)) = within(mc, project, k, a, b) else { continue };
        out.push((k, piece(c, mc, k, a2, b2, BASE + (c.id << 8) + n as Id + (1 << 49), a2 == m0, b2 == m1)));
    }
    out
}

/// A copy of the project in which the sound of every multicam clip is on tracks of its own,
/// so the sound mixer can play it. None when there is no multicam clip.
pub fn with_sound(project: &Project) -> Option<Project> {
    if !project.seq.clips().any(|c| c.multicam.is_some()) {
        return None;
    }
    let mut p = project.clone();
    let mut tracks: Vec<Track> = vec![];
    for tr in &project.seq.tracks {
        for c in tr.clips.iter().filter(|c| c.multicam.is_some() && c.enabled) {
            let mut lanes: Vec<(usize, Track)> = vec![];
            for (k, piece) in sound_pieces(c, project) {
                let i = match lanes.iter().position(|(a, _)| *a == k) {
                    Some(i) => i,
                    None => {
                        lanes.push((k, new_track(BASE + (c.id << 4) + k as Id, TrackKind::Audio, "Multicam sound")));
                        lanes.len() - 1
                    }
                };
                lanes[i].1.clips.push(piece);
            }
            tracks.extend(lanes.into_iter().map(|(_, t)| t));
        }
    }
    p.seq.tracks.extend(tracks);
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{secs, TPS};

    fn project() -> (Project, Clip) {
        let mut p = Project::new("m");
        for (i, name) in ["a", "b", "c"].iter().enumerate() {
            let mut media = Media::new(100 + i as Id, name, &format!("{name}.mp4"), MediaKind::Video);
            media.duration = secs(10.0);
            media.width = 1920;
            media.height = 1080;
            media.has_audio = true;
            p.media.push(media);
        }
        let mut c = blank_clip(7, "Multicam", secs(5.0), secs(10.0));
        c.multicam = Some(Multicam {
            name: "m".into(),
            // b starts 2 s after a; c starts 4 s after a.
            angles: vec![
                Angle { name: "A".into(), media: 100, offset: 0, enabled: true },
                Angle { name: "B".into(), media: 101, offset: secs(2.0), enabled: true },
                Angle { name: "C".into(), media: 102, offset: secs(4.0), enabled: true },
            ],
            cuts: vec![Cut { at: 0, video: 0, audio: 0 }, Cut { at: secs(6.0), video: 1, audio: 1 }],
            audio: "switch".into(),
            audio_follows: true,
            enabled: true,
            length: secs(14.0),
        });
        (p, c)
    }

    #[test]
    fn a_multicam_clip_becomes_one_piece_for_each_stretch_between_cuts() {
        let (p, c) = project();
        let v = video_pieces(&c, &p);
        // The clip shows multicam time 0..10: camera A until 6, then camera B until 10 (B's file ends at 12).
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].media, v[0].start, v[0].dur, v[0].src_in), (Some(100), secs(5.0), secs(6.0), 0));
        assert_eq!((v[1].media, v[1].start, v[1].dur, v[1].src_in), (Some(101), secs(11.0), secs(4.0), secs(4.0)));
        assert!(v.iter().all(|x| x.multicam.is_none() && x.id >= BASE));
    }

    #[test]
    fn a_camera_that_has_not_started_yet_shows_nothing_and_sound_follows_the_cuts_or_all_cameras() {
        let (p, mut c) = project();
        // Cut to C at 1 s: C's file begins at 4 s, so 1..4 has no picture from it.
        c.multicam.as_mut().unwrap().cuts = vec![Cut { at: 0, video: 0, audio: 0 }, Cut { at: secs(1.0), video: 2, audio: 2 }, Cut { at: secs(8.0), video: 0, audio: 0 }];
        let v = video_pieces(&c, &p);
        assert_eq!(v.iter().map(|x| (x.media.unwrap(), x.start)).collect::<Vec<_>>(), vec![(100, secs(5.0)), (102, secs(9.0)), (100, secs(13.0))]);
        assert_eq!(v[1].dur, secs(4.0), "from 4 s to 8 s");
        let s = sound_pieces(&c, &p);
        assert_eq!(s.len(), 3);
        c.multicam.as_mut().unwrap().audio = "all".into();
        assert_eq!(sound_pieces(&c, &p).len(), 3, "one stretch for each camera");
        c.multicam.as_mut().unwrap().audio = "camera1".into();
        let one = sound_pieces(&c, &p);
        assert_eq!((one.len(), one[0].0, one[0].1.dur), (1, 0, c.dur));
    }

    #[test]
    fn a_trimmed_or_slowed_clip_keeps_its_place_in_the_cameras() {
        let (p, mut c) = project();
        c.src_in = secs(3.0);
        c.dur = secs(5.0);
        let v = video_pieces(&c, &p);
        assert_eq!((v[0].start, v[0].dur, v[0].src_in), (c.start, secs(3.0), secs(3.0)));
        c.speed = 2.0;
        c.dur = secs(2.5);
        let v = video_pieces(&c, &p);
        assert_eq!(v[0].dur, secs(1.5), "3 s of material at double speed");
        assert_eq!(v[0].speed, 2.0);
    }

    #[test]
    fn cuts_stay_tidy_and_camera_numbers_follow_the_order_setting() {
        let (_, c) = project();
        let mut mc = c.multicam.unwrap();
        mc.cuts = vec![Cut { at: secs(3.0), video: 1, audio: 1 }, Cut { at: secs(1.0), video: 1, audio: 1 }, Cut { at: secs(5.0), video: 1, audio: 1 }, Cut { at: secs(7.0), video: 2, audio: 2 }];
        mc.tidy();
        assert_eq!(mc.cuts.iter().map(|x| (x.at, x.video)).collect::<Vec<_>>(), vec![(0, 1), (secs(7.0), 2)]);
        let mut v = McView::default();
        assert_eq!((mc.angle_of(&v, 1), mc.angle_of(&v, 3), mc.angle_of(&v, 4)), (Some(0), Some(2), None));
        v.top_down = false;
        assert_eq!((mc.angle_of(&v, 1), mc.camera_of(&v, 0)), (Some(2), 3));
        let _ = TPS;
    }

    #[test]
    fn the_grid_has_the_right_shape() {
        let mut v = McView::default();
        assert_eq!(v.shape(4), (2, 2, 4));
        assert_eq!(v.shape(9), (3, 3, 9));
        assert_eq!(v.shape(2), (2, 1, 2));
        v.layout = "2x2".into();
        assert_eq!((v.shape(6), v.pages(6)), ((2, 2, 4), 2));
        v.layout = "3x3".into();
        assert_eq!(v.shape(2), (3, 1, 9));
    }

    #[test]
    fn multicam_sound_gets_tracks_of_its_own_for_the_mixer() {
        let (mut p, c) = project();
        p.seq.tracks[1].clips.push(c);
        let q = with_sound(&p).unwrap();
        assert_eq!(q.seq.tracks.len(), p.seq.tracks.len() + 2);
        assert!(q.seq.tracks.iter().skip(p.seq.tracks.len()).all(|t| t.kind == TrackKind::Audio && !t.clips.is_empty()));
        let mut none = p.clone();
        none.seq.tracks[1].clips.clear();
        assert!(with_sound(&none).is_none());
    }
}
