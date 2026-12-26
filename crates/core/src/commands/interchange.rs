//! Sending the timeline to other programs, saving copies, and stills. Writing the files happens in the app
//! and the command-line tool after the command has made the text (the engine itself never touches a file).

use super::*;
use crate::interchange as ix;

pub static INTERCHANGE: &[Command] = &[
    cmd!("exchange.export-interchange", "Send the timeline to another program", "File", "", false, export_any, "Write the timeline as an EDL, Final Cut XML, Final Cut Pro X XML or OpenTimelineIO file. The result says what could not be carried over.", [
        req("path", "text", "Where to save it."), opt("format", "choice:edl|xml|fcpxml|otio|aaf|omf", "Which kind. Default xml.")]),
    cmd!("exchange.export-edl", "Save an edit list (EDL)", "File", "", false, export_edl, "The cuts and dissolves as a CMX 3600 edit decision list.", [req("path", "text", "Where to save it.")]),
    cmd!("exchange.export-ale", "Save a footage log (ALE)", "File", "", false, export_ale, "A tab-separated log of the files in the library, for Avid-style programs.", [req("path", "text", "Where to save it."), opt("items", "text", "Which library files (a list). Default all.")]),
    cmd!("exchange.export-otio", "Save as OpenTimelineIO", "File", "", false, export_otio, "The timeline as an OpenTimelineIO file.", [req("path", "text", "Where to save it.")]),
    cmd!("exchange.export-fcp7-xml", "Save as Final Cut Pro 7 XML", "File", "", false, export_fcp7, "The timeline as a Final Cut Pro 7 / Premiere style XML file.", [req("path", "text", "Where to save it.")]),
    cmd!("exchange.export-fcpxml", "Save as Final Cut Pro X XML", "File", "", false, export_fcpx, "The timeline as an FCPXML file.", [req("path", "text", "Where to save it.")]),
    cmd!("file.export-selection-project", "Save the selected clips as a project", "File", "", false, export_selection, "A new project file that holds only the chosen clips and the files they use.", [req("path", "text", "Where to save it."), opt("items", "text", "Which clips (a list). Default the selected ones.")]),
    cmd!("file.save-copy", "Save a copy of the project", "File", "", false, save_copy, "Write the whole project to another file without switching to it.", [req("path", "text", "Where to save it.")]),
    cmd!("file.export-frame", "Save a still of the picture", "File", "", false, export_frame, "Save one frame of the timeline (or of a library file) as a picture. Lara draws it first.", [
        opt("path", "text", "Where to save it. Default next to the project."), opt("format", "choice:png|jpeg|tiff|bmp", "File type. Default png."), opt("depth", "choice:8|16", "Bits per colour. Only 8 is available."),
        opt("import", "bool", "Also add the picture to the library."), opt("target", "choice:source|program", "A library file (source) or the timeline (program). Default program."),
        opt("item", "media", "With source: which file."), opt("time", "seconds", "Which moment. Default the playhead (or the source monitor's)."), opt("done", "bool", "Filled in by Lara."), opt("info", "text", "Filled in by Lara.")]),
];

fn finish(path: &str, out: ix::Out) -> Result<Value> {
    Ok(json!({ "path": path, "text": out.text, "warnings": out.warnings, "bytes": out.text.len() }))
}

fn path_of(p: &Value) -> Result<&str> {
    let path = need(text(p, "path"), "where to save it")?;
    if path.trim().is_empty() {
        bail!("Say where to save it.");
    }
    Ok(path)
}

fn export_any(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_of(p)?;
    match text(p, "format").unwrap_or("xml") {
        "edl" => finish(path, ix::edl(&s.project)),
        "xml" => finish(path, ix::fcp7(&s.project)),
        "fcpxml" => finish(path, ix::fcpxml(&s.project)),
        "otio" => finish(path, ix::otio(&s.project)),
        "aaf" | "omf" => bail!("AAF and OMF files cannot be written yet. Use EDL, Final Cut XML, FCPXML or OpenTimelineIO."),
        other => bail!("\"{other}\" is not a format Lara knows. Use edl, xml, fcpxml or otio."),
    }
}

fn export_edl(s: &mut Session, p: &Value) -> Result<Value> {
    finish(path_of(p)?, ix::edl(&s.project))
}

