---
name: sound-mix
description: Mix and repair sound in Lara with Lara's own sound tools - clean dialogue (noise, hum, echo, harsh S), sound types and their settings, music under speech with ducking, levels and fades, EQ and compression, sound effects on cuts, and hitting a loudness target for YouTube, social or broadcast. Load it for any sound work or before finishing a video.
---

# Sound in Lara

Mix only with Lara's tools (clip volume and fades, sound effects, sound types, the mixer). Never mix in code or FFmpeg:
the person must be able to move every fader and see every effect.

## Order of work
1. Repair dialogue. 2. Set each clip's sound type. 3. Balance levels. 4. Music and effects. 5. Loudness and check.

## Repair (effects on the dialogue clips; kinds from list_effects, type sound)
- denoise (steady hiss, fans), hum_remover (50/60 Hz hum), dereverb (room echo), declicker (clicks, mouth noise),
  de_esser (harsh S), speech_enhance or voice_polish (clearer speech in one step).
- Start gentle; listen-check with measure_loudness and, if a listening add-on is installed, its tools.

## Sound types (the quick way to good settings)
- `sound-role.set-type` with type dialogue, music, sfx or ambience gives a clip settings that suit it.
- `sound-role.set` changes one setting (dialogue: compress, warmth, presence, quiet_noise, rumble, deess, reverb;
  music: bass, treble, width...). `sound-role.inspect` shows the settings and ranges.
- `sound-role.auto-match` sets clips to a common loudness.

## Levels
- Dialogue sits around -18 to -14 LUFS short-term; music 12-20 dB under speech while people talk; ambience lower still.
- set_clip volume (dB) for a clip; fades with set_clip fade-in and fade-out (0.3-1 s for music, 0.05-0.1 s on cuts
  to avoid clicks).
- The mixer (mix.*) for track levels and automation; keys (key.set prop volume) for a level that changes over time.

## Music under speech
- `sound-role.generate-ducking` finds the speech and lowers the music there (amount -10 to -15 dB, fade 0.3-0.5 s).
- Cut music on bar lines; end on the music's ending (clip.fit-music fits a track to a length).
- Free music: find_music / get_music (licences allow monetised videos; the credit goes in CREDITS.txt).

## Effects and ambience
- A whoosh on a fast cut, a hit on a title, a riser into a reveal: find_sound / get_music, or list_sfx / make_sfx
  when a sound add-on is installed (make_sfx `peak` puts the loudest moment on the cut).
- Room tone or ambience under talking heads hides edits.

## EQ and dynamics (when sound types are not enough)
- highpass at 80-100 Hz on voices; parametric_eq or graphic_eq_10 for presence (2-5 kHz) and mud (200-400 Hz cut).
- compressor gently (ratio 2-4); peak_limiter at -1 dB on the master or the music.

## Loudness target and check
- YouTube and social: -14 LUFS integrated, peaks under -1 dBTP. Broadcast: -23 LUFS (EBU R128).
- measure_loudness on the finished timeline. If off, adjust the master (mix) or the mastering effect, then measure
  again.
- Last check: speech is always understandable; nothing clips; music does not end abruptly.
