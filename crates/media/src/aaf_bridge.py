# Reads and writes AAF files for Lara, using the pyaaf2 library.
#   python aaf_bridge.py check                       -> prints "ok" if pyaaf2 can be used
#   python aaf_bridge.py write description.json out.aaf
#   python aaf_bridge.py read in.aaf                 -> prints the description as JSON
import json
import os
import sys
from fractions import Fraction
from pathlib import Path


def uri(path):
    p = Path(path)
    try:
        return p.absolute().as_uri()
    except Exception:
        return "file:///" + str(path).replace("\\", "/")


def from_uri(u):
    from urllib.parse import unquote, urlparse
    if not u:
        return ""
    if u.startswith("file:"):
        parsed = urlparse(u)
        p = unquote(parsed.path)
        if os.name == "nt" and len(p) > 2 and p[0] == "/" and p[2] == ":":
            p = p[1:]
        if parsed.netloc and parsed.netloc != "localhost":
            p = "//" + parsed.netloc + p
        return p
    return unquote(u)


def write(desc, out):
    import aaf2
    fps = Fraction(desc["fps"][0], desc["fps"][1])
    with aaf2.open(out, "w") as f:
        comp = f.create.CompositionMob(desc["name"])
        f.content.mobs.append(comp)
        try:
            comp.usage = "Usage_TopLevel"
        except Exception:
            pass
        masters = {}
        for m in desc["media"]:
            mfps = Fraction(m["fps"][0], m["fps"][1]) if m.get("fps") else fps
            length = max(1, int(round(m["duration"] * mfps)))
            src = f.create.SourceMob(m["name"])
            f.content.mobs.append(src)
            d = f.create.ImportDescriptor()
            loc = f.create.NetworkLocator()
            loc["URLString"].value = uri(m["path"])
            d["Locator"].append(loc)
            src.descriptor = d
            master = f.create.MasterMob(m["name"])
            f.content.mobs.append(master)
            info = {"master": master, "fps": mfps, "slots": {}}
            kinds = []
            if m.get("hasVideo", True):
                kinds.append("picture")
            if m.get("hasAudio", False):
                kinds.append("sound")
            for kind in kinds:
                s = src.create_empty_slot(mfps, kind)
                s.segment.length = length
                ref = src.create_source_clip(slot_id=s.slot_id, start=0, length=length, media_kind=kind)
                ms = master.create_timeline_slot(mfps)
                ms.segment = ref
                info["slots"][kind] = ms.slot_id
            masters[m["id"]] = info
        for track in desc["tracks"]:
            kind = "picture" if track["kind"] == "video" else "sound"
            slot = comp.create_timeline_slot(fps)
            slot.name = track.get("name", "")
            seq = f.create.Sequence(media_kind=kind)
            slot.segment = seq
            pos = 0
            for c in track["clips"]:
                start = int(round(c["start"] * fps))
                length = max(1, int(round(c["dur"] * fps)))
                if start > pos:
                    seq.components.append(f.create.Filler(kind, start - pos))
                info = masters.get(c["media"])
                if info is None or kind not in info["slots"]:
                    seq.components.append(f.create.Filler(kind, length))
                else:
                    src_in = int(round(c["srcIn"] * info["fps"]))
                    clip = info["master"].create_source_clip(slot_id=info["slots"][kind], start=src_in, length=length, media_kind=kind)
                    seq.components.append(clip)
                pos = start + length


def resolve(mob, slot_id, start):
    """Follow a source clip down the chain of mobs to the one that knows where the file is."""
    import aaf2
    seen = 0
    while mob is not None and seen < 12:
        seen += 1
        desc = getattr(mob, "descriptor", None)
        if desc is not None:
            try:
                locs = desc["Locator"].value
            except Exception:
                locs = []
            for loc in locs:
                try:
                    return from_uri(loc["URLString"].value), mob.name or ""
                except Exception:
                    pass
        try:
            slot = mob.slots.get(slot_id) if hasattr(mob.slots, "get") else None
        except Exception:
            slot = None
        if slot is None:
            for s in mob.slots:
                if s.slot_id == slot_id:
                    slot = s
        if slot is None:
            break
        seg = slot.segment
        if isinstance(seg, aaf2.components.SourceClip) and seg.mob is not None:
            mob, slot_id = seg.mob, seg.slot_id
        else:
            break
    return "", (mob.name if mob is not None else "")


def read(path):
    import aaf2
    out = {"name": "", "fps": [30, 1], "tracks": []}
    with aaf2.open(path, "r") as f:
        comps = list(f.content.compositionmobs())
        tops = [m for m in comps if str(m.usage or "") == "Usage_TopLevel"] or comps
        if not tops:
            raise SystemExit("There is no timeline (composition) in this AAF file.")
        comp = tops[0]
        out["name"] = comp.name or "Imported"
        for slot in comp.slots:
            if not isinstance(slot, aaf2.mobslots.TimelineMobSlot):
                continue
            seg = slot.segment
            kind_name = str(getattr(seg, "media_kind", "") or "").lower()
            if kind_name not in ("picture", "sound"):
                continue
            rate = Fraction(slot.edit_rate)
            if not out["tracks"]:
                out["fps"] = [rate.numerator, rate.denominator]
            comps_list = list(seg.components) if isinstance(seg, aaf2.components.Sequence) else [seg]
            pos = 0
            clips = []
            for c in comps_list:
                length = int(c.length or 0)
                if isinstance(c, aaf2.components.SourceClip):
                    p, name = ("", "")
                    mfps = rate
                    mob = None
                    try:
                        mob = c.mob
                    except Exception:
                        mob = None
                    if mob is not None:
                        p, name = resolve(mob, c.slot_id, c.start)
                        try:
                            s0 = [s for s in mob.slots if s.slot_id == c.slot_id]
                            if s0 and hasattr(s0[0], "edit_rate"):
                                mfps = Fraction(s0[0].edit_rate)
                        except Exception:
                            pass
                    clips.append({"start": float(Fraction(pos) / rate), "dur": float(Fraction(length) / rate), "srcIn": float(Fraction(int(c.start or 0)) / mfps), "name": name, "path": p})
                    pos += length
                elif isinstance(c, aaf2.components.Transition):
                    # A transition overlaps its neighbours; it takes no time of its own on the track.
                    pass
                else:
                    pos += length
            out["tracks"].append({"kind": "video" if kind_name == "picture" else "audio", "name": slot.name or "", "clips": clips})
    return out


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else ""
    if mode == "check":
        import aaf2  # noqa: F401
        print("ok")
    elif mode == "write":
        with open(sys.argv[2], encoding="utf-8") as fh:
            desc = json.load(fh)
        write(desc, sys.argv[3])
    elif mode == "read":
        sys.stdout.reconfigure(encoding="utf-8")
        print(json.dumps(read(sys.argv[2])))
    else:
        raise SystemExit("usage: aaf_bridge.py check|write|read")


if __name__ == "__main__":
    main()