fn export_ale(s: &mut Session, p: &Value) -> Result<Value> {
    let items = match p.get("items") {
        Some(Value::String(t)) => serde_json::from_str::<Vec<Id>>(t).map_err(|_| EditError("items is a list of file numbers.".into()))?,
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_u64).collect(),
        _ => vec![],
    };
    for m in &items {
        if s.project.media(*m).is_none() {
            bail!("File {m} is not in the library.");
        }
    }
    if s.project.media.iter().all(|m| m.kind == MediaKind::Image) {
        bail!("There are no video or sound files in the library to list.");
    }
    finish(path_of(p)?, ix::ale(&s.project, &items))
}

fn export_otio(s: &mut Session, p: &Value) -> Result<Value> {
    finish(path_of(p)?, ix::otio(&s.project))
}

fn export_fcp7(s: &mut Session, p: &Value) -> Result<Value> {
    finish(path_of(p)?, ix::fcp7(&s.project))
}

fn export_fcpx(s: &mut Session, p: &Value) -> Result<Value> {
    finish(path_of(p)?, ix::fcpxml(&s.project))
}

fn export_selection(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_of(p)?;
    let list: Vec<Id> = match p.get("items") {
        Some(Value::String(t)) => serde_json::from_str(t).map_err(|_| EditError("items is a list of clip numbers.".into()))?,
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_u64).collect(),
        _ => s.selection.clone(),
    };
    if list.is_empty() {
        bail!("Select the clips to save, or give items.");
    }
    for c in &list {
        if s.project.seq.clip(*c).is_none() {
            bail!("Clip {c} is no longer on the timeline.");
        }
    }
    let keep = s.project.seq.with_links(&list);
    let mut sub = Session::new(&format!("{} (selection)", s.project.name));
    sub.project = s.project.clone();
    for tr in &mut sub.project.seq.tracks {
        tr.clips.retain(|c| keep.contains(&c.id));
    }
    sub.project.seq.markers.clear();
    sub.project.seq.captions.clear();
    sub.project.seq.mark_in = None;
    sub.project.seq.mark_out = None;
    let used: Vec<Id> = sub.project.seq.clips().filter_map(|c| c.media).chain(sub.project.seq.clips().filter_map(|c| c.multicam.as_ref()).flat_map(|m| m.angles.iter().map(|a| a.media))).collect();
    sub.project.media.retain(|m| used.contains(&m.id));
    Ok(json!({ "path": path, "text": sub.to_file_text(), "clips": keep.len(), "files": sub.project.media.len() }))
}

fn save_copy(s: &mut Session, p: &Value) -> Result<Value> {
    let path = path_of(p)?;
    Ok(json!({ "path": path, "text": s.to_file_text() }))
}

fn export_frame(s: &mut Session, p: &Value) -> Result<Value> {
    let format = text(p, "format").unwrap_or("png");
    if !["png", "jpeg", "tiff", "bmp"].contains(&format) {
        bail!("The still must be png, jpeg, tiff or bmp.");
    }
    if let Some(d) = p.get("depth") {
        let d = d.as_i64().or_else(|| d.as_str().and_then(|t| t.parse().ok())).unwrap_or(8);
        if d != 8 {
            bail!("Only 8 bits per colour are available for stills.");
        }
    }
    let target = text(p, "target").unwrap_or("program");
    if !["program", "source"].contains(&target) {
        bail!("The target must be program or source.");
    }
    if target == "source" {
        let m = need(id(p, "item").or_else(|| s.source.as_ref().map(|x| x.media)), "which library file (item)")?;
        let Some(media) = s.project.media(m) else { bail!("That file is not in the library.") };
        if !media.has_video {
            bail!("\"{}\" has no picture.", media.name);
        }
    }
    if flag(p, "done") != Some(true) {
        bail!("Lara has to draw the frame first. Use this from the app or the command-line tool.");
    }
    let mut out = json!({ "path": text(p, "path") });
    if flag(p, "import") == Some(true) {
        let Some(info) = p.get("info").cloned() else { bail!("Lara could not read the saved picture to add it to the library.") };
        let mut q = info;
        q["path"] = json!(text(p, "path").unwrap_or(""));
        out["media"] = media_add(s, &q)?["media"].clone();
    }
    Ok(out)
}
