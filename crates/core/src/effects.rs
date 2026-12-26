//! The list of effects a clip can have, with plain names and the range of each setting.
//! The pictures they make are drawn by `lara-render`; this list only says what exists.

use serde_json::{json, Value};

pub struct EParam {
    pub name: &'static str,
    pub title: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

pub struct EffectDef {
    pub kind: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    pub help: &'static str,
    pub params: &'static [EParam],
}

const fn p(name: &'static str, title: &'static str, min: f64, max: f64, default: f64) -> EParam {
    EParam { name, title, min, max, default }
}

macro_rules! fx {
    ($kind:literal, $title:literal, $group:literal, $help:literal, [$($p:expr),* $(,)?]) => {
        EffectDef { kind: $kind, title: $title, group: $group, help: $help, params: &[$($p),*] }
    };
}

const AMOUNT: EParam = p("amount", "Amount", 0.0, 100.0, 100.0);

pub static EFFECTS: &[EffectDef] = &[
    // Colour
    fx!("brightness_contrast", "Brightness and contrast", "Colour", "Make the picture lighter or darker, flatter or punchier.", [
        p("brightness", "Brightness", -100.0, 100.0, 0.0), p("contrast", "Contrast", -100.0, 100.0, 0.0)]),
    fx!("color_adjust", "Colour adjust", "Colour", "Brightness, contrast, colour shift and colour strength in one place.", [
        p("brightness", "Brightness", -100.0, 100.0, 0.0), p("contrast", "Contrast", -100.0, 100.0, 0.0),
        p("hue", "Colour shift", -180.0, 180.0, 0.0), p("saturation", "Colour strength", 0.0, 200.0, 100.0)]),
    fx!("levels", "Levels", "Colour", "Set what counts as black and white, and how bright the middle looks.", [
        p("in_black", "Black point", 0.0, 255.0, 0.0), p("in_white", "White point", 0.0, 255.0, 255.0), p("gamma", "Middle brightness", 0.1, 5.0, 1.0),
        p("out_black", "Lowest output", 0.0, 255.0, 0.0), p("out_white", "Highest output", 0.0, 255.0, 255.0)]),
    fx!("gamma", "Middle brightness", "Colour", "Lighten or darken the middle tones without touching black and white.", [p("gamma", "Gamma", 0.1, 5.0, 1.0)]),
    fx!("tint", "Tint", "Colour", "Colour the dark and light parts of the picture.", [
        p("black_r", "Dark red", 0.0, 255.0, 0.0), p("black_g", "Dark green", 0.0, 255.0, 0.0), p("black_b", "Dark blue", 0.0, 255.0, 0.0),
        p("white_r", "Light red", 0.0, 255.0, 255.0), p("white_g", "Light green", 0.0, 255.0, 255.0), p("white_b", "Light blue", 0.0, 255.0, 255.0), AMOUNT]),
    fx!("black_white", "Black and white", "Colour", "Remove the colour.", [AMOUNT]),
    fx!("invert", "Invert", "Colour", "Turn every colour into its opposite.", [AMOUNT]),
    fx!("vignette", "Vignette", "Colour", "Darken the corners.", [
        p("amount", "Darkness", 0.0, 100.0, 50.0), p("size", "Size", 0.0, 100.0, 60.0), p("softness", "Softness", 0.0, 100.0, 50.0)]),
    fx!("color_wheels", "Colour wheels", "Colour", "Tint the shadows, middle and highlights separately.", [
        p("lift_r", "Shadows red", -100.0, 100.0, 0.0), p("lift_g", "Shadows green", -100.0, 100.0, 0.0), p("lift_b", "Shadows blue", -100.0, 100.0, 0.0),
        p("gamma_r", "Middle red", -100.0, 100.0, 0.0), p("gamma_g", "Middle green", -100.0, 100.0, 0.0), p("gamma_b", "Middle blue", -100.0, 100.0, 0.0),
        p("gain_r", "Highlights red", -100.0, 100.0, 0.0), p("gain_g", "Highlights green", -100.0, 100.0, 0.0), p("gain_b", "Highlights blue", -100.0, 100.0, 0.0),
        p("saturation", "Colour strength", 0.0, 200.0, 100.0)]),
    fx!("cdl", "Slope, offset, power", "Colour", "The standard three-number grade that is passed between colour programs.", [
        p("slope_r", "Slope red", 0.0, 4.0, 1.0), p("slope_g", "Slope green", 0.0, 4.0, 1.0), p("slope_b", "Slope blue", 0.0, 4.0, 1.0),
        p("offset_r", "Offset red", -100.0, 100.0, 0.0), p("offset_g", "Offset green", -100.0, 100.0, 0.0), p("offset_b", "Offset blue", -100.0, 100.0, 0.0),
        p("power_r", "Power red", 0.1, 4.0, 1.0), p("power_g", "Power green", 0.1, 4.0, 1.0), p("power_b", "Power blue", 0.1, 4.0, 1.0),
        p("saturation", "Colour strength", 0.0, 4.0, 1.0)]),
    fx!("channel_mix", "Colour mixer", "Colour", "Mix how much of each colour goes into each other colour.", [
        p("rr", "Red from red", -200.0, 200.0, 100.0), p("rg", "Red from green", -200.0, 200.0, 0.0), p("rb", "Red from blue", -200.0, 200.0, 0.0),
        p("gr", "Green from red", -200.0, 200.0, 0.0), p("gg", "Green from green", -200.0, 200.0, 100.0), p("gb", "Green from blue", -200.0, 200.0, 0.0),
        p("br", "Blue from red", -200.0, 200.0, 0.0), p("bg", "Blue from green", -200.0, 200.0, 0.0), p("bb", "Blue from blue", -200.0, 200.0, 100.0)]),
    fx!("keep_one_colour", "Keep one colour", "Colour", "Keep one colour and turn everything else grey.", [
        p("hue", "Colour (0 to 360)", 0.0, 360.0, 0.0), p("range", "How wide", 0.0, 180.0, 30.0), p("softness", "Softness", 0.0, 100.0, 20.0), p("invert", "Grey out that colour instead", 0.0, 1.0, 0.0)]),
    fx!("swap_colour", "Swap a colour", "Colour", "Turn one colour into another.", [
        p("from_hue", "From colour (0 to 360)", 0.0, 360.0, 0.0), p("range", "How wide", 0.0, 180.0, 30.0),
        p("to_hue", "To colour (0 to 360)", 0.0, 360.0, 120.0), p("saturation", "Strength of new colour", 0.0, 200.0, 100.0)]),
    fx!("extract", "Black and white by brightness", "Colour", "Turn the picture into black, white and greys using a brightness range.", [
        p("black_in", "Black below", 0.0, 255.0, 0.0), p("white_in", "White above", 0.0, 255.0, 255.0), p("softness", "Softness", 0.0, 255.0, 0.0)]),
    fx!("posterize", "Posterise", "Colour", "Reduce the number of colours for a flat poster look.", [p("levels", "Levels", 2.0, 64.0, 8.0)]),
    fx!("limiter", "Broadcast limiter", "Colour", "Keep brightness inside the range television allows.", [p("min", "Lowest", 0.0, 255.0, 16.0), p("max", "Highest", 0.0, 255.0, 235.0)]),
    // Blur and sharpen
    fx!("gaussian_blur", "Blur", "Blur and sharpen", "Soften the picture.", [p("radius", "Amount", 0.0, 200.0, 20.0)]),
    fx!("directional_blur", "Motion blur", "Blur and sharpen", "Smear the picture in one direction.", [p("angle", "Direction", -180.0, 180.0, 0.0), p("length", "Length", 0.0, 200.0, 30.0)]),
    fx!("sharpen", "Sharpen", "Blur and sharpen", "Make edges crisper.", [p("amount", "Amount", 0.0, 100.0, 30.0)]),
    fx!("fine_sharpen", "Fine sharpen", "Blur and sharpen", "Sharpen with control over how wide and how strong.", [
        p("amount", "Amount", 0.0, 500.0, 100.0), p("radius", "Width", 0.0, 50.0, 3.0), p("threshold", "Ignore small changes", 0.0, 255.0, 0.0)]),
    fx!("colour_blur", "Colour blur", "Blur and sharpen", "Blur red, green and blue by different amounts.", [
        p("red", "Red", 0.0, 100.0, 0.0), p("green", "Green", 0.0, 100.0, 0.0), p("blue", "Blue", 0.0, 100.0, 0.0)]),
    // Stylise
    fx!("mosaic", "Pixelate", "Stylise", "Turn the picture into big blocks.", [p("blocks", "Blocks across", 2.0, 200.0, 24.0)]),
    fx!("edge_lines", "Outline", "Stylise", "Show only the edges, like a line drawing.", [
        p("strength", "Strength", 0.0, 100.0, 25.0), p("invert", "Light lines on dark", 0.0, 1.0, 0.0), p("mix", "Mix with picture", 0.0, 100.0, 100.0)]),
    fx!("emboss", "Emboss", "Stylise", "Make the picture look carved in metal.", [
        p("direction", "Light direction", -180.0, 180.0, 45.0), p("relief", "Depth", 0.0, 10.0, 2.0), p("keep_color", "Keep the colours", 0.0, 1.0, 0.0)]),
    fx!("median", "Smooth out specks", "Stylise", "Remove small specks while keeping edges.", []),
    fx!("noise", "Film grain", "Stylise", "Add grain.", [p("amount", "Amount", 0.0, 100.0, 15.0), p("color", "Coloured grain", 0.0, 1.0, 0.0)]),
    fx!("strobe", "Strobe", "Stylise", "Flash the whole picture to a colour again and again.", [
        p("period", "Seconds between flashes", 0.02, 5.0, 0.5), p("flash", "How long it flashes (0 to 1)", 0.0, 1.0, 0.1),
        p("color_r", "Red", 0.0, 255.0, 255.0), p("color_g", "Green", 0.0, 255.0, 255.0), p("color_b", "Blue", 0.0, 255.0, 255.0)]),
    // Transform
    fx!("flip_horizontal", "Flip sideways", "Transform", "Mirror left and right.", []),
    fx!("flip_vertical", "Flip upside down", "Transform", "Mirror top and bottom.", []),
    fx!("crop", "Crop", "Transform", "Cut away the edges, softly if you like.", [
        p("left", "Left", 0.0, 100.0, 0.0), p("right", "Right", 0.0, 100.0, 0.0), p("top", "Top", 0.0, 100.0, 0.0), p("bottom", "Bottom", 0.0, 100.0, 0.0), p("feather", "Soft edge", 0.0, 200.0, 0.0)]),
    fx!("rounded_corners", "Rounded corners", "Transform", "Round the corners of the picture.", [p("radius", "Roundness", 0.0, 100.0, 20.0)]),
    fx!("offset", "Slide around", "Transform", "Shift the picture and wrap what falls off one side onto the other.", [p("x", "Sideways", -100.0, 100.0, 0.0), p("y", "Up and down", -100.0, 100.0, 0.0)]),
    fx!("mirror", "Mirror", "Transform", "Reflect one side of the picture onto the other.", [
        p("angle", "Direction", -180.0, 180.0, 0.0), p("center_x", "Centre across", 0.0, 100.0, 50.0), p("center_y", "Centre down", 0.0, 100.0, 50.0)]),
    fx!("shake", "Camera shake", "Transform", "Shake the picture like a handheld camera.", [p("amount", "Strength", 0.0, 200.0, 20.0), p("speed", "Speed", 0.0, 10.0, 2.0)]),
    // Distort
    fx!("twirl", "Twirl", "Distort", "Swirl the middle of the picture.", [
        p("angle", "Turn", -720.0, 720.0, 90.0), p("radius", "Size", 0.0, 100.0, 50.0), p("center_x", "Centre across", 0.0, 100.0, 50.0), p("center_y", "Centre down", 0.0, 100.0, 50.0)]),
    fx!("magnify", "Magnify", "Distort", "Enlarge a round part of the picture.", [
        p("amount", "Zoom (percent)", 100.0, 800.0, 200.0), p("radius", "Size", 0.0, 100.0, 30.0), p("center_x", "Centre across", 0.0, 100.0, 50.0), p("center_y", "Centre down", 0.0, 100.0, 50.0)]),
    fx!("bulge", "Bulge", "Distort", "Make the picture bulge out or pinch in.", [p("amount", "Amount", -100.0, 100.0, 50.0), p("radius", "Size", 0.0, 100.0, 80.0)]),
    fx!("waves", "Waves", "Distort", "Ripple the picture like water.", [
        p("height", "Wave height", 0.0, 100.0, 10.0), p("length", "Wave length", 2.0, 600.0, 120.0), p("speed", "Speed", -5.0, 5.0, 1.0), p("vertical", "Waves run up and down", 0.0, 1.0, 0.0)]),
    fx!("lens_curve", "Lens curve", "Distort", "Bend the picture like a wide or narrow lens.", [p("curvature", "Curve", -100.0, 100.0, 20.0)]),
    // Keying
    fx!("color_key", "Remove a colour", "Keying", "Make one colour see-through.", [
        p("key_r", "Red", 0.0, 255.0, 0.0), p("key_g", "Green", 0.0, 255.0, 255.0), p("key_b", "Blue", 0.0, 255.0, 0.0),
        p("tolerance", "How close", 0.0, 100.0, 30.0), p("softness", "Softness", 0.0, 100.0, 10.0)]),
    fx!("chroma_key", "Green screen", "Keying", "Cut out a green or blue background and clean up the colour spill.", [
        p("key_r", "Red", 0.0, 255.0, 0.0), p("key_g", "Green", 0.0, 255.0, 255.0), p("key_b", "Blue", 0.0, 255.0, 0.0),
        p("similarity", "How close", 0.0, 100.0, 40.0), p("smoothness", "Softness", 0.0, 100.0, 20.0), p("spill", "Remove colour spill", 0.0, 100.0, 50.0)]),
    fx!("brightness_key", "Remove light or dark", "Keying", "Make the lightest or darkest parts see-through.", [
        p("threshold", "Cut-off", 0.0, 100.0, 50.0), p("tolerance", "Softness", 0.0, 100.0, 10.0), p("keep_dark", "Remove the light parts", 0.0, 1.0, 0.0)]),
    fx!("opacity_amount", "See-through amount", "Keying", "Change how see-through the picture is, or swap solid and see-through.", [
        p("opacity", "Opacity", 0.0, 100.0, 100.0), p("invert", "Swap solid and see-through", 0.0, 1.0, 0.0)]),
    // Light and generate
    fx!("rgb_split", "Colour split", "Light and generate", "Separate red and blue like a damaged lens.", [p("distance", "Distance", 0.0, 100.0, 8.0), p("angle", "Direction", -180.0, 180.0, 0.0)]),
    fx!("glow", "Glow", "Light and generate", "Make the bright parts bloom.", [
        p("threshold", "What counts as bright", 0.0, 255.0, 180.0), p("radius", "Spread", 0.0, 200.0, 40.0), p("intensity", "Strength", 0.0, 300.0, 100.0)]),
    fx!("gradient", "Colour gradient", "Light and generate", "Fade from one colour to another across the picture.", [
        p("start_r", "Start red", 0.0, 255.0, 255.0), p("start_g", "Start green", 0.0, 255.0, 120.0), p("start_b", "Start blue", 0.0, 255.0, 0.0),
        p("end_r", "End red", 0.0, 255.0, 0.0), p("end_g", "End green", 0.0, 255.0, 60.0), p("end_b", "End blue", 0.0, 255.0, 255.0),
        p("angle", "Direction", -180.0, 180.0, 90.0), p("radial", "Round instead of straight", 0.0, 1.0, 0.0), p("blend", "Strength", 0.0, 100.0, 50.0)]),
    fx!("gradient4", "Four-corner gradient", "Light and generate", "Blend four colours, one from each corner.", [
        p("tl_r", "Top left red", 0.0, 255.0, 255.0), p("tl_g", "Top left green", 0.0, 255.0, 0.0), p("tl_b", "Top left blue", 0.0, 255.0, 0.0),
        p("tr_r", "Top right red", 0.0, 255.0, 255.0), p("tr_g", "Top right green", 0.0, 255.0, 255.0), p("tr_b", "Top right blue", 0.0, 255.0, 0.0),
        p("bl_r", "Bottom left red", 0.0, 255.0, 0.0), p("bl_g", "Bottom left green", 0.0, 255.0, 0.0), p("bl_b", "Bottom left blue", 0.0, 255.0, 255.0),
        p("br_r", "Bottom right red", 0.0, 255.0, 0.0), p("br_g", "Bottom right green", 0.0, 255.0, 255.0), p("br_b", "Bottom right blue", 0.0, 255.0, 255.0),
        p("blend", "Strength", 0.0, 100.0, 50.0)]),
    // More picture effects
    fx!("defocus_blur", "Lens blur", "Blur and sharpen", "Blur the whole picture as an out-of-focus lens would.", [p("percent", "Amount", 0.0, 100.0, 10.0)]),
    fx!("bokeh_blur", "Bokeh blur", "Blur and sharpen", "Blur so bright spots bloom into the shape of the lens.", [p("amount", "Amount", 0.0, 100.0, 30.0), p("shape", "Shape (0 round, 1 triangle, 2 square, 3 pentagon, 4 hexagon, 5 octagon)", 0.0, 5.0, 0.0), p("rotation", "Turn the shape", 0.0, 360.0, 0.0), p("highlight", "Bloom the bright spots", 0.0, 100.0, 40.0), p("threshold", "What counts as bright", 0.0, 255.0, 200.0)]),
    fx!("blur_by_brightness", "Blur by brightness", "Blur and sharpen", "Blur the bright parts of the picture more than the dark parts. It uses the picture's own brightness.", [p("max", "Most blur", 0.0, 100.0, 20.0), p("invert", "Blur the dark parts instead", 0.0, 1.0, 0.0)]),
    fx!("focus_blur", "Focus band", "Blur and sharpen", "Keep a band of the picture sharp and blur the rest, like a tilt-shift lens.", [p("center_x", "Band centre across", 0.0, 100.0, 50.0), p("center_y", "Band centre down", 0.0, 100.0, 50.0), p("angle", "Tilt of the band", -180.0, 180.0, 0.0), p("size", "Sharp band size", 0.0, 100.0, 30.0), p("feather", "How slowly it blurs", 0.0, 100.0, 30.0), p("amount", "Blur", 0.0, 100.0, 40.0), p("show", "Show the band instead", 0.0, 1.0, 0.0)]),
    fx!("calm_thin_lines", "Calm thin lines", "Blur and sharpen", "Soften up and down so thin horizontal lines stop flickering.", [p("softness", "Softness", 0.0, 100.0, 40.0)]),
    fx!("replicate", "Tile the picture", "Transform", "Fill the frame with copies of the picture.", [p("count", "Copies across and down", 1.0, 20.0, 2.0)]),
    fx!("clone", "Grid of copies", "Transform", "Show the picture several times in a grid, with gaps, and mirrored if you like.", [p("columns", "Columns", 1.0, 12.0, 2.0), p("rows", "Rows", 1.0, 12.0, 2.0), p("gap", "Gap", 0.0, 200.0, 10.0), p("mirror", "Mirror every other copy", 0.0, 1.0, 0.0)]),
    fx!("transform", "Move, scale and turn", "Transform", "Move, scale, lean and turn the picture inside its frame.", [p("anchor_x", "Anchor across (%)", 0.0, 100.0, 50.0), p("anchor_y", "Anchor down (%)", 0.0, 100.0, 50.0), p("position_x", "Move across (%)", -100.0, 100.0, 0.0), p("position_y", "Move down (%)", -100.0, 100.0, 0.0), p("scale", "Scale", 1.0, 400.0, 100.0), p("scale_height", "Scale height", 1.0, 400.0, 100.0), p("uniform", "Scale both together", 0.0, 1.0, 1.0), p("skew", "Lean", -85.0, 85.0, 0.0), p("skew_axis", "Lean direction", -180.0, 180.0, 0.0), p("rotation", "Turn", -360.0, 360.0, 0.0), p("opacity", "Opacity", 0.0, 100.0, 100.0)]),
    fx!("swivel_tilt", "Swivel and tilt", "Transform", "Turn the picture like a card in space.", [p("swivel", "Swivel", -90.0, 90.0, 0.0), p("tilt", "Tilt", -90.0, 90.0, 0.0), p("distance", "Move away", -1000.0, 2000.0, 0.0)]),
    fx!("rotate_3d", "Turn in space", "Transform", "Turn the picture about all three directions, with perspective.", [p("rot_x", "Tip forward", -180.0, 180.0, 0.0), p("rot_y", "Swing sideways", -180.0, 180.0, 0.0), p("rot_z", "Turn flat", -180.0, 180.0, 0.0), p("perspective", "Perspective", 10.0, 500.0, 200.0), p("z", "Move away (%)", -200.0, 400.0, 0.0), p("hide_back", "Hide the back", 0.0, 1.0, 0.0)]),
    fx!("pin_corners", "Pin the corners", "Distort", "Move the four corners of the picture to make it fit a flat shape in perspective.", [p("ul_x", "Upper left across", -200.0, 300.0, 0.0), p("ul_y", "Upper left down", -200.0, 300.0, 0.0), p("ur_x", "Upper right across", -200.0, 300.0, 100.0), p("ur_y", "Upper right down", -200.0, 300.0, 0.0), p("lr_x", "Lower right across", -200.0, 300.0, 100.0), p("lr_y", "Lower right down", -200.0, 300.0, 100.0), p("ll_x", "Lower left across", -200.0, 300.0, 0.0), p("ll_y", "Lower left down", -200.0, 300.0, 100.0)]),
    fx!("ripple_warp", "Ripple and warp", "Distort", "Push the picture about with flowing noise, like heat haze or water. Kinds: 0 turbulent, 1 bulge, 2 twist, 3 sideways, 4 up and down.", [p("displacement", "Kind (0 to 4)", 0.0, 4.0, 0.0), p("amount", "Amount", 0.0, 300.0, 50.0), p("size", "Size", 5.0, 500.0, 100.0), p("offset_x", "Shift across", -2000.0, 2000.0, 0.0), p("offset_y", "Shift down", -2000.0, 2000.0, 0.0), p("complexity", "Detail", 1.0, 6.0, 3.0), p("evolution", "Change over time", 0.0, 10.0, 1.0), p("seed", "Pattern", 0.0, 1000.0, 0.0)]),
    fx!("grow", "Grow", "Transform", "Start small and grow to full size over the first moments of the clip.", [p("from", "Start size (%)", 0.0, 400.0, 0.0), p("to", "End size (%)", 0.0, 400.0, 100.0), p("center_x", "Grow from across (%)", 0.0, 100.0, 50.0), p("center_y", "Grow from down (%)", 0.0, 100.0, 50.0), p("seconds", "Takes (s)", 0.05, 30.0, 1.0), p("easing", "Easing (0 even, 1 smooth, 2 slow start, 3 slow end)", 0.0, 3.0, 1.0)]),
    fx!("shrink", "Shrink", "Transform", "Start full size and shrink away over the first moments of the clip.", [p("from", "Start size (%)", 0.0, 400.0, 100.0), p("to", "End size (%)", 0.0, 400.0, 0.0), p("center_x", "Shrink to across (%)", 0.0, 100.0, 50.0), p("center_y", "Shrink to down (%)", 0.0, 100.0, 50.0), p("seconds", "Takes (s)", 0.05, 30.0, 1.0), p("easing", "Easing (0 even, 1 smooth, 2 slow start, 3 slow end)", 0.0, 3.0, 1.0)]),
    fx!("move", "Slide across", "Transform", "Slide the picture from one place to another over the first moments of the clip.", [p("from_x", "Start across (%)", -200.0, 200.0, -100.0), p("from_y", "Start down (%)", -200.0, 200.0, 0.0), p("to_x", "End across (%)", -200.0, 200.0, 0.0), p("to_y", "End down (%)", -200.0, 200.0, 0.0), p("seconds", "Takes (s)", 0.05, 30.0, 1.0), p("easing", "Easing (0 even, 1 smooth, 2 slow start, 3 slow end)", 0.0, 3.0, 1.0), p("motion_blur", "Smear while moving", 0.0, 1.0, 0.0)]),
    fx!("spin", "Spin", "Transform", "Turn the picture round over the first moments of the clip.", [p("amount", "Turn (degrees)", -3600.0, 3600.0, 360.0), p("center_x", "Turn about across (%)", 0.0, 100.0, 50.0), p("center_y", "Turn about down (%)", 0.0, 100.0, 50.0), p("scale", "End size (%)", 0.0, 400.0, 100.0), p("seconds", "Takes (s)", 0.05, 30.0, 1.0), p("easing", "Easing (0 even, 1 smooth, 2 slow start, 3 slow end)", 0.0, 3.0, 1.0)]),
    fx!("spacer", "Margins", "Transform", "Shrink the picture to leave margins round it, with rounded corners and a colour behind.", [p("left", "Left (%)", 0.0, 50.0, 5.0), p("top", "Top (%)", 0.0, 50.0, 5.0), p("right", "Right (%)", 0.0, 50.0, 5.0), p("bottom", "Bottom (%)", 0.0, 50.0, 5.0), p("uniform", "Same on all sides as left and top", 0.0, 1.0, 1.0), p("radius", "Round the corners", 0.0, 100.0, 0.0), p("fill", "Fill the margins", 0.0, 1.0, 1.0), p("color_r", "Margin red", 0.0, 255.0, 0.0), p("color_g", "Margin green", 0.0, 255.0, 0.0), p("color_b", "Margin blue", 0.0, 255.0, 0.0)]),
    fx!("wiggle", "Wiggle", "Transform", "Shake the picture about at random, smoothly.", [p("frequency", "Speed (per second)", 0.1, 30.0, 2.0), p("amount", "Move", 0.0, 400.0, 40.0), p("rotation", "Turn", 0.0, 90.0, 3.0), p("scale", "Grow and shrink (%)", 0.0, 100.0, 0.0), p("dimensions", "Move (0 both ways, 1 across, 2 up and down)", 0.0, 2.0, 0.0), p("seed", "Pattern", 0.0, 1000.0, 0.0)]),
    fx!("snap_edges", "Snap to the edges", "Transform", "Move what is in the picture (the solid part) to a side or the middle of the frame.", [p("horizontal", "Across (0 left, 1 middle, 2 right, 3 stay)", 0.0, 3.0, 1.0), p("vertical", "Up and down (0 top, 1 middle, 2 bottom, 3 stay)", 0.0, 3.0, 1.0), p("margin_x", "Margin across", 0.0, 500.0, 0.0), p("margin_y", "Margin down", 0.0, 500.0, 0.0)]),
    fx!("film_scan_curve", "Film scan curve", "Colour", "Change between a film scan's logarithmic values and ordinary brightness. 0 to ordinary brightness, 1 to the film curve.", [p("conversion", "Which way (0 or 1)", 0.0, 1.0, 0.0), p("black10", "Black point (of 1023)", 0.0, 400.0, 95.0), p("black_internal", "Black level (%)", 0.0, 50.0, 0.0), p("white10", "White point (of 1023)", 300.0, 1023.0, 685.0), p("white_internal", "White level (%)", 50.0, 200.0, 100.0), p("gamma", "Gamma", 0.2, 3.0, 1.7), p("rolloff", "Soften the brightest", 0.0, 100.0, 0.0)]),
    fx!("painted_look", "Painted look", "Stylise", "Make the picture look painted with short brush strokes.", [p("angle", "Direction", -180.0, 180.0, 45.0), p("size", "Brush width", 1.0, 80.0, 8.0), p("length", "Stroke length", 1.0, 200.0, 20.0), p("density", "How many strokes", 0.0, 100.0, 50.0), p("randomness", "Random", 0.0, 100.0, 30.0), p("blend", "Amount (%)", 0.0, 100.0, 100.0)]),
    fx!("rough_edges", "Rough edges", "Stylise", "Make the edge of a see-through shape rough, like torn paper or rust.", [p("edge_type", "Colour the edge (0 no, 1 yes)", 0.0, 1.0, 0.0), p("edge_color_r", "Edge red", 0.0, 255.0, 120.0), p("edge_color_g", "Edge green", 0.0, 255.0, 80.0), p("edge_color_b", "Edge blue", 0.0, 255.0, 40.0), p("border", "Roughness", 0.0, 100.0, 20.0), p("sharpness", "Sharpness", 0.0, 100.0, 25.0), p("scale", "Size of the roughness", 2.0, 500.0, 40.0), p("stretch", "Stretch", 0.2, 5.0, 1.0), p("complexity", "Detail", 1.0, 6.0, 3.0), p("evolution", "Change over time", 0.0, 10.0, 0.0), p("seed", "Pattern", 0.0, 1000.0, 0.0)]),
    fx!("drop_shadow", "Drop shadow", "Light and generate", "Cast a soft shadow from the solid part of a see-through picture, such as a title.", [p("color_r", "Shadow red", 0.0, 255.0, 0.0), p("color_g", "Shadow green", 0.0, 255.0, 0.0), p("color_b", "Shadow blue", 0.0, 255.0, 0.0), p("opacity", "Opacity", 0.0, 100.0, 60.0), p("direction", "Direction", -180.0, 180.0, 135.0), p("distance", "Distance", 0.0, 300.0, 15.0), p("softness", "Softness", 0.0, 300.0, 12.0), p("only", "Shadow only", 0.0, 1.0, 0.0)]),
    fx!("long_shadow", "Long shadow", "Light and generate", "Cast a long straight shadow from the solid part of a see-through picture.", [p("angle", "Direction", -180.0, 180.0, 135.0), p("length", "Length", 1.0, 600.0, 120.0), p("color_r", "Shadow red", 0.0, 255.0, 0.0), p("color_g", "Shadow green", 0.0, 255.0, 0.0), p("color_b", "Shadow blue", 0.0, 255.0, 0.0), p("opacity", "Opacity", 0.0, 100.0, 50.0), p("fade", "Fade out", 0.0, 100.0, 60.0), p("only", "Shadow only", 0.0, 1.0, 0.0)]),
    fx!("edge_bevel", "Bevel the edge", "Light and generate", "Give the edge of a see-through shape a lit, raised look.", [p("thickness", "Thickness", 1.0, 100.0, 8.0), p("angle", "Light from", -180.0, 180.0, 45.0), p("color_r", "Light red", 0.0, 255.0, 255.0), p("color_g", "Light green", 0.0, 255.0, 255.0), p("color_b", "Light blue", 0.0, 255.0, 255.0), p("intensity", "Strength", 0.0, 200.0, 60.0)]),
    fx!("stroke", "Outline", "Light and generate", "Draw an outline round the solid part of a see-through picture. Position: 0 outside, 1 inside, 2 on the edge.", [p("color_r", "Outline red", 0.0, 255.0, 255.0), p("color_g", "Outline green", 0.0, 255.0, 255.0), p("color_b", "Outline blue", 0.0, 255.0, 255.0), p("width", "Width", 1.0, 40.0, 4.0), p("position", "Position (0 to 2)", 0.0, 2.0, 0.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("only", "Outline only", 0.0, 1.0, 0.0)]),
    fx!("shape_glow", "Glow round a shape", "Light and generate", "Add a soft glow round the solid part of a see-through picture.", [p("glow", "Spread", 0.0, 300.0, 30.0), p("brightness", "Strength", 0.0, 255.0, 150.0), p("start_color_r", "Inner glow red", 0.0, 255.0, 255.0), p("start_color_g", "Inner glow green", 0.0, 255.0, 220.0), p("start_color_b", "Inner glow blue", 0.0, 255.0, 120.0), p("end_color_r", "Outer glow red", 0.0, 255.0, 255.0), p("end_color_g", "Outer glow green", 0.0, 255.0, 60.0), p("end_color_b", "Outer glow blue", 0.0, 255.0, 0.0), p("use_end", "Fade to the outer colour", 0.0, 1.0, 1.0), p("fade_out", "Fade out", 0.0, 1.0, 1.0)]),
    fx!("logo_cut", "Cut a logo out", "Keying", "Make the plain ground round a logo see-through. Ground: 0 light, 1 dark.", [p("background", "Ground (0 light, 1 dark)", 0.0, 1.0, 0.0), p("color_r", "Ground colour red", 0.0, 255.0, 255.0), p("color_g", "Ground colour green", 0.0, 255.0, 255.0), p("color_b", "Ground colour blue", 0.0, 255.0, 255.0), p("threshold", "Cut-off", 0.0, 255.0, 128.0), p("softness", "Softness", 0.0, 255.0, 20.0), p("unmultiply", "Take the ground colour out of the edges", 0.0, 1.0, 1.0), p("invert", "Swap kept and removed", 0.0, 1.0, 0.0)]),
    fx!("edge_glow", "Glowing edges", "Light and generate", "Find the edges in the picture and make them glow.", [p("threshold", "How strong an edge", 0.0, 255.0, 40.0), p("width", "Edge width", 0.0, 10.0, 1.0), p("radius", "Spread", 0.0, 100.0, 10.0), p("color_r", "Glow red", 0.0, 255.0, 120.0), p("color_g", "Glow green", 0.0, 255.0, 220.0), p("color_b", "Glow blue", 0.0, 255.0, 255.0), p("intensity", "Strength", 0.0, 400.0, 150.0), p("only", "Glow only", 0.0, 1.0, 0.0)]),
    fx!("echoing_glow", "Echoing glow", "Light and generate", "Make bright parts glow, with fainter bigger copies of the glow behind it.", [p("threshold", "What counts as bright", 0.0, 255.0, 180.0), p("echoes", "Echoes", 1.0, 12.0, 4.0), p("radius", "Spread", 0.0, 200.0, 25.0), p("spread", "How much bigger each echo", 0.0, 100.0, 15.0), p("intensity", "Strength", 0.0, 400.0, 100.0), p("decay", "How fast they fade (%)", 0.0, 100.0, 70.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 255.0), p("color_b", "Colour blue", 0.0, 255.0, 255.0)]),
    fx!("glint", "Star glints", "Light and generate", "Add rays like a camera star filter to the bright spots.", [p("threshold", "What counts as bright", 0.0, 255.0, 220.0), p("rays", "Rays", 2.0, 16.0, 4.0), p("length", "Length", 2.0, 400.0, 80.0), p("rotation", "Turn", -180.0, 180.0, 45.0), p("intensity", "Strength", 0.0, 400.0, 100.0), p("colorize", "Colour the rays", 0.0, 1.0, 0.0), p("color_r", "Rays red", 0.0, 255.0, 255.0), p("color_g", "Rays green", 0.0, 255.0, 240.0), p("color_b", "Rays blue", 0.0, 255.0, 200.0)]),
    fx!("colourful_glow", "Colourful glow", "Light and generate", "A glow with its own colour strength or tint. Mode: 0 adds, 1 screens.", [p("threshold", "What counts as bright", 0.0, 255.0, 150.0), p("radius", "Spread", 0.0, 300.0, 50.0), p("intensity", "Strength", 0.0, 400.0, 120.0), p("saturation", "Colour (%)", 0.0, 300.0, 120.0), p("use_color", "Tint the glow", 0.0, 1.0, 0.0), p("color_r", "Tint red", 0.0, 255.0, 255.0), p("color_g", "Tint green", 0.0, 255.0, 140.0), p("color_b", "Tint blue", 0.0, 255.0, 40.0), p("mode", "Mode (0 add, 1 screen)", 0.0, 1.0, 1.0)]),
    fx!("volumetric_rays", "Light rays", "Light and generate", "Streaks of light from the bright parts toward a point, like sun through haze.", [p("center_x", "Light across (%)", -100.0, 200.0, 50.0), p("center_y", "Light down (%)", -100.0, 200.0, 30.0), p("threshold", "What counts as bright", 0.0, 255.0, 180.0), p("length", "Length (%)", 0.0, 100.0, 70.0), p("intensity", "Strength", 0.0, 400.0, 120.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 235.0), p("color_b", "Colour blue", 0.0, 255.0, 200.0), p("only", "Rays only", 0.0, 1.0, 0.0)]),
    fx!("light_leaks", "Light leaks", "Light and generate", "Soft coloured light drifting across the picture, like film that let light in.", [p("c1_r", "First colour red", 0.0, 255.0, 255.0), p("c1_g", "First colour green", 0.0, 255.0, 120.0), p("c1_b", "First colour blue", 0.0, 255.0, 30.0), p("c2_r", "Second colour red", 0.0, 255.0, 255.0), p("c2_g", "Second colour green", 0.0, 255.0, 40.0), p("c2_b", "Second colour blue", 0.0, 255.0, 120.0), p("intensity", "Strength", 0.0, 300.0, 100.0), p("scale", "Size", 20.0, 1500.0, 400.0), p("direction", "Drift direction", -180.0, 180.0, 20.0), p("speed", "Speed", 0.0, 20.0, 2.0), p("seed", "Pattern", 0.0, 1000.0, 0.0), p("mode", "Mode (0 add, 1 screen)", 0.0, 1.0, 1.0)]),
    fx!("lens_flare", "Lens flare", "Light and generate", "A bright light with a halo, ring and ghosts, as if shot into the sun. Lens: 0 plain, 1 with a streak.", [p("center_x", "Light across (%)", -100.0, 200.0, 30.0), p("center_y", "Light down (%)", -100.0, 200.0, 30.0), p("brightness", "Brightness", 0.0, 300.0, 100.0), p("blend", "Screen into the picture (%)", 0.0, 100.0, 0.0), p("lens_type", "Lens (0 or 1)", 0.0, 1.0, 0.0), p("color_r", "Tint red", 0.0, 255.0, 255.0), p("color_g", "Tint green", 0.0, 255.0, 245.0), p("color_b", "Tint blue", 0.0, 255.0, 220.0), p("size", "Size", 5.0, 500.0, 60.0), p("ghosts", "Ghosts", 0.0, 8.0, 3.0)]),
    fx!("picture_lights", "Lights on the picture", "Light and generate", "Shine up to five lights on the picture, which has its own bumps from its brightness.", [p("l1_type", "Light 1 (0 off, 1 spot, 2 point, 3 distant)", 0.0, 3.0, 1.0), p("l1_color_r", "Light 1 red", 0.0, 255.0, 255.0), p("l1_color_g", "Light 1 green", 0.0, 255.0, 255.0), p("l1_color_b", "Light 1 blue", 0.0, 255.0, 255.0), p("l1_center_x", "Light 1 across (%)", -100.0, 200.0, 50.0), p("l1_center_y", "Light 1 down (%)", -100.0, 200.0, 50.0), p("l1_major", "Light 1 width (%)", 1.0, 300.0, 80.0), p("l1_minor", "Light 1 height (%)", 1.0, 300.0, 80.0), p("l1_angle", "Light 1 angle", -180.0, 180.0, 0.0), p("l1_intensity", "Light 1 strength (%)", 0.0, 400.0, 100.0), p("l1_focus", "Light 1 focus (%)", 0.0, 100.0, 50.0), p("l2_type", "Light 2 (0 off, 1 spot, 2 point, 3 distant)", 0.0, 3.0, 0.0), p("l2_color_r", "Light 2 red", 0.0, 255.0, 255.0), p("l2_color_g", "Light 2 green", 0.0, 255.0, 255.0), p("l2_color_b", "Light 2 blue", 0.0, 255.0, 255.0), p("l2_center_x", "Light 2 across (%)", -100.0, 200.0, 50.0), p("l2_center_y", "Light 2 down (%)", -100.0, 200.0, 50.0), p("l2_major", "Light 2 width (%)", 1.0, 300.0, 80.0), p("l2_minor", "Light 2 height (%)", 1.0, 300.0, 80.0), p("l2_angle", "Light 2 angle", -180.0, 180.0, 0.0), p("l2_intensity", "Light 2 strength (%)", 0.0, 400.0, 100.0), p("l2_focus", "Light 2 focus (%)", 0.0, 100.0, 50.0), p("l3_type", "Light 3 (0 off, 1 spot, 2 point, 3 distant)", 0.0, 3.0, 0.0), p("l3_color_r", "Light 3 red", 0.0, 255.0, 255.0), p("l3_color_g", "Light 3 green", 0.0, 255.0, 255.0), p("l3_color_b", "Light 3 blue", 0.0, 255.0, 255.0), p("l3_center_x", "Light 3 across (%)", -100.0, 200.0, 50.0), p("l3_center_y", "Light 3 down (%)", -100.0, 200.0, 50.0), p("l3_major", "Light 3 width (%)", 1.0, 300.0, 80.0), p("l3_minor", "Light 3 height (%)", 1.0, 300.0, 80.0), p("l3_angle", "Light 3 angle", -180.0, 180.0, 0.0), p("l3_intensity", "Light 3 strength (%)", 0.0, 400.0, 100.0), p("l3_focus", "Light 3 focus (%)", 0.0, 100.0, 50.0), p("l4_type", "Light 4 (0 off, 1 spot, 2 point, 3 distant)", 0.0, 3.0, 0.0), p("l4_color_r", "Light 4 red", 0.0, 255.0, 255.0), p("l4_color_g", "Light 4 green", 0.0, 255.0, 255.0), p("l4_color_b", "Light 4 blue", 0.0, 255.0, 255.0), p("l4_center_x", "Light 4 across (%)", -100.0, 200.0, 50.0), p("l4_center_y", "Light 4 down (%)", -100.0, 200.0, 50.0), p("l4_major", "Light 4 width (%)", 1.0, 300.0, 80.0), p("l4_minor", "Light 4 height (%)", 1.0, 300.0, 80.0), p("l4_angle", "Light 4 angle", -180.0, 180.0, 0.0), p("l4_intensity", "Light 4 strength (%)", 0.0, 400.0, 100.0), p("l4_focus", "Light 4 focus (%)", 0.0, 100.0, 50.0), p("l5_type", "Light 5 (0 off, 1 spot, 2 point, 3 distant)", 0.0, 3.0, 0.0), p("l5_color_r", "Light 5 red", 0.0, 255.0, 255.0), p("l5_color_g", "Light 5 green", 0.0, 255.0, 255.0), p("l5_color_b", "Light 5 blue", 0.0, 255.0, 255.0), p("l5_center_x", "Light 5 across (%)", -100.0, 200.0, 50.0), p("l5_center_y", "Light 5 down (%)", -100.0, 200.0, 50.0), p("l5_major", "Light 5 width (%)", 1.0, 300.0, 80.0), p("l5_minor", "Light 5 height (%)", 1.0, 300.0, 80.0), p("l5_angle", "Light 5 angle", -180.0, 180.0, 0.0), p("l5_intensity", "Light 5 strength (%)", 0.0, 400.0, 100.0), p("l5_focus", "Light 5 focus (%)", 0.0, 100.0, 50.0), p("ambient_color_r", "Room light red", 0.0, 255.0, 255.0), p("ambient_color_g", "Room light green", 0.0, 255.0, 255.0), p("ambient_color_b", "Room light blue", 0.0, 255.0, 255.0), p("ambient", "Room light strength (%)", 0.0, 200.0, 25.0), p("gloss", "Shine (%)", 0.0, 100.0, 30.0), p("exposure", "Exposure (%)", -100.0, 300.0, 0.0), p("bump_height", "Bumpiness (%)", 0.0, 200.0, 40.0)]),
    // Drawn things, words, wipes and 360 pictures
    fx!("circle", "Circle", "Draw and generate", "Draw a soft circle over the picture.", [p("center_x", "Centre across (%)", -100.0, 200.0, 50.0), p("center_y", "Centre down (%)", -100.0, 200.0, 50.0), p("radius", "Radius", 1.0, 2000.0, 200.0), p("feather", "Soft edge", 0.0, 500.0, 4.0), p("color_r", "Circle red", 0.0, 255.0, 255.0), p("color_g", "Circle green", 0.0, 255.0, 255.0), p("color_b", "Circle blue", 0.0, 255.0, 255.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("mode", "How it lands (0 over, 1 add, 2 multiply, 3 screen)", 0.0, 3.0, 0.0), p("invert", "Fill outside instead", 0.0, 1.0, 0.0)]),
    fx!("grid", "Grid", "Draw and generate", "Draw a grid of lines over the picture.", [p("size", "Square size", 4.0, 1000.0, 100.0), p("border", "Line width", 1.0, 100.0, 3.0), p("color_r", "Lines red", 0.0, 255.0, 255.0), p("color_g", "Lines green", 0.0, 255.0, 255.0), p("color_b", "Lines blue", 0.0, 255.0, 255.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("mode", "How it lands (0 over, 1 add, 2 multiply, 3 screen)", 0.0, 3.0, 0.0)]),
    fx!("checkerboard", "Checkerboard", "Draw and generate", "Cover the picture with alternating squares.", [p("anchor_x", "Start across (%)", -100.0, 200.0, 0.0), p("anchor_y", "Start down (%)", -100.0, 200.0, 0.0), p("width", "Square width", 4.0, 1000.0, 100.0), p("height", "Square height", 4.0, 1000.0, 100.0), p("feather", "Soft edges", 0.0, 200.0, 0.0), p("color_r", "Squares red", 0.0, 255.0, 255.0), p("color_g", "Squares green", 0.0, 255.0, 255.0), p("color_b", "Squares blue", 0.0, 255.0, 255.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("mode", "How it lands (0 over, 1 add, 2 multiply, 3 screen)", 0.0, 3.0, 0.0)]),
    fx!("ellipse", "Ellipse", "Draw and generate", "Draw an ellipse, filled or as a ring. It can sit on a clear background.", [p("center_x", "Centre across (%)", -100.0, 200.0, 50.0), p("center_y", "Centre down (%)", -100.0, 200.0, 50.0), p("width", "Width", 1.0, 3000.0, 600.0), p("height", "Height", 1.0, 3000.0, 400.0), p("thickness", "Ring thickness (0 for filled)", 0.0, 500.0, 0.0), p("softness", "Soft edge", 0.0, 500.0, 4.0), p("inside_r", "Ellipse red", 0.0, 255.0, 255.0), p("inside_g", "Ellipse green", 0.0, 255.0, 255.0), p("inside_b", "Ellipse blue", 0.0, 255.0, 255.0), p("outside_r", "Outside red", 0.0, 255.0, 0.0), p("outside_g", "Outside green", 0.0, 255.0, 0.0), p("outside_b", "Outside blue", 0.0, 255.0, 0.0), p("composite", "Start from a clear picture", 0.0, 1.0, 0.0)]),
    fx!("cell_pattern", "Cell pattern", "Draw and generate", "A pattern of cells that move slowly: bubbles, crystals, plates, pillows or a net.", [p("pattern", "Kind (0 bubbles, 1 crystals, 2 plates, 3 pillows, 4 net)", 0.0, 4.0, 0.0), p("size", "Cell size", 8.0, 800.0, 80.0), p("seed", "Pattern", 0.0, 1000.0, 1.0), p("evolution", "Change over time", 0.0, 10.0, 1.0), p("offset_x", "Shift across", -2000.0, 2000.0, 0.0), p("offset_y", "Shift down", -2000.0, 2000.0, 0.0), p("disperse", "How scattered", 0.0, 100.0, 100.0), p("contrast", "Contrast", 0.0, 100.0, 30.0), p("invert", "Invert", 0.0, 1.0, 0.0), p("opacity", "Opacity", 0.0, 100.0, 100.0)]),
    fx!("lightning", "Lightning", "Draw and generate", "A crackling bolt between two points. It jumps to a new shape as time passes.", [p("start_x", "Start across (%)", -100.0, 200.0, 20.0), p("start_y", "Start down (%)", -100.0, 200.0, 10.0), p("end_x", "End across (%)", -100.0, 200.0, 80.0), p("end_y", "End down (%)", -100.0, 200.0, 90.0), p("segments", "Detail", 2.0, 64.0, 16.0), p("amplitude", "How jagged", 0.0, 100.0, 40.0), p("width", "Width", 1.0, 100.0, 6.0), p("speed", "Changes per second", 0.0, 30.0, 6.0), p("seed", "Pattern", 0.0, 1000.0, 1.0), p("branching", "Forks", 0.0, 100.0, 30.0), p("core_r", "Core red", 0.0, 255.0, 255.0), p("core_g", "Core green", 0.0, 255.0, 255.0), p("core_b", "Core blue", 0.0, 255.0, 255.0), p("inside_r", "Inner glow red", 0.0, 255.0, 160.0), p("inside_g", "Inner glow green", 0.0, 255.0, 200.0), p("inside_b", "Inner glow blue", 0.0, 255.0, 255.0), p("outside_r", "Outer glow red", 0.0, 255.0, 60.0), p("outside_g", "Outer glow green", 0.0, 255.0, 90.0), p("outside_b", "Outer glow blue", 0.0, 255.0, 255.0), p("mode", "Inner glow (0 add, 1 over)", 0.0, 1.0, 0.0)]),
    fx!("shape", "Shape", "Draw and generate", "Draw a rectangle, ellipse, polygon or star with a fill, an outline and a shadow.", [p("shape", "Shape (0 rectangle, 1 ellipse, 2 polygon, 3 star)", 0.0, 3.0, 0.0), p("size_x", "Width (%)", 1.0, 200.0, 40.0), p("size_y", "Height (%)", 1.0, 200.0, 40.0), p("position_x", "Place across (%)", -100.0, 200.0, 50.0), p("position_y", "Place down (%)", -100.0, 200.0, 50.0), p("rotation", "Turn", -360.0, 360.0, 0.0), p("sides", "Polygon sides", 3.0, 24.0, 5.0), p("points", "Star points", 3.0, 24.0, 5.0), p("corner_radius", "Round the corners", 0.0, 500.0, 0.0), p("fill", "Fill", 0.0, 1.0, 1.0), p("fill_color_r", "Fill red", 0.0, 255.0, 255.0), p("fill_color_g", "Fill green", 0.0, 255.0, 200.0), p("fill_color_b", "Fill blue", 0.0, 255.0, 40.0), p("stroke", "Outline", 0.0, 1.0, 0.0), p("stroke_color_r", "Outline red", 0.0, 255.0, 255.0), p("stroke_color_g", "Outline green", 0.0, 255.0, 255.0), p("stroke_color_b", "Outline blue", 0.0, 255.0, 255.0), p("stroke_width", "Outline width", 1.0, 100.0, 6.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("shadow", "Shadow", 0.0, 1.0, 0.0), p("shadow_angle", "Shadow direction", -180.0, 180.0, 135.0), p("shadow_distance", "Shadow distance", 0.0, 300.0, 20.0), p("shadow_blur", "Shadow softness", 0.0, 300.0, 15.0), p("shadow_color_r", "Shadow red", 0.0, 255.0, 0.0), p("shadow_color_g", "Shadow green", 0.0, 255.0, 0.0), p("shadow_color_b", "Shadow blue", 0.0, 255.0, 0.0), p("shadow_opacity", "Shadow opacity", 0.0, 100.0, 60.0)]),
    fx!("paint_bucket", "Paint bucket", "Draw and generate", "Fill a patch of similar colour with a new colour.", [p("point_x", "Start across (%)", 0.0, 100.0, 50.0), p("point_y", "Start down (%)", 0.0, 100.0, 50.0), p("tolerance", "How alike", 0.0, 255.0, 30.0), p("color_r", "Paint red", 0.0, 255.0, 255.0), p("color_g", "Paint green", 0.0, 255.0, 0.0), p("color_b", "Paint blue", 0.0, 255.0, 0.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("mode", "How it lands (0 over, 1 add, 2 multiply, 3 screen)", 0.0, 3.0, 0.0), p("invert", "Paint everything else", 0.0, 1.0, 0.0)]),
    fx!("write_on", "Write-on", "Draw and generate", "Paint a curved brush stroke along a path, growing as the clip plays (set Stroke length over time).", [p("x1", "Start across (%)", -100.0, 200.0, 10.0), p("y1", "Start down (%)", -100.0, 200.0, 50.0), p("x2", "Bend 1 across (%)", -100.0, 200.0, 30.0), p("y2", "Bend 1 down (%)", -100.0, 200.0, 10.0), p("x3", "Bend 2 across (%)", -100.0, 200.0, 70.0), p("y3", "Bend 2 down (%)", -100.0, 200.0, 90.0), p("x4", "End across (%)", -100.0, 200.0, 90.0), p("y4", "End down (%)", -100.0, 200.0, 50.0), p("size", "Brush size", 1.0, 300.0, 20.0), p("hardness", "Hardness", 0.0, 100.0, 60.0), p("stroke_length", "How much is painted (%)", 0.0, 100.0, 100.0), p("color_r", "Brush red", 0.0, 255.0, 255.0), p("color_g", "Brush green", 0.0, 255.0, 255.0), p("color_b", "Brush blue", 0.0, 255.0, 255.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("style", "Style (0 on picture, 1 brush alone, 2 reveal picture)", 0.0, 2.0, 0.0)]),
    fx!("timecode", "Timecode", "Text and timecode", "Show the timecode of the picture on it.", [p("position_x", "Place across (%)", 0.0, 100.0, 50.0), p("position_y", "Place down (%)", 0.0, 100.0, 90.0), p("size", "Size (% of height)", 1.0, 50.0, 6.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("alignment", "Align (0 left, 1 middle, 2 right)", 0.0, 2.0, 1.0)]),
    fx!("clip_name", "Clip name", "Text and timecode", "Show the name of the clip on the picture.", [p("position_x", "Place across (%)", 0.0, 100.0, 50.0), p("position_y", "Place down (%)", 0.0, 100.0, 90.0), p("size", "Size (% of height)", 1.0, 50.0, 6.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("alignment", "Align (0 left, 1 middle, 2 right)", 0.0, 2.0, 1.0)]),
    fx!("plain_text", "Text", "Text and timecode", "Put your own words on the picture.", [p("position_x", "Place across (%)", 0.0, 100.0, 50.0), p("position_y", "Place down (%)", 0.0, 100.0, 90.0), p("size", "Size (% of height)", 1.0, 50.0, 6.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("alignment", "Align (0 left, 1 middle, 2 right)", 0.0, 2.0, 1.0), p("color_r", "Text red", 0.0, 255.0, 255.0), p("color_g", "Text green", 0.0, 255.0, 255.0), p("color_b", "Text blue", 0.0, 255.0, 255.0), p("bg_opacity", "Dark box behind (%)", 0.0, 100.0, 0.0)]),
    fx!("metadata_burn_in", "Burn-in", "Text and timecode", "Show a label and a reading (timecode, clip name, file name, time on the timeline or frame number) on the picture.", [p("position_x", "Place across (%)", 0.0, 100.0, 50.0), p("position_y", "Place down (%)", 0.0, 100.0, 90.0), p("size", "Size (% of height)", 1.0, 50.0, 6.0), p("opacity", "Opacity", 0.0, 100.0, 100.0), p("alignment", "Align (0 left, 1 middle, 2 right)", 0.0, 2.0, 1.0), p("color_r", "Text red", 0.0, 255.0, 255.0), p("color_g", "Text green", 0.0, 255.0, 255.0), p("color_b", "Text blue", 0.0, 255.0, 255.0), p("source", "Shows (0 timecode, 1 clip name, 2 file name, 3 timeline time, 4 frame in clip)", 0.0, 4.0, 0.0), p("time_format", "Time as (0 timecode, 1 seconds, 2 frames)", 0.0, 2.0, 0.0)]),
    fx!("block_dissolve", "Block dissolve", "Wipe", "The picture disappears in random blocks as the completion grows.", [p("completion", "Completion (%)", 0.0, 100.0, 50.0), p("block_w", "Block width", 2.0, 500.0, 40.0), p("block_h", "Block height", 2.0, 500.0, 40.0), p("soft", "Soft edges", 0.0, 100.0, 0.0)]),
    fx!("linear_wipe_effect", "Linear wipe", "Wipe", "The picture is wiped away along a line.", [p("completion", "Completion (%)", 0.0, 100.0, 50.0), p("angle", "Direction", -360.0, 360.0, 90.0), p("feather", "Soft edge (%)", 0.0, 100.0, 0.0)]),
    fx!("gradient_wipe_effect", "Gradient wipe", "Wipe", "The picture is wiped away by its own brightness, left to right, or from the middle.", [p("completion", "Completion (%)", 0.0, 100.0, 50.0), p("softness", "Softness", 0.0, 100.0, 20.0), p("source", "By (0 own brightness, 1 across, 2 from the middle)", 0.0, 2.0, 0.0), p("invert", "Reverse", 0.0, 1.0, 0.0)]),
    fx!("sphere_turn", "Turn a 360 picture", "360 pictures", "Turn the whole 360-degree picture about you: look left or right, up or down, or tip it.", [p("pan", "Look left/right", -360.0, 360.0, 0.0), p("tilt", "Look up/down", -180.0, 180.0, 0.0), p("roll", "Tip", -180.0, 180.0, 0.0)]),
    fx!("flat_to_sphere", "Flat to 360", "360 pictures", "Place a flat picture on a 360-degree picture, in front of you.", [p("pan", "Look left/right", -360.0, 360.0, 0.0), p("tilt", "Look up/down", -180.0, 180.0, 0.0), p("roll", "Tip", -180.0, 180.0, 0.0), p("scale", "Size (%)", 5.0, 300.0, 60.0), p("feather", "Soft edge (%)", 0.0, 100.0, 0.0)]),
    fx!("sphere_to_flat", "360 to flat view", "360 pictures", "Look at a 360-degree picture through a flat window.", [p("pan", "Look left/right", -360.0, 360.0, 0.0), p("tilt", "Look up/down", -180.0, 180.0, 0.0), p("roll", "Tip", -180.0, 180.0, 0.0), p("fov", "Field of view", 10.0, 170.0, 90.0), p("stretch", "Stretch across (%)", 10.0, 300.0, 100.0)]),
    fx!("sphere_blur", "360 blur", "360 pictures", "Blur a 360-degree picture evenly over the sphere (more at the poles).", [p("frame_layout", "Frame holds (0 one picture, 1 left eye over right, 2 side by side)", 0.0, 2.0, 0.0), p("blurriness", "Blur", 0.0, 200.0, 20.0)]),
    fx!("sphere_sharpen", "360 sharpen", "360 pictures", "Sharpen a 360-degree picture.", [p("frame_layout", "Frame holds (0 one picture, 1 left eye over right, 2 side by side)", 0.0, 2.0, 0.0), p("amount", "Amount", 0.0, 200.0, 50.0)]),
    fx!("sphere_glow", "360 glow", "360 pictures", "Make bright parts of a 360-degree picture glow.", [p("frame_layout", "Frame holds (0 one picture, 1 left eye over right, 2 side by side)", 0.0, 2.0, 0.0), p("threshold", "What counts as bright", 0.0, 255.0, 180.0), p("radius", "Spread", 0.0, 300.0, 40.0), p("brightness", "Strength (%)", 0.0, 400.0, 100.0), p("saturation", "Colour (%)", 0.0, 300.0, 100.0), p("use_tint", "Tint the glow", 0.0, 1.0, 0.0), p("tint_r", "Tint red", 0.0, 255.0, 255.0), p("tint_g", "Tint green", 0.0, 255.0, 200.0), p("tint_b", "Tint blue", 0.0, 255.0, 120.0)]),
    fx!("sphere_fringes", "360 colour fringes", "360 pictures", "Split the colours apart round a point on a 360-degree picture.", [p("frame_layout", "Frame holds (0 one picture, 1 left eye over right, 2 side by side)", 0.0, 2.0, 0.0), p("red", "Red", -100.0, 100.0, 20.0), p("green", "Green", -100.0, 100.0, 0.0), p("blue", "Blue", -100.0, 100.0, -20.0), p("center_x", "Centre across (%)", 0.0, 100.0, 50.0), p("center_y", "Centre down (%)", 0.0, 100.0, 50.0), p("falloff", "Stronger away from the centre", 0.0, 100.0, 50.0), p("inverse", "Stronger near the centre", 0.0, 1.0, 0.0)]),
    fx!("sphere_colour_wash", "360 colour wash", "360 pictures", "Wash three colours over a 360-degree picture from three points on the sphere.", [p("frame_layout", "Frame holds (0 one picture, 1 left eye over right, 2 side by side)", 0.0, 2.0, 0.0), p("p1_lon", "Point 1 longitude", -180.0, 180.0, -90.0), p("p1_lat", "Point 1 latitude", -90.0, 90.0, 20.0), p("c1_r", "Colour 1 red", 0.0, 255.0, 255.0), p("c1_g", "Colour 1 green", 0.0, 255.0, 60.0), p("c1_b", "Colour 1 blue", 0.0, 255.0, 60.0), p("p2_lon", "Point 2 longitude", -180.0, 180.0, 0.0), p("p2_lat", "Point 2 latitude", -90.0, 90.0, -30.0), p("c2_r", "Colour 2 red", 0.0, 255.0, 60.0), p("c2_g", "Colour 2 green", 0.0, 255.0, 255.0), p("c2_b", "Colour 2 blue", 0.0, 255.0, 120.0), p("p3_lon", "Point 3 longitude", -180.0, 180.0, 90.0), p("p3_lat", "Point 3 latitude", -90.0, 90.0, 20.0), p("c3_r", "Colour 3 red", 0.0, 255.0, 60.0), p("c3_g", "Colour 3 green", 0.0, 255.0, 100.0), p("c3_b", "Colour 3 blue", 0.0, 255.0, 255.0), p("blend", "How smoothly they blend", 0.0, 100.0, 70.0), p("opacity", "Opacity", 0.0, 100.0, 50.0), p("mode", "How it lands (0 over, 1 add, 2 multiply, 3 screen)", 0.0, 3.0, 0.0)]),
    fx!("vr_denoise", "360 de-noise", "360 pictures", "Smooth the noise out of a 360-degree picture.", [p("frame_layout", "Frame holds (0 one picture, 1 left eye over right, 2 side by side)", 0.0, 2.0, 0.0), p("amount", "Amount", 0.0, 100.0, 40.0), p("show_noise", "Show the noise taken out", 0.0, 1.0, 0.0)]),
    fx!("sphere_glitch", "360 glitch", "360 pictures", "Digital tearing and colour splits on a 360-degree picture.", [p("frame_layout", "Frame holds (0 one picture, 1 left eye over right, 2 side by side)", 0.0, 2.0, 0.0), p("amplitude", "How much", 0.0, 100.0, 40.0), p("distortion", "Wobble", 0.0, 100.0, 20.0), p("rate", "Changes per second", 0.1, 30.0, 6.0), p("seed", "Pattern", 0.0, 1000.0, 1.0), p("color", "Colour split", 0.0, 100.0, 30.0), p("scanlines", "Scan lines", 0.0, 100.0, 0.0)]),
    fx!("sphere_fractal_noise", "360 fractal noise", "360 pictures", "Cloudy noise that wraps all the way round a 360-degree picture.", [p("frame_layout", "Frame holds (0 one picture, 1 left eye over right, 2 side by side)", 0.0, 2.0, 0.0), p("fractal_type", "Kind (0 clouds, 1 billows, 2 ridges)", 0.0, 2.0, 0.0), p("scale", "Size (%)", 5.0, 400.0, 100.0), p("complexity", "Detail", 1.0, 6.0, 4.0), p("evolution", "Change over time", 0.0, 10.0, 1.0), p("contrast", "Contrast", 0.0, 100.0, 40.0), p("brightness", "Brightness", -100.0, 100.0, 0.0), p("invert", "Invert", 0.0, 1.0, 0.0), p("opacity", "Opacity", 0.0, 100.0, 50.0), p("mode", "How it lands (0 over, 1 add, 2 multiply, 3 overlay)", 0.0, 3.0, 0.0)]),
    // Watching and time
    fx!("time_remap", "Change speed over time", "Time", "Speed the picture up, slow it down or run it backwards, with the speed changing over the clip (set a key on Speed). The sound keeps its own speed.", [
        p("speed", "Speed (%, negative runs backwards)", -1000.0, 1000.0, 100.0)]),
    fx!("echo", "Echo", "Time", "Copies of earlier pictures trail behind the picture. Combine: 0 add, 1 screen, 2 lightest, 3 darkest, 4 behind, 5 in front, 6 blend.", [
        p("echo_time", "Time between echoes (s)", 0.01, 2.0, 0.1), p("echoes", "Echoes", 1.0, 32.0, 4.0), p("start", "First echo strength (%)", 0.0, 100.0, 100.0),
        p("decay", "Each echo is this much of the one before (%)", 0.0, 100.0, 60.0), p("combine", "Combine (0 to 6)", 0.0, 6.0, 0.0)]),
    fx!("track_cutout", "Cut out with another track", "Keying", "Use what is on another picture track as a stencil for this clip: where the other track is solid (or bright), this clip shows.", [
        p("matte_track", "Picture track to use (1 is the lowest)", 1.0, 16.0, 1.0), p("use", "Stencil from (0 see-through, 1 brightness)", 0.0, 1.0, 0.0), p("reverse", "Swap shown and hidden", 0.0, 1.0, 0.0)]),
    fx!("steady_shot", "Steady the shot", "Transform", "Smooth out shaky camera movement. Press Analyse once for the clip first; Lara watches the footage and follows its movement.", [
        p("smoothness", "Smoothness", 0.0, 100.0, 50.0), p("strength", "How much to correct (%)", 0.0, 100.0, 100.0), p("crop", "Zoom in to hide the edges (%)", 0.0, 40.0, 8.0)]),
    fx!("follow_action", "Follow the action", "Transform", "Crop to another shape (such as upright video) and keep the busiest part of the picture in it. Press Analyse once for the clip first.", [
        p("aspect_w", "New shape: across", 1.0, 32.0, 9.0), p("aspect_h", "New shape: down", 1.0, 32.0, 16.0), p("tracking", "Smoothness of following", 0.0, 100.0, 50.0), p("zoom", "Zoom in (%)", 100.0, 400.0, 100.0)]),
    // Time
    fx!("choppy_motion", "Choppy motion", "Time", "Show fewer pictures each second for a stop-motion feel.", [p("fps", "Pictures per second", 1.0, 60.0, 8.0)]),
    // Style effects and filters of the kind short-form editors offer (rendered in lara-render effects4.rs).
    fx!("glitch_fx", "Glitch", "Style: glitch and retro", "Digital tearing: bands slide sideways, colours split and blocks jump, in bursts.", [p("amount", "How much", 0.0, 100.0, 60.0), p("rate", "Changes per second", 0.5, 30.0, 8.0), p("blocks", "Blocks", 0.0, 100.0, 50.0), p("split", "Colour split", 0.0, 100.0, 40.0), p("seed", "Pattern", 0.0, 1000.0, 1.0)]),
    fx!("vhs", "VHS tape", "Style: glitch and retro", "Old video tape: colours bleed sideways, scan lines, tape noise, a wobble and a tracking band.", [p("bleed", "Colour bleed", 0.0, 100.0, 60.0), p("lines", "Scan lines", 0.0, 100.0, 50.0), p("noise", "Tape noise", 0.0, 100.0, 40.0), p("wobble", "Wobble", 0.0, 100.0, 30.0), p("saturation", "Colour strength (%)", 0.0, 200.0, 125.0)]),
    fx!("film_grain", "Film grain", "Style: glitch and retro", "Moving grain like film stock, strongest in the middle tones.", [p("amount", "Amount", 0.0, 100.0, 35.0), p("size", "Grain size", 0.5, 8.0, 1.5), p("color", "Coloured grain (%)", 0.0, 100.0, 0.0)]),
    fx!("scanlines", "Scan lines", "Style: glitch and retro", "The lines and curve of an old screen.", [p("amount", "Amount", 0.0, 100.0, 40.0), p("spacing", "Line spacing", 2.0, 40.0, 4.0), p("curvature", "Screen curve", 0.0, 100.0, 0.0), p("flicker", "Flicker", 0.0, 100.0, 10.0)]),
    fx!("tv_static", "TV static", "Style: glitch and retro", "Snow on the screen, with a rolling bar.", [p("amount", "Amount", 0.0, 100.0, 20.0), p("color", "Coloured snow (0 no, 1 yes)", 0.0, 1.0, 0.0), p("roll", "Rolling bar", 0.0, 100.0, 30.0)]),
    fx!("old_film", "Old film", "Style: glitch and retro", "Sepia, scratches, dust, flicker, a shaky gate and dark corners.", [p("amount", "Sepia", 0.0, 100.0, 80.0), p("scratches", "Scratches", 0.0, 100.0, 50.0), p("dust", "Dust", 0.0, 100.0, 50.0), p("flicker", "Flicker", 0.0, 100.0, 40.0), p("vignette", "Dark corners", 0.0, 100.0, 50.0), p("jitter", "Gate weave", 0.0, 100.0, 30.0)]),
    fx!("rgb_shake", "RGB shake", "Style: glitch and retro", "The red and blue parts of the picture jump around.", [p("amount", "Distance", 0.0, 80.0, 12.0), p("speed", "Changes per second", 0.5, 30.0, 12.0)]),
    fx!("halftone", "Halftone dots", "Style: glitch and retro", "The picture as printed dots, like a comic or newspaper.", [p("size", "Dot size", 3.0, 80.0, 14.0), p("angle", "Angle", -90.0, 90.0, 45.0), p("color", "In colour (0 no, 1 yes)", 0.0, 1.0, 0.0), p("amount", "Amount", 0.0, 100.0, 100.0)]),
    fx!("duotone", "Duotone", "Style: glitch and retro", "Two colours only: one for the dark parts, one for the light.", [p("shadow_r", "Dark colour red", 0.0, 255.0, 40.0), p("shadow_g", "Dark colour green", 0.0, 255.0, 20.0), p("shadow_b", "Dark colour blue", 0.0, 255.0, 90.0), p("highlight_r", "Light colour red", 0.0, 255.0, 255.0), p("highlight_g", "Light colour green", 0.0, 255.0, 190.0), p("highlight_b", "Light colour blue", 0.0, 255.0, 80.0), p("amount", "Amount", 0.0, 100.0, 100.0)]),
    fx!("cartoon", "Cartoon", "Style: glitch and retro", "Flat colours with ink outlines.", [p("levels", "Colour steps", 2.0, 16.0, 6.0), p("edges", "Outlines", 0.0, 100.0, 70.0), p("smooth", "Smoothing", 0.0, 20.0, 3.0)]),
    fx!("thermal", "Heat camera", "Style: glitch and retro", "Colours like a heat camera: dark is cold blue, bright is hot yellow.", [p("amount", "Amount", 0.0, 100.0, 100.0)]),
    fx!("night_vision", "Night vision", "Style: glitch and retro", "Green, noisy and bright, with a round edge.", [p("amount", "Amount", 0.0, 100.0, 100.0), p("noise", "Noise", 0.0, 100.0, 40.0)]),
    fx!("xray", "X-ray", "Style: glitch and retro", "Turned inside out and tinted, with a flicker.", [p("amount", "Amount", 0.0, 100.0, 100.0), p("color_r", "Tint red", 0.0, 255.0, 60.0), p("color_g", "Tint green", 0.0, 255.0, 120.0), p("color_b", "Tint blue", 0.0, 255.0, 255.0), p("flicker", "Flicker", 0.0, 100.0, 40.0)]),
    fx!("film_burn", "Film burn", "Style: lens and light", "Orange and white burning light eating in from the edges of the film.", [p("amount", "Amount", 0.0, 100.0, 70.0), p("speed", "Speed", 0.0, 5.0, 1.0), p("seed", "Pattern", 0.0, 1000.0, 3.0)]),
    fx!("halation", "Halation", "Style: lens and light", "A warm red glow round bright things, as on film.", [p("amount", "Amount", 0.0, 100.0, 50.0), p("threshold", "From brightness (%)", 0.0, 100.0, 70.0), p("radius", "Spread", 1.0, 120.0, 24.0), p("color_r", "Glow red", 0.0, 255.0, 255.0), p("color_g", "Glow green", 0.0, 255.0, 70.0), p("color_b", "Glow blue", 0.0, 255.0, 30.0)]),
    fx!("dreamy", "Dreamy glow", "Style: lens and light", "A soft glow and lifted shadows, like a dream or a memory.", [p("amount", "Amount", 0.0, 100.0, 50.0), p("radius", "Softness", 1.0, 120.0, 30.0), p("lift", "Lifted shadows", 0.0, 100.0, 25.0)]),
    fx!("lens_fringe", "Lens fringe", "Style: lens and light", "Colour edges that grow towards the corners, like a cheap lens.", [p("amount", "Amount", 0.0, 100.0, 20.0)]),
    fx!("zoom_blur", "Zoom blur", "Style: lens and light", "Blur streaking out from a point, as if rushing forward.", [p("amount", "Amount", 0.0, 100.0, 30.0), p("center_x", "Centre across (%)", 0.0, 100.0, 50.0), p("center_y", "Centre down (%)", 0.0, 100.0, 50.0)]),
    fx!("shine", "Shine", "Style: lens and light", "A band of light sweeps across, again and again.", [p("every", "Every (s)", 0.2, 20.0, 1.5), p("angle", "Angle", -180.0, 180.0, 25.0), p("width", "Width (%)", 1.0, 60.0, 12.0), p("intensity", "Brightness", 0.0, 100.0, 60.0)]),
    fx!("letterbox", "Cinema bars", "Style: lens and light", "Black bars for a wide cinema shape.", [p("ratio", "Shape (width over height)", 0.3, 4.0, 2.39), p("color_r", "Bar colour red", 0.0, 255.0, 0.0), p("color_g", "Bar colour green", 0.0, 255.0, 0.0), p("color_b", "Bar colour blue", 0.0, 255.0, 0.0), p("opacity", "Opacity", 0.0, 100.0, 100.0)]),
    fx!("speed_lines", "Speed lines", "Style: lens and light", "Comic-style lines rushing in from the edges.", [p("amount", "Amount", 0.0, 100.0, 70.0), p("lines", "Lines", 8.0, 400.0, 90.0), p("inner", "Clear middle (%)", 0.0, 90.0, 45.0), p("speed", "Changes per second", 0.5, 30.0, 12.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 255.0), p("color_b", "Colour blue", 0.0, 255.0, 255.0)]),
    fx!("prism", "Prism", "Style: lens and light", "Coloured copies of the picture spread around it, slowly turning.", [p("copies", "Copies", 2.0, 6.0, 3.0), p("spread", "Spread", 0.0, 200.0, 24.0), p("spin", "Turning", 0.0, 10.0, 1.0), p("amount", "Amount", 0.0, 100.0, 60.0)]),
    fx!("viewfinder", "Camcorder viewfinder", "Style: lens and light", "Corner marks, a centre cross and a blinking red recording dot.", [p("opacity", "Opacity", 0.0, 100.0, 90.0)]),
    fx!("beat_zoom", "Beat zoom", "Style: beat and motion", "The picture punches in on every beat.", [p("amount", "Zoom (%)", 0.0, 60.0, 8.0), p("bpm", "Beats per minute", 20.0, 300.0, 120.0), p("offset", "First beat at (s)", 0.0, 10.0, 0.0), p("decay", "How quickly it dies away", 0.0, 100.0, 60.0)]),
    fx!("beat_shake", "Beat shake", "Style: beat and motion", "The picture shakes on every beat.", [p("amount", "Distance", 0.0, 120.0, 20.0), p("bpm", "Beats per minute", 20.0, 300.0, 120.0), p("offset", "First beat at (s)", 0.0, 10.0, 0.0), p("decay", "How quickly it dies away", 0.0, 100.0, 60.0)]),
    fx!("beat_flash", "Beat flash", "Style: beat and motion", "A flash of colour on every beat.", [p("amount", "Strength", 0.0, 100.0, 50.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 255.0), p("color_b", "Colour blue", 0.0, 255.0, 255.0), p("bpm", "Beats per minute", 20.0, 300.0, 120.0), p("offset", "First beat at (s)", 0.0, 10.0, 0.0), p("decay", "How quickly it dies away", 0.0, 100.0, 60.0)]),
    fx!("impact", "Impact", "Style: beat and motion", "One hit at a moment: a punch-in, a shake and a white flash that die away.", [p("at", "At (s into the clip)", 0.0, 600.0, 0.0), p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("slow_zoom", "Slow zoom", "Style: beat and motion", "A slow push in (or out) over the clip.", [p("speed", "Zoom per second (%)", 0.0, 30.0, 3.0), p("direction", "Direction (1 in, -1 out)", -1.0, 1.0, 1.0), p("center_x", "Towards across (%)", 0.0, 100.0, 50.0), p("center_y", "Towards down (%)", 0.0, 100.0, 50.0)]),
    fx!("snow", "Snow", "Party and particles", "Snow falling and drifting over the picture.", [p("count", "How many", 1.0, 2000.0, 250.0), p("size", "Size", 1.0, 200.0, 14.0), p("speed", "Speed", 0.0, 10.0, 1.0), p("opacity", "Opacity", 0.0, 100.0, 90.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 255.0), p("color_b", "Colour blue", 0.0, 255.0, 255.0), p("wind", "Wind", -100.0, 100.0, 10.0), p("seed", "Pattern", 0.0, 1000.0, 1.0)]),
    fx!("rain", "Rain", "Party and particles", "Rain streaks falling over the picture.", [p("count", "How many", 1.0, 2000.0, 350.0), p("size", "Size", 1.0, 200.0, 10.0), p("speed", "Speed", 0.0, 10.0, 1.0), p("opacity", "Opacity", 0.0, 100.0, 90.0), p("color_r", "Colour red", 0.0, 255.0, 200.0), p("color_g", "Colour green", 0.0, 255.0, 215.0), p("color_b", "Colour blue", 0.0, 255.0, 235.0), p("wind", "Wind", -100.0, 100.0, 0.0), p("seed", "Pattern", 0.0, 1000.0, 1.0)]),
    fx!("confetti", "Confetti", "Party and particles", "Coloured confetti tumbling down.", [p("count", "How many", 1.0, 2000.0, 160.0), p("size", "Size", 1.0, 200.0, 34.0), p("speed", "Speed", 0.0, 10.0, 1.0), p("opacity", "Opacity", 0.0, 100.0, 90.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 255.0), p("color_b", "Colour blue", 0.0, 255.0, 255.0), p("wind", "Wind", -100.0, 100.0, 0.0), p("seed", "Pattern", 0.0, 1000.0, 1.0)]),
    fx!("sparkles", "Sparkles", "Party and particles", "Twinkling star sparkles.", [p("count", "How many", 1.0, 2000.0, 40.0), p("size", "Size", 1.0, 200.0, 40.0), p("speed", "Speed", 0.0, 10.0, 1.0), p("opacity", "Opacity", 0.0, 100.0, 90.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 250.0), p("color_b", "Colour blue", 0.0, 255.0, 220.0), p("wind", "Wind", -100.0, 100.0, 0.0), p("seed", "Pattern", 0.0, 1000.0, 1.0)]),
    fx!("hearts", "Floating hearts", "Party and particles", "Hearts floating up.", [p("count", "How many", 1.0, 2000.0, 28.0), p("size", "Size", 1.0, 200.0, 46.0), p("speed", "Speed", 0.0, 10.0, 1.0), p("opacity", "Opacity", 0.0, 100.0, 90.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 80.0), p("color_b", "Colour blue", 0.0, 255.0, 130.0), p("wind", "Wind", -100.0, 100.0, 0.0), p("seed", "Pattern", 0.0, 1000.0, 1.0)]),
    fx!("bubbles", "Bubbles", "Party and particles", "Soap bubbles drifting up.", [p("count", "How many", 1.0, 2000.0, 30.0), p("size", "Size", 1.0, 200.0, 60.0), p("speed", "Speed", 0.0, 10.0, 1.0), p("opacity", "Opacity", 0.0, 100.0, 90.0), p("color_r", "Colour red", 0.0, 255.0, 220.0), p("color_g", "Colour green", 0.0, 255.0, 240.0), p("color_b", "Colour blue", 0.0, 255.0, 255.0), p("wind", "Wind", -100.0, 100.0, 0.0), p("seed", "Pattern", 0.0, 1000.0, 1.0)]),
    fx!("fireflies", "Fireflies", "Party and particles", "Glowing specks wandering in the dark.", [p("count", "How many", 1.0, 2000.0, 45.0), p("size", "Size", 1.0, 200.0, 14.0), p("speed", "Speed", 0.0, 10.0, 1.0), p("opacity", "Opacity", 0.0, 100.0, 90.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 230.0), p("color_b", "Colour blue", 0.0, 255.0, 120.0), p("wind", "Wind", -100.0, 100.0, 0.0), p("seed", "Pattern", 0.0, 1000.0, 1.0)]),
    fx!("embers", "Embers", "Party and particles", "Orange sparks rising, as from a fire.", [p("count", "How many", 1.0, 2000.0, 90.0), p("size", "Size", 1.0, 200.0, 9.0), p("speed", "Speed", 0.0, 10.0, 1.0), p("opacity", "Opacity", 0.0, 100.0, 90.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 140.0), p("color_b", "Colour blue", 0.0, 255.0, 40.0), p("wind", "Wind", -100.0, 100.0, 0.0), p("seed", "Pattern", 0.0, 1000.0, 1.0)]),
    fx!("dust", "Floating dust", "Party and particles", "Specks of dust floating in the light.", [p("count", "How many", 1.0, 2000.0, 160.0), p("size", "Size", 1.0, 200.0, 5.0), p("speed", "Speed", 0.0, 10.0, 1.0), p("opacity", "Opacity", 0.0, 100.0, 90.0), p("color_r", "Colour red", 0.0, 255.0, 255.0), p("color_g", "Colour green", 0.0, 255.0, 245.0), p("color_b", "Colour blue", 0.0, 255.0, 225.0), p("wind", "Wind", -100.0, 100.0, 5.0), p("seed", "Pattern", 0.0, 1000.0, 1.0)]),
    fx!("filter_teal_orange", "Teal and orange", "Filters", "Blockbuster look: warm skin, teal shadows.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_cyberpunk", "Cyberpunk", "Filters", "Magenta and blue neon, strong colour.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_vintage", "Vintage", "Filters", "Soft, faded, warm old photo.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_retro_70s", "Retro 70s", "Filters", "Warm, brown and faded, like a 1970s print.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_noir", "Noir", "Filters", "Hard black and white.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_moody", "Moody", "Filters", "Darker, cooler and quieter.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_golden_hour", "Golden hour", "Filters", "Warm sunset light.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_winter", "Winter", "Filters", "Cold and clear.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_pastel", "Pastel", "Filters", "Soft, light and gentle colours.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_vivid", "Vivid", "Filters", "Bright, strong colour.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_faded", "Faded", "Filters", "Washed-out blacks, softer colour.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_bleach_bypass", "Bleach bypass", "Filters", "Gritty, low colour, high contrast.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_sepia", "Sepia", "Filters", "Brown old-photo tone.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_cinematic", "Cinematic", "Filters", "Gentle film grade with cool shadows.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_lomo", "Lomo", "Filters", "Punchy colour with dark corners, like a toy camera.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_cross_process", "Cross process", "Filters", "Shifted colours of film developed the wrong way.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_vaporwave", "Vaporwave", "Filters", "Pink and purple, dreamy and retro.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_matte", "Matte", "Filters", "Flat, lifted blacks.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_rosy", "Rosy", "Filters", "A soft pink warmth.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_mint", "Mint", "Filters", "Fresh green-cyan tint.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_instant", "Instant photo", "Filters", "Warm highlights and cyan shadows of an instant print.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_night_city", "Night city", "Filters", "Deep blue shadows and warm lights.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_desert", "Desert", "Filters", "Hot, dusty orange.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_forest", "Forest", "Filters", "Rich greens.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_mono_contrast", "High-contrast mono", "Filters", "Punchy black and white.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_tropical", "Tropical", "Filters", "Bright turquoise and warm sun.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_autumn", "Autumn", "Filters", "Warm reds and oranges.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_food", "Food", "Filters", "Warm and saturated, to make food look good.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
    fx!("filter_soft_portrait", "Soft portrait", "Filters", "Gentle, flattering skin tones.", [p("amount", "Strength", 0.0, 100.0, 100.0)]),
];

pub fn find(kind: &str) -> Option<&'static EffectDef> {
    EFFECTS.iter().find(|e| e.kind == kind)
}

pub fn catalog() -> Value {
    Value::Array(
        EFFECTS
            .iter()
            .map(|e| {
                json!({
                    "kind": e.kind, "title": e.title, "group": e.group, "help": e.help, "audio": false,
                    "params": e.params.iter().map(|p| json!({"name": p.name, "title": p.title, "min": p.min, "max": p.max, "default": p.default})).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

// ---- change-overs between clips ------------------------------------------------------------

const ANGLE: EParam = p("angle", "Direction", -180.0, 180.0, 0.0);
const SOFT: EParam = p("softness", "Soft edge", 0.0, 100.0, 5.0);
const CX: EParam = p("center_x", "Centre across", 0.0, 100.0, 50.0);
const CY: EParam = p("center_y", "Centre down", 0.0, 100.0, 50.0);

pub static TRANSITIONS: &[EffectDef] = &[
    // Dissolve
    fx!("cross_dissolve", "Cross dissolve", "Dissolve", "Fade from one clip to the next.", []),
    fx!("bright_dissolve", "Bright dissolve", "Dissolve", "Dissolve with a brightening in the middle.", []),
    fx!("film_dissolve", "Film dissolve", "Dissolve", "A dissolve that mixes light the way film does.", []),
    fx!("dip_black", "Dip to black", "Dissolve", "Fade out to black, then fade in the next clip.", []),
    fx!("dip_white", "Dip to white", "Dissolve", "Fade out to white, then fade in the next clip.", []),
    fx!("dip_color", "Dip to a colour", "Dissolve", "Fade out to a colour, then fade in the next clip.", [
        p("color_r", "Red", 0.0, 255.0, 30.0), p("color_g", "Green", 0.0, 255.0, 60.0), p("color_b", "Blue", 0.0, 255.0, 160.0)]),
    fx!("blur_dissolve", "Blur dissolve", "Dissolve", "Blur the first clip, then clear the next one.", [p("amount", "Blur", 0.0, 200.0, 60.0)]),
    fx!("mosaic_dissolve", "Pixel dissolve", "Dissolve", "Break into blocks, then rebuild as the next clip.", [p("blocks", "Smallest blocks", 4.0, 120.0, 40.0)]),
    // Wipe
    fx!("linear_wipe", "Wipe", "Wipe", "A straight edge sweeps across and reveals the next clip.", [ANGLE, SOFT]),
    fx!("soft_wipe", "Soft wipe", "Wipe", "A wipe with a wide, soft edge.", [ANGLE, p("softness", "Soft edge", 0.0, 100.0, 40.0)]),
    fx!("clock_wipe", "Clock wipe", "Wipe", "A hand sweeps round like a clock and reveals the next clip.", [p("angle", "Start at", -180.0, 180.0, -90.0), p("clockwise", "Clockwise", 0.0, 1.0, 1.0), SOFT]),
    fx!("radial_wipe", "Round wipe", "Wipe", "A circle grows from a point and reveals the next clip.", [CX, CY, SOFT]),
    fx!("star_wipe", "Star wipe", "Wipe", "A star grows from the middle.", [p("points", "Points", 3.0, 12.0, 5.0), SOFT]),
    fx!("panel_wipe", "Panel wipe", "Wipe", "Strips slide across one after another.", [p("panels", "Strips", 2.0, 20.0, 6.0), ANGLE]),
    // Slide
    fx!("push", "Push", "Slide", "The next clip pushes the first one out.", [p("angle", "Direction", -180.0, 180.0, 180.0)]),
    fx!("slide", "Slide in", "Slide", "The next clip slides over the first one.", [p("angle", "Direction", -180.0, 180.0, 180.0)]),
    fx!("split", "Split", "Slide", "The first clip splits in two and slides apart.", [p("vertical", "Split top and bottom", 0.0, 1.0, 0.0)]),
    fx!("whip", "Whip", "Slide", "A fast push with motion blur.", [p("angle", "Direction", -180.0, 180.0, 180.0), p("blur", "Blur", 0.0, 100.0, 60.0)]),
    fx!("stretch", "Stretch in", "Slide", "The next clip stretches in from one side.", [p("angle", "Direction", -180.0, 180.0, 180.0)]),
    fx!("inset", "Corner reveal", "Slide", "The next clip opens from the top left corner.", []),
    // Iris
    fx!("round_iris", "Round iris", "Iris", "A circle opens to show the next clip.", [CX, CY, SOFT]),
    fx!("box_iris", "Box iris", "Iris", "A rectangle opens to show the next clip.", [CX, CY, SOFT]),
    fx!("diamond_iris", "Diamond iris", "Iris", "A diamond opens to show the next clip.", [CX, CY, SOFT]),
    fx!("cross_iris", "Cross iris", "Iris", "A cross opens to show the next clip.", [CX, CY, SOFT]),
    fx!("doors", "Doors", "Iris", "The picture opens from the middle like doors.", [p("vertical", "Open top and bottom", 0.0, 1.0, 0.0)]),
    fx!("corner_split", "Corner split", "Iris", "The first clip splits into four and slides to the corners.", []),
    // Light and blur
    fx!("zoom", "Zoom through", "Light and blur", "Zoom into the first clip and out of the next.", [p("strength", "Strength", 0.0, 100.0, 50.0)]),
    fx!("directional_blur", "Motion blur", "Light and blur", "Smear in one direction during the change.", [ANGLE, p("length", "Length", 0.0, 200.0, 80.0)]),
    fx!("radial_blur", "Spin blur", "Light and blur", "Blur round the middle during the change.", [p("strength", "Strength", 0.0, 100.0, 50.0)]),
    fx!("solarize", "Solarise", "Light and blur", "Colours flip and flash during the change.", []),
    // Distort
    fx!("glitch", "Glitch", "Distort", "Torn lines and split colours, like a broken signal.", [p("strength", "Strength", 0.0, 100.0, 50.0)]),
    // Change-overs of the kind short-form editors offer (lara-render transitions3.rs).
    fx!("zoom_spin", "Zoom spin", "Style", "Zoom and spin out of the first clip and into the next, blurring with speed.", [p("zoom", "Zoom (%)", 0.0, 100.0, 60.0), p("turns", "Turns", 0.0, 3.0, 0.5)]),
    fx!("shake_flash", "Shake and flash", "Style", "The picture shakes and punches in, with a white flash at the cut.", [p("strength", "Shake", 0.0, 100.0, 60.0), p("flash", "Flash", 0.0, 100.0, 70.0)]),
    fx!("burn_cut", "Film burn", "Style", "Burning film covers the first clip and burns away to show the next.", []),
    fx!("swirl", "Swirl", "Style", "The pictures twist round the middle as one becomes the other.", [p("amount", "Twist", 0.0, 100.0, 60.0)]),
    fx!("rgb_slide", "Colour-split slide", "Style", "The next clip slides in with its red, green and blue arriving one after another.", [p("split", "Colour split", 0.0, 100.0, 40.0), p("from_left", "From the left (0 no, 1 yes)", 0.0, 1.0, 0.0)]),
    fx!("heart_iris", "Heart", "Style", "The next clip opens in a growing heart.", [p("softness", "Soft edge", 0.0, 100.0, 5.0)]),
    fx!("flicker", "Flicker", "Distort", "Flick between the clips faster and faster.", [p("flickers", "Flickers", 2.0, 30.0, 10.0)]),
    fx!("wave", "Wave", "Distort", "Ripple the first clip away and the next one in.", [p("height", "Wave height", 0.0, 100.0, 30.0), p("length", "Wave length", 2.0, 600.0, 160.0)]),
    // More change-overs
    fx!("block_motion", "Block motion", "Motion", "Blocks of the next picture slide in one after another, pushing the first away.", [p("blocks", "Blocks across", 2.0, 24.0, 8.0), p("angle", "Direction", -360.0, 360.0, 0.0)]),
    fx!("flip_motion", "Flip motion", "Motion", "The picture turns over like a card to show the next one (flat, no perspective).", [p("vertical", "Turn about a horizontal line", 0.0, 1.0, 0.0)]),
    fx!("fold_motion", "Fold motion", "Motion", "The first picture folds up like a paper fan toward the left edge.", [p("folds", "Folds", 2.0, 10.0, 4.0)]),
    fx!("pop_motion", "Pop motion", "Motion", "The next picture pops up in the middle with a little overshoot.", []),
    fx!("pull_motion", "Pull motion", "Motion", "The first picture is pulled off to one side with a shadow, showing the next.", [p("angle", "Direction", -360.0, 360.0, 0.0)]),
    fx!("spin_motion", "Spin motion", "Motion", "The first picture spins and shrinks away.", [p("turns", "Turns", 0.1, 4.0, 1.0)]),
    fx!("spring_motion", "Spring motion", "Motion", "The next picture slides in on a spring and bounces into place.", [p("angle", "Direction", -360.0, 360.0, 0.0), p("bounces", "Bounces", 1.0, 6.0, 3.0)]),
    fx!("travel_motion", "Travel motion", "Motion", "Both pictures sweep across together with motion blur, like a camera pan.", [p("angle", "Direction", -360.0, 360.0, 0.0), p("blur", "Blur", 0.0, 100.0, 40.0)]),
    fx!("burn_away", "Burn away", "Burn and fade", "The first picture burns away with a glowing edge, leaving the next.", [p("scale", "Size of the burn", 10.0, 600.0, 120.0), p("edge", "Width of the glowing edge (%)", 1.0, 60.0, 12.0), p("fire_r", "Flame red", 0.0, 255.0, 255.0), p("fire_g", "Flame green", 0.0, 255.0, 120.0), p("fire_b", "Flame blue", 0.0, 255.0, 20.0)]),
    fx!("rainbow_burn", "Rainbow burn", "Burn and fade", "Like burning away, with a rainbow-coloured glowing edge.", [p("scale", "Size of the burn", 10.0, 600.0, 120.0), p("edge", "Width of the glowing edge (%)", 1.0, 60.0, 18.0), p("fire_r", "Flame red", 0.0, 255.0, 255.0), p("fire_g", "Flame green", 0.0, 255.0, 120.0), p("fire_b", "Flame blue", 0.0, 255.0, 20.0)]),
    fx!("brightness_fade", "Brightness fade", "Burn and fade", "The dark parts of a picture change over first, then the light parts.", [p("softness", "Soft edge", 0.0, 100.0, 15.0), p("use", "Use the next picture's brightness", 0.0, 1.0, 0.0)]),
    fx!("jump_cut_smoother", "Morph cut", "Burn and fade", "Smooth over a jump cut: parts of the picture are matched between the two and slid into each other while they fade.", [p("search", "How far parts may move (px)", 2.0, 40.0, 12.0)]),
    fx!("chaos", "Chaos", "Distort", "The picture breaks into jumping pieces that flip over at random.", [p("size", "Piece size", 10.0, 600.0, 120.0), p("strength", "Strength", 0.0, 100.0, 50.0)]),
    fx!("earthquake", "Earthquake", "Distort", "The picture shakes harder and harder, cuts, and settles on the next.", [p("strength", "Strength", 0.0, 100.0, 50.0), p("shakes", "Shakes", 2.0, 60.0, 24.0)]),
    fx!("glass", "Frosted glass", "Distort", "The first picture dissolves behind rippled frosted glass and the next comes clear.", [p("strength", "Strength", 0.0, 100.0, 50.0), p("size", "Ripple size", 10.0, 400.0, 80.0), p("blur", "Frost", 0.0, 100.0, 30.0)]),
    fx!("grunge", "Grunge", "Distort", "Dirty, stained patches take over from one picture to the next.", [p("scale", "Patch size", 10.0, 600.0, 90.0), p("softness", "Soft edge", 0.0, 100.0, 10.0), p("dirt", "Dirt", 0.0, 100.0, 50.0)]),
    fx!("kaleidoscope", "Kaleidoscope", "Distort", "The pictures fold into a spinning kaleidoscope, then unfold.", [p("segments", "Segments", 2.0, 16.0, 6.0), p("turn", "Turn (degrees)", 0.0, 360.0, 60.0), p("center_x", "Centre across (%)", 0.0, 100.0, 50.0), p("center_y", "Centre down (%)", 0.0, 100.0, 50.0)]),
    fx!("liquid", "Liquid distortion", "Distort", "Both pictures ripple like water while they change over.", [p("strength", "Strength", 0.0, 100.0, 50.0), p("size", "Ripple size", 10.0, 400.0, 120.0)]),
    fx!("tv_switch", "TV power off and on", "Distort", "The first picture shuts off like an old TV, then the next switches on.", [p("glow", "Glow", 0.0, 100.0, 60.0)]),
    fx!("tape_damage", "Tape damage", "Distort", "Tape-style tearing, colour smear, speckle and a tracking bar between the pictures.", [p("strength", "Strength", 0.0, 100.0, 50.0), p("noise", "Speckle", 0.0, 100.0, 40.0)]),
    fx!("sphere_colour_leaks", "360 colour leaks", "360 pictures", "Colour channels slip apart round the whole 360 picture during the change.", [p("strength", "Strength", 0.0, 100.0, 50.0)]),
    fx!("sphere_wipe", "360 wipe round", "360 pictures", "The next picture wipes in round the whole 360 view, from a chosen direction.", [p("lon", "Look left/right", -180.0, 180.0, 0.0), p("softness", "Soft edge", 0.0, 100.0, 20.0)]),
    fx!("sphere_iris", "360 iris", "360 pictures", "The next picture opens as a circle on the sphere from a chosen direction.", [p("lon", "Look left/right", -180.0, 180.0, 0.0), p("lat", "Look up/down", -90.0, 90.0, 0.0), p("softness", "Soft edge", 0.0, 100.0, 10.0)]),
    fx!("sphere_light_leaks", "360 light leaks", "360 pictures", "Soft coloured light drifts across the 360 view during the change.", [p("strength", "Strength", 0.0, 100.0, 70.0), p("c1_r", "First colour red", 0.0, 255.0, 255.0), p("c1_g", "First colour green", 0.0, 255.0, 120.0), p("c1_b", "First colour blue", 0.0, 255.0, 30.0), p("c2_r", "Second colour red", 0.0, 255.0, 255.0), p("c2_g", "Second colour green", 0.0, 255.0, 40.0), p("c2_b", "Second colour blue", 0.0, 255.0, 120.0)]),
    fx!("sphere_light_rays", "360 light rays", "360 pictures", "Rays of light fan out from a point on the 360 view.", [p("lon", "Look left/right", -180.0, 180.0, 0.0), p("lat", "Look up/down", -90.0, 90.0, 0.0), p("strength", "Strength", 0.0, 100.0, 70.0)]),
    fx!("sphere_zoom", "360 zoom", "360 pictures", "Zoom into a point on the 360 view; the next picture arrives from the same point.", [p("lon", "Look left/right", -180.0, 180.0, 0.0), p("lat", "Look up/down", -90.0, 90.0, 0.0), p("zoom", "Zoom", 0.0, 5.0, 2.0)]),
    fx!("sphere_blocks", "360 random blocks", "360 pictures", "The next picture appears in random blocks of equal size on the sphere.", [p("blocks", "Blocks round", 4.0, 64.0, 16.0)]),
    fx!("sphere_blur_dissolve", "360 blur dissolve", "360 pictures", "Blur the 360 view evenly over the sphere, then clear the next one.", [p("strength", "Strength", 0.0, 100.0, 60.0)]),
    fx!("chroma_leak", "Colour leak", "Light", "The red, green and blue parts change over at different times, leaking colour.", [p("strength", "Strength", 0.0, 100.0, 50.0), p("angle", "Direction", -360.0, 360.0, 0.0)]),
    fx!("flare", "Lens flare", "Light", "A bright flare grows at a point; the picture changes behind it.", [p("center_x", "Centre across (%)", 0.0, 100.0, 30.0), p("center_y", "Centre down (%)", 0.0, 100.0, 30.0), p("strength", "Strength", 0.0, 100.0, 100.0)]),
    fx!("flash", "Flash", "Light", "A quick white flash covers the cut.", [p("strength", "Strength", 0.0, 100.0, 100.0), p("width", "How long it lasts (%)", 2.0, 50.0, 15.0)]),
    fx!("glow", "Glow", "Light", "The bright parts bloom while the picture changes.", [p("radius", "Spread", 1.0, 200.0, 40.0), p("strength", "Strength", 0.0, 100.0, 100.0), p("threshold", "What counts as bright", 0.0, 255.0, 150.0)]),
    fx!("lens_blur", "Lens blur", "Light", "Both pictures blur like an out-of-focus lens and bright parts bloom.", [p("radius", "Blur", 0.0, 200.0, 60.0)]),
    fx!("light_leak", "Light leak", "Light", "Coloured light leaks across the frame, hiding the cut.", [p("strength", "Strength", 0.0, 100.0, 80.0), p("c1_r", "First colour red", 0.0, 255.0, 255.0), p("c1_g", "First colour green", 0.0, 255.0, 140.0), p("c1_b", "First colour blue", 0.0, 255.0, 40.0), p("c2_r", "Second colour red", 0.0, 255.0, 255.0), p("c2_g", "Second colour green", 0.0, 255.0, 50.0), p("c2_b", "Second colour blue", 0.0, 255.0, 110.0)]),
    fx!("light_sweep", "Light sweep", "Light", "A bright band sweeps across; the next picture is behind it.", [p("angle", "Direction", -360.0, 360.0, 30.0), p("width", "Band width (%)", 1.0, 60.0, 12.0), p("strength", "Strength", 0.0, 100.0, 100.0)]),
    fx!("phosphor", "Phosphor", "Light", "The picture goes green and glowing like an old monitor, then changes.", [p("strength", "Strength", 0.0, 100.0, 100.0), p("color_r", "Glow red", 0.0, 255.0, 90.0), p("color_g", "Glow green", 0.0, 255.0, 255.0), p("color_b", "Glow blue", 0.0, 255.0, 140.0)]),
    fx!("ray", "Light rays", "Light", "Rays of light burst out from a point and hide the cut.", [p("center_x", "Centre across (%)", 0.0, 100.0, 50.0), p("center_y", "Centre down (%)", 0.0, 100.0, 50.0), p("rays", "Rays", 4.0, 80.0, 24.0), p("strength", "Strength", 0.0, 100.0, 80.0)]),
    fx!("stripe", "Stripes", "Light", "Stripes of the next picture grow, alternating from opposite sides.", [p("stripes", "Stripes", 2.0, 60.0, 16.0), p("angle", "Direction", -360.0, 360.0, 0.0), p("softness", "Soft edge", 0.0, 100.0, 10.0)]),
    fx!("big_roll", "Big roll", "Roll and fold", "The first picture rolls up round a thick tube, showing the next.", [p("angle", "Direction", -360.0, 360.0, 0.0), p("radius", "Tube size (%)", 2.0, 50.0, 22.0)]),
    fx!("film_roll", "Film roll", "Roll and fold", "Both pictures sit on a film strip with sprocket holes that scrolls past.", []),
    fx!("roll", "Roll", "Roll and fold", "The first picture rolls up like a scroll, showing the next.", [p("angle", "Direction", -360.0, 360.0, 0.0), p("radius", "Tube size (%)", 2.0, 50.0, 10.0)]),
    fx!("page_peel", "Page peel", "Roll and fold", "A corner of the page lifts and curls, showing the back of the paper, then the next picture.", [p("angle", "Direction", -360.0, 360.0, 0.0), p("radius", "Curl size (%)", 2.0, 50.0, 6.0)]),
    fx!("page_turn", "Page turn", "Roll and fold", "The page turns over a wide curl to show the next picture.", [p("angle", "Direction", -360.0, 360.0, 0.0), p("radius", "Curl size (%)", 2.0, 60.0, 20.0)]),
    fx!("camera_move", "Camera move", "Shapes and text", "The picture zooms and pans away while the next arrives, as one camera move.", [p("angle", "Direction", -360.0, 360.0, 0.0), p("zoom", "Zoom (%)", 0.0, 100.0, 30.0), p("blur", "Blur", 0.0, 100.0, 30.0)]),
    fx!("side_by_side", "Side by side", "Shapes and text", "The first picture shrinks to the left, the next grows on the right, and it takes over.", []),
    fx!("shape_dissolve", "Shape dissolve", "Shapes and text", "Shapes grow across the frame, filling it with the next picture. 0 circles, 1 squares, 2 diamonds, 3 stars.", [p("size", "Shape size", 20.0, 400.0, 120.0), p("shape", "Shape (0 to 3)", 0.0, 3.0, 0.0)]),
    fx!("shape_flow", "Shape flow", "Shapes and text", "A turning shape grows from the middle and fills the frame with the next picture.", [p("points", "Points or sides", 3.0, 12.0, 5.0), p("turns", "Turns", 0.0, 4.0, 1.0), p("shape", "Shape (0 polygon, 1 star)", 0.0, 1.0, 1.0)]),
    fx!("letter_by_letter", "Letter by letter", "Shapes and text", "Cells the size of letters pop in one after another, in reading order.", [p("size", "Letter size", 10.0, 300.0, 60.0)]),
    fx!("typewriter", "Typewriter", "Shapes and text", "The next picture is typed in line by line, with a blinking cursor.", [p("lines", "Lines", 2.0, 60.0, 12.0)]),
    fx!("spin_3d", "Card spin", "3D", "The picture turns like a card in space, showing the next on its back.", [p("depth", "Perspective", 0.0, 100.0, 50.0)]),
    fx!("door_swing", "Door swing", "3D", "The first picture swings open like a door, showing the next behind it.", [p("depth", "Perspective", 0.0, 100.0, 50.0), p("hinge", "Hinge on the right", 0.0, 1.0, 0.0)]),
    fx!("frame", "Frame", "3D", "The next picture grows in a frame over the first.", [p("border", "Border", 0.0, 200.0, 20.0), p("color_r", "Border red", 0.0, 255.0, 255.0), p("color_g", "Border green", 0.0, 255.0, 255.0), p("color_b", "Border blue", 0.0, 255.0, 255.0)]),
    fx!("louver", "Louver", "3D", "Slats turn over, each showing one picture on one side and the next on the other.", [p("slats", "Slats", 2.0, 40.0, 10.0), p("vertical", "Vertical slats", 0.0, 1.0, 0.0)]),
    fx!("mirror", "Mirror", "3D", "A line sweeps across with a mirrored echo of the first picture behind it.", [p("band", "Echo width (%)", 0.0, 60.0, 20.0)]),
    fx!("slice", "Slice", "3D", "The picture is cut into slices that slide away in alternate directions.", [p("stripes", "Slices", 2.0, 40.0, 10.0), p("angle", "Direction", -360.0, 360.0, 60.0)]),
    fx!("cube_spin", "Cube spin", "3D", "The two pictures are two faces of a cube that turns a quarter.", [p("reverse", "Turn the other way", 0.0, 1.0, 0.0)]),
    fx!("flip_over", "Flip over", "3D", "The picture flips over in space like a card (about a horizontal line unless set otherwise).", [p("axis", "Flip about a vertical line", 0.0, 1.0, 0.0)]),
    fx!("neon_wipe", "Neon wipe", "Wipe", "A wipe with a glowing neon edge.", [p("angle", "Direction", -360.0, 360.0, 0.0), p("width", "Glow width", 1.0, 100.0, 12.0), p("color_r", "Neon red", 0.0, 255.0, 30.0), p("color_g", "Neon green", 0.0, 255.0, 255.0), p("color_b", "Neon blue", 0.0, 255.0, 220.0)]),
    fx!("stair_wipe", "Stair wipe", "Wipe", "A wipe whose edge climbs in steps.", [p("steps", "Steps", 2.0, 30.0, 8.0), p("angle", "Direction", -360.0, 360.0, 0.0), p("lag", "How far apart the steps are (%)", 0.0, 100.0, 50.0)]),
    fx!("squeeze_wipe", "Squeeze wipe", "Wipe", "The next picture is squeezed in ahead of the wipe line.", [p("vertical", "Wipe up and down", 0.0, 1.0, 0.0)]),
    fx!("band_slide", "Band slide", "Wipe", "Bands of the first picture slide away, left and right in turn.", [p("bands", "Bands", 2.0, 40.0, 8.0)]),
    fx!("checker_wipe", "Checker wipe", "Wipe", "Squares grow in a checkerboard pattern, one colour first, then the other.", [p("size", "Square size", 20.0, 600.0, 160.0), p("softness", "Soft edge", 0.0, 100.0, 0.0)]),
    fx!("gradient_wipe", "Gradient wipe", "Wipe", "The next picture is revealed by a pattern: 0 from the middle, 1 diagonal, 2 round, 3 clouds.", [p("pattern", "Pattern (0 to 3)", 0.0, 3.0, 0.0), p("softness", "Soft edge", 0.0, 100.0, 20.0), p("invert", "Reverse", 0.0, 1.0, 0.0)]),
    fx!("venetian_blinds", "Blinds", "Wipe", "Slats open like blinds to show the next picture.", [p("slats", "Slats", 2.0, 60.0, 10.0), p("softness", "Soft edge", 0.0, 100.0, 0.0), p("vertical", "Vertical slats", 0.0, 1.0, 0.0)]),
];

pub static AUDIO_TRANSITIONS: &[EffectDef] = &[
    fx!("smooth_crossfade", "Smooth crossfade", "Crossfade", "The usual choice: the loudness stays even through the change.", []),
    fx!("straight_crossfade", "Straight crossfade", "Crossfade", "A straight fade; it can dip a little in the middle.", []),
    fx!("curved_crossfade", "Curved crossfade", "Crossfade", "The first sound drops away quickly, the next one grows slowly.", []),
];

pub fn find_transition(kind: &str) -> Option<(&'static EffectDef, bool)> {
    TRANSITIONS.iter().find(|e| e.kind == kind).map(|d| (d, false)).or_else(|| AUDIO_TRANSITIONS.iter().find(|e| e.kind == kind).map(|d| (d, true)))
}

pub fn transition_catalog() -> Value {
    let one = |list: &[EffectDef], audio: bool| -> Vec<Value> {
        list.iter()
            .map(|e| {
                json!({
                    "kind": e.kind, "title": e.title, "group": e.group, "help": e.help, "audio": audio,
                    "params": e.params.iter().map(|p| json!({"name": p.name, "title": p.title, "min": p.min, "max": p.max, "default": p.default})).collect::<Vec<_>>(),
                })
            })
            .collect()
    };
    let mut all = one(TRANSITIONS, false);
    all.extend(one(AUDIO_TRANSITIONS, true));
    Value::Array(all)
}

// ---- sound effects -------------------------------------------------------------------------

const fn freq(d: f64) -> EParam {
    p("freq", "Frequency", 20.0, 20000.0, d)
}
const MIX: EParam = p("mix", "Mix", 0.0, 100.0, 30.0);
const Q: EParam = p("q", "Sharpness", 0.1, 20.0, 0.7);

pub static AUDIO_EFFECTS: &[EffectDef] = &[
    // Level and channels
    fx!("amplify", "Louder or quieter", "Level", "Change the loudness.", [p("gain", "Change (dB)", -40.0, 40.0, 0.0)]),
    fx!("side_levels", "Left and right loudness", "Level", "Set the loudness of each side separately.", [p("left", "Left (dB)", -40.0, 20.0, 0.0), p("right", "Right (dB)", -40.0, 20.0, 0.0)]),
    fx!("panner", "Place in the stereo picture", "Level", "Put the sound to the left or right.", [p("pan", "Left to right", -100.0, 100.0, 0.0)]),
    fx!("balance", "Balance", "Level", "Favour the left or the right side.", [p("balance", "Left to right", -100.0, 100.0, 0.0)]),
    fx!("mute", "Silence", "Level", "Make the clip silent without removing it.", []),
    fx!("channel_mixer", "Mix left and right", "Level", "Choose how much of each side goes to each side.", [
        p("ll", "Left from left", -200.0, 200.0, 100.0), p("lr", "Left from right", -200.0, 200.0, 0.0), p("rl", "Right from left", -200.0, 200.0, 0.0), p("rr", "Right from right", -200.0, 200.0, 100.0)]),
    // Dynamics
    fx!("peak_limiter", "Peak limiter", "Dynamics", "Never let the sound go above a ceiling.", [p("ceiling", "Ceiling (dB)", -30.0, 0.0, -1.0), p("release", "Recovery (ms)", 1.0, 500.0, 50.0)]),
    fx!("compressor", "Compressor", "Dynamics", "Make loud parts quieter so the sound is more even.", [
        p("threshold", "Starts at (dB)", -60.0, 0.0, -20.0), p("ratio", "Strength", 1.0, 20.0, 4.0), p("attack", "Attack (ms)", 0.1, 200.0, 10.0), p("release", "Release (ms)", 10.0, 1000.0, 100.0), p("makeup", "Make up loudness (dB)", 0.0, 24.0, 0.0)]),
    fx!("tube_compressor", "Warm compressor", "Dynamics", "A compressor that also adds warmth.", [p("threshold", "Starts at (dB)", -60.0, 0.0, -20.0), p("ratio", "Strength", 1.0, 20.0, 3.0), p("drive", "Warmth", 0.0, 100.0, 30.0)]),
    fx!("dynamics", "Gate and compressor", "Dynamics", "Push quiet noise down and hold loud parts back.", [
        p("gate_threshold", "Gate below (dB)", -80.0, -20.0, -60.0), p("gate_ratio", "Gate strength", 1.0, 10.0, 3.0), p("comp_threshold", "Compress above (dB)", -60.0, 0.0, -15.0), p("comp_ratio", "Compress strength", 1.0, 20.0, 3.0), p("makeup", "Make up loudness (dB)", 0.0, 24.0, 0.0)]),
    fx!("de_esser", "Soften harsh S sounds", "Dynamics", "Reduce sharp whistling S sounds in speech.", [p("freq", "Where the S sounds are", 3000.0, 10000.0, 6000.0), p("threshold", "Starts at (dB)", -50.0, 0.0, -25.0), p("amount", "Amount", 0.0, 100.0, 50.0)]),
    fx!("three_band_compressor", "Three-band compressor", "Dynamics", "Even out low, middle and high sound separately.", [
        p("low_cross", "Low ends at (Hz)", 50.0, 1000.0, 200.0), p("high_cross", "High starts at (Hz)", 1000.0, 10000.0, 2500.0), p("threshold", "Starts at (dB)", -60.0, 0.0, -20.0), p("ratio", "Strength", 1.0, 20.0, 3.0), p("makeup", "Make up loudness (dB)", 0.0, 24.0, 0.0)]),
    // Echo and reverb
    fx!("delay", "Echo", "Echo and room", "Repeat the sound after a short time.", [p("time", "Time (ms)", 1.0, 2000.0, 300.0), p("feedback", "Repeats", 0.0, 95.0, 30.0), MIX]),
    fx!("tape_echo", "Tape echo", "Echo and room", "An echo that gets duller each time, like tape.", [p("time", "Time (ms)", 1.0, 2000.0, 350.0), p("feedback", "Repeats", 0.0, 95.0, 40.0), MIX, p("tone", "Dullness (Hz)", 500.0, 12000.0, 3500.0)]),
    fx!("multi_echo", "Several echoes", "Echo and room", "Several separate echoes, each quieter than the last.", [p("spacing", "Gap (ms)", 10.0, 1000.0, 150.0), p("taps", "Echoes", 1.0, 8.0, 4.0), p("decay", "Fade each by", 0.0, 100.0, 60.0), MIX]),
    fx!("room_reverb", "Room reverb", "Echo and room", "Make the sound seem to be in a room.", [p("size", "Room size", 0.0, 100.0, 50.0), p("damping", "Softness", 0.0, 100.0, 50.0), p("mix", "Mix", 0.0, 100.0, 30.0), p("pre_delay", "Delay before reverb (ms)", 0.0, 200.0, 10.0), p("width", "Width", 0.0, 100.0, 100.0)]),
    // Tone
    fx!("lowpass", "Cut the highs", "Tone", "Remove high sounds.", [freq(5000.0), Q]),
    fx!("highpass", "Cut the lows", "Tone", "Remove low sounds such as rumble.", [freq(120.0), Q]),
    fx!("bandpass", "Keep a band", "Tone", "Keep only sounds near one frequency.", [freq(1000.0), p("q", "Sharpness", 0.1, 20.0, 1.0)]),
    fx!("notch", "Remove a frequency", "Tone", "Remove a narrow band, for example a whistle.", [freq(1000.0), p("q", "Sharpness", 0.1, 50.0, 10.0)]),
    fx!("bass", "Bass", "Tone", "Boost or cut the low sounds.", [p("boost", "Change (dB)", -20.0, 20.0, 0.0), p("freq", "Below (Hz)", 40.0, 400.0, 150.0)]),
    fx!("treble", "Treble", "Tone", "Boost or cut the high sounds.", [p("boost", "Change (dB)", -20.0, 20.0, 0.0), p("freq", "Above (Hz)", 2000.0, 16000.0, 4000.0)]),
    fx!("parametric_eq", "Three-band tone control", "Tone", "Shape the sound at three places.", [
        p("freq1", "Low at (Hz)", 20.0, 20000.0, 120.0), p("gain1", "Low change (dB)", -20.0, 20.0, 0.0), p("q1", "Low width", 0.1, 10.0, 1.0),
        p("freq2", "Middle at (Hz)", 20.0, 20000.0, 1000.0), p("gain2", "Middle change (dB)", -20.0, 20.0, 0.0), p("q2", "Middle width", 0.1, 10.0, 1.0),
        p("freq3", "High at (Hz)", 20.0, 20000.0, 6000.0), p("gain3", "High change (dB)", -20.0, 20.0, 0.0), p("q3", "High width", 0.1, 10.0, 1.0)]),
    fx!("tone_band", "One-band tone control", "Tone", "Boost or cut around one frequency.", [freq(1000.0), p("gain", "Change (dB)", -20.0, 20.0, 0.0), p("q", "Width", 0.1, 10.0, 1.0)]),
    fx!("graphic_eq_10", "Equaliser, 10 bands", "Tone", "Ten sliders from low to high.", [p("b1", "Band 1", -15.0, 15.0, 0.0), p("b2", "Band 2", -15.0, 15.0, 0.0), p("b3", "Band 3", -15.0, 15.0, 0.0), p("b4", "Band 4", -15.0, 15.0, 0.0), p("b5", "Band 5", -15.0, 15.0, 0.0), p("b6", "Band 6", -15.0, 15.0, 0.0), p("b7", "Band 7", -15.0, 15.0, 0.0), p("b8", "Band 8", -15.0, 15.0, 0.0), p("b9", "Band 9", -15.0, 15.0, 0.0), p("b10", "Band 10", -15.0, 15.0, 0.0)]),
    fx!("graphic_eq_20", "Equaliser, 20 bands", "Tone", "Twenty sliders from low to high.", [p("b1", "Band 1", -15.0, 15.0, 0.0), p("b2", "Band 2", -15.0, 15.0, 0.0), p("b3", "Band 3", -15.0, 15.0, 0.0), p("b4", "Band 4", -15.0, 15.0, 0.0), p("b5", "Band 5", -15.0, 15.0, 0.0), p("b6", "Band 6", -15.0, 15.0, 0.0), p("b7", "Band 7", -15.0, 15.0, 0.0), p("b8", "Band 8", -15.0, 15.0, 0.0), p("b9", "Band 9", -15.0, 15.0, 0.0), p("b10", "Band 10", -15.0, 15.0, 0.0), p("b11", "Band 11", -15.0, 15.0, 0.0), p("b12", "Band 12", -15.0, 15.0, 0.0), p("b13", "Band 13", -15.0, 15.0, 0.0), p("b14", "Band 14", -15.0, 15.0, 0.0), p("b15", "Band 15", -15.0, 15.0, 0.0), p("b16", "Band 16", -15.0, 15.0, 0.0), p("b17", "Band 17", -15.0, 15.0, 0.0), p("b18", "Band 18", -15.0, 15.0, 0.0), p("b19", "Band 19", -15.0, 15.0, 0.0), p("b20", "Band 20", -15.0, 15.0, 0.0)]),
    fx!("graphic_eq_30", "Equaliser, 30 bands", "Tone", "Thirty sliders from low to high.", [p("b1", "Band 1", -15.0, 15.0, 0.0), p("b2", "Band 2", -15.0, 15.0, 0.0), p("b3", "Band 3", -15.0, 15.0, 0.0), p("b4", "Band 4", -15.0, 15.0, 0.0), p("b5", "Band 5", -15.0, 15.0, 0.0), p("b6", "Band 6", -15.0, 15.0, 0.0), p("b7", "Band 7", -15.0, 15.0, 0.0), p("b8", "Band 8", -15.0, 15.0, 0.0), p("b9", "Band 9", -15.0, 15.0, 0.0), p("b10", "Band 10", -15.0, 15.0, 0.0), p("b11", "Band 11", -15.0, 15.0, 0.0), p("b12", "Band 12", -15.0, 15.0, 0.0), p("b13", "Band 13", -15.0, 15.0, 0.0), p("b14", "Band 14", -15.0, 15.0, 0.0), p("b15", "Band 15", -15.0, 15.0, 0.0), p("b16", "Band 16", -15.0, 15.0, 0.0), p("b17", "Band 17", -15.0, 15.0, 0.0), p("b18", "Band 18", -15.0, 15.0, 0.0), p("b19", "Band 19", -15.0, 15.0, 0.0), p("b20", "Band 20", -15.0, 15.0, 0.0), p("b21", "Band 21", -15.0, 15.0, 0.0), p("b22", "Band 22", -15.0, 15.0, 0.0), p("b23", "Band 23", -15.0, 15.0, 0.0), p("b24", "Band 24", -15.0, 15.0, 0.0), p("b25", "Band 25", -15.0, 15.0, 0.0), p("b26", "Band 26", -15.0, 15.0, 0.0), p("b27", "Band 27", -15.0, 15.0, 0.0), p("b28", "Band 28", -15.0, 15.0, 0.0), p("b29", "Band 29", -15.0, 15.0, 0.0), p("b30", "Band 30", -15.0, 15.0, 0.0)]),
    fx!("steep_filter", "Steep filter", "Tone", "A filter with a chosen steepness: 0 cuts highs, 1 cuts lows, 2 keeps a band, 3 removes a band.", [
        p("type", "Kind (0 to 3)", 0.0, 3.0, 0.0), p("order", "Steepness", 2.0, 8.0, 4.0), freq(1000.0), p("bandwidth", "Band width (octaves)", 0.05, 4.0, 1.0)]),
    // Movement
    fx!("chorus", "Chorus", "Movement", "Thicken the sound as if several voices played it.", [p("depth", "Depth (ms)", 0.0, 20.0, 6.0), p("rate", "Speed (Hz)", 0.05, 10.0, 0.8), p("mix", "Mix", 0.0, 100.0, 50.0), p("voices", "Voices", 1.0, 4.0, 3.0)]),
    fx!("flanger", "Flanger", "Movement", "A sweeping, jet-like sound.", [p("depth", "Depth (ms)", 0.0, 10.0, 3.0), p("rate", "Speed (Hz)", 0.05, 10.0, 0.4), p("feedback", "Intensity", 0.0, 95.0, 50.0), p("mix", "Mix", 0.0, 100.0, 50.0)]),
    fx!("phaser", "Phaser", "Movement", "A slow, swirling sweep.", [p("stages", "Stages", 2.0, 12.0, 6.0), p("rate", "Speed (Hz)", 0.05, 10.0, 0.5), p("depth", "Depth", 0.0, 100.0, 70.0), p("feedback", "Intensity", 0.0, 95.0, 40.0), p("mix", "Mix", 0.0, 100.0, 50.0)]),
    fx!("distortion", "Distortion", "Movement", "Roughen the sound, from warm to harsh.", [p("drive", "Drive (dB)", 0.0, 40.0, 12.0), p("type", "Kind (0 soft, 1 hard, 2 fold)", 0.0, 2.0, 0.0), p("mix", "Mix", 0.0, 100.0, 100.0), p("tone", "Brightness (Hz)", 500.0, 20000.0, 8000.0)]),
    fx!("pitch_shift", "Change pitch", "Movement", "Make the voice or music higher or lower without changing its speed.", [p("semitones", "Notes", -12.0, 12.0, 0.0), p("cents", "Fine (cents)", -100.0, 100.0, 0.0)]),
    // Repair
    fx!("hum_remover", "Remove mains hum", "Repair", "Take out the electrical hum and its harmonics.", [p("freq", "Hum at (Hz)", 40.0, 70.0, 50.0), p("harmonics", "How many harmonics", 1.0, 8.0, 4.0)]),
    fx!("declicker", "Remove clicks", "Repair", "Smooth over short clicks and pops.", [p("sensitivity", "Sensitivity", 0.0, 100.0, 50.0)]),
    // Equaliser drawn with points, noise and room removal
    fx!("drawn_eq", "Drawn equaliser", "Tone", "Draw the sound's shape: eight points, each a frequency and how much to raise or lower it, joined smoothly.", [
        p("freq1", "Point 1 at (Hz)", 20.0, 20000.0, 50.0), p("gain1", "Point 1 change (dB)", -40.0, 20.0, 0.0), p("freq2", "Point 2 at (Hz)", 20.0, 20000.0, 150.0), p("gain2", "Point 2 change (dB)", -40.0, 20.0, 0.0),
        p("freq3", "Point 3 at (Hz)", 20.0, 20000.0, 400.0), p("gain3", "Point 3 change (dB)", -40.0, 20.0, 0.0), p("freq4", "Point 4 at (Hz)", 20.0, 20000.0, 1000.0), p("gain4", "Point 4 change (dB)", -40.0, 20.0, 0.0),
        p("freq5", "Point 5 at (Hz)", 20.0, 20000.0, 2500.0), p("gain5", "Point 5 change (dB)", -40.0, 20.0, 0.0), p("freq6", "Point 6 at (Hz)", 20.0, 20000.0, 6000.0), p("gain6", "Point 6 change (dB)", -40.0, 20.0, 0.0),
        p("freq7", "Point 7 at (Hz)", 20.0, 20000.0, 12000.0), p("gain7", "Point 7 change (dB)", -40.0, 20.0, 0.0), p("freq8", "Point 8 at (Hz)", 20.0, 20000.0, 18000.0), p("gain8", "Point 8 change (dB)", -40.0, 20.0, 0.0),
        p("smooth", "Join smoothly (1) or in steps (0)", 0.0, 1.0, 1.0)]),
    fx!("denoise", "Remove steady noise", "Repair", "Take out hiss and hum-like background noise. Lara learns the noise from the quietest moments.", [p("amount", "Amount", 0.0, 100.0, 50.0)]),
    fx!("dereverb", "Remove room echo", "Repair", "Make a voice sound closer and drier by taking out the room's trailing echo.", [p("amount", "Amount", 0.0, 100.0, 50.0), p("decay", "How long the room rings (s)", 0.1, 3.0, 0.6)]),
    fx!("speech_enhance", "Clearer speech", "Repair", "Quieten noise and bring out the voice in one step.", [p("mix", "Amount", 0.0, 100.0, 100.0), p("tone", "Darker to brighter", -100.0, 100.0, 0.0)]),
    fx!("voice_polish", "Voice polish", "Special", "Shape a voice in one step: 0 deeper voice, 1 higher voice, 2 words over music, 3 singing or mixed sound.", [p("mode", "Kind (0 to 3)", 0.0, 3.0, 0.0)]),
    // Rooms made from real room shapes
    fx!("space_reverb", "Room, hall, plate or cathedral", "Echo and room", "Put the sound in a room built by convolution: 0 small room, 1 hall, 2 plate, 3 cathedral.", [
        p("room", "Kind (0 to 3)", 0.0, 3.0, 1.0), MIX, p("room_size", "Size", 0.0, 100.0, 50.0), p("damping_lf", "Thin the lows", 0.0, 100.0, 20.0), p("damping_hf", "Soften the highs", 0.0, 100.0, 40.0),
        p("predelay", "Delay before reverb (ms)", 0.0, 200.0, 15.0), p("width", "Width", 0.0, 100.0, 100.0), p("gain", "Reverb loudness (dB)", -30.0, 12.0, 0.0)]),
    fx!("wide_reverb", "Wide room", "Echo and room", "A roomy reverb with separate controls for the first echoes, the tail, the lows and the highs. Lara mixes in stereo, so it spreads across the two sides.", [
        p("center_input", "Send the middle in harder", 0.0, 100.0, 0.0), p("room_size", "Size", 0.0, 100.0, 50.0), p("decay", "Rings for (s)", 0.1, 8.0, 1.8), p("predelay", "Delay before reverb (ms)", 0.0, 200.0, 20.0),
        p("damping", "Soften the highs", 0.0, 100.0, 40.0), p("early", "First echoes", 0.0, 100.0, 50.0), p("low_cut", "Keep out lows below (Hz)", 20.0, 2000.0, 100.0), p("high_cut", "Keep out highs above (Hz)", 1000.0, 20000.0, 9000.0),
        p("width", "Width", 0.0, 100.0, 100.0), p("dry", "Original (dB)", -60.0, 6.0, 0.0), p("wet", "Reverb (dB)", -60.0, 6.0, -6.0)]),
    // Placing sound
    fx!("binauralizer", "Place around the head", "Special", "Make sound seem to come from a direction in headphones, using the delay, shadow and dullness a head gives it.", [
        p("angle", "Direction (0 ahead, 90 right, 180 behind)", -180.0, 180.0, 0.0), p("head_size", "Head size (%)", 50.0, 150.0, 100.0), p("mix", "Amount", 0.0, 100.0, 100.0)]),
    fx!("space_panner", "Place and tilt in space", "Special", "Put the sound at a direction and height, and turn the whole direction round the line it points along.", [
        p("pan", "Direction (0 ahead, 90 right, 180 behind)", -180.0, 180.0, 0.0), p("tilt", "Height (down to up)", -90.0, 90.0, 0.0), p("roll", "Turn the direction (degrees)", -180.0, 180.0, 0.0)]),
    // Ready-made chains
    fx!("guitar_suite", "Guitar amp", "Special", "A guitar signal chain: squeeze, amp, distortion, a filter and a speaker cabinet.", [
        p("compressor", "Squeeze", 0.0, 100.0, 30.0), p("distortion", "Drive", 0.0, 100.0, 40.0), p("dist_type", "Drive kind (0 overdrive, 1 fuzz, 2 tube)", 0.0, 2.0, 0.0), p("amp", "Amp (0 clean, 1 crunch, 2 lead, 3 bass)", 0.0, 3.0, 1.0),
        p("filter", "Filter (0 off, 1 cut highs, 2 band, 3 cut lows)", 0.0, 3.0, 0.0), p("filter_freq", "Filter at (Hz)", 100.0, 10000.0, 1500.0), p("filter_res", "Filter sharpness", 0.0, 10.0, 2.0), p("mix", "Mix", 0.0, 100.0, 100.0), p("output", "Output (dB)", -30.0, 12.0, 0.0)]),
    fx!("mastering", "Finish the mix", "Special", "Shape, add sparkle, widen, make louder and hold a ceiling, for the last step of a mix.", [
        p("eq_low", "Lows (dB)", -12.0, 12.0, 0.0), p("eq_mid_freq", "Middle at (Hz)", 200.0, 5000.0, 1000.0), p("eq_mid", "Middle (dB)", -12.0, 12.0, 0.0), p("eq_high", "Highs (dB)", -12.0, 12.0, 0.0),
        p("reverb", "A little room", 0.0, 100.0, 0.0), p("exciter", "Sparkle", 0.0, 100.0, 0.0), p("exciter_mode", "Sparkle kind (0 tube, 1 tape)", 0.0, 1.0, 0.0), p("widener", "Wider", 0.0, 100.0, 0.0),
        p("loudness", "Louder and even", 0.0, 100.0, 0.0), p("output", "Never louder than (dB)", -12.0, 0.0, -1.0)]),
    // Stereo
    fx!("copy_right_to_left", "Copy right to left", "Stereo", "Play the right side in both ears.", []),
    fx!("copy_left_to_right", "Copy left to right", "Stereo", "Play the left side in both ears.", []),
    fx!("swap_channels", "Swap left and right", "Stereo", "Exchange the two sides.", []),
    fx!("phase_invert", "Flip the wave", "Stereo", "Turn the wave upside down on one or both sides.", [p("left", "Left", 0.0, 1.0, 1.0), p("right", "Right", 0.0, 1.0, 1.0)]),
    fx!("stereo_width", "Stereo width", "Stereo", "Make the sound narrower or wider.", [p("width", "Width", 0.0, 200.0, 100.0)]),
    fx!("stereo_expander", "Stereo expander", "Stereo", "Widen the sides and set the level of the centre.", [p("amount", "Widen", 0.0, 100.0, 40.0), p("center", "Centre (dB)", -12.0, 12.0, 0.0)]),
];

pub fn find_audio(kind: &str) -> Option<&'static EffectDef> {
    AUDIO_EFFECTS.iter().find(|e| e.kind == kind)
}

pub fn audio_catalog() -> Value {
    Value::Array(
        AUDIO_EFFECTS
            .iter()
            .map(|e| {
                json!({
                    "kind": e.kind, "title": e.title, "group": e.group, "help": e.help, "audio": true,
                    "params": e.params.iter().map(|p| json!({"name": p.name, "title": p.title, "min": p.min, "max": p.max, "default": p.default})).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}
