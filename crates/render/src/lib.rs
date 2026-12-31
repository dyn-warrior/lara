//! Lara's renderer: composites layers into one frame and rasterises text.
//! It has no knowledge of projects or files. Preview and export both use it, so the preview matches the export.

pub mod raster;
mod canvas;
mod colorspace;
mod effects;
mod effects2;
mod effects3;
mod effects4;
mod grade;
mod scopes;
mod transitions;
mod transitions2;
mod transitions3;
mod text;

pub use canvas::{Canvas, Layer};
pub use effects::{apply as apply_effect, apply_with as apply_effect_with, Img, Outcome};
pub use effects3::EffectCtx;
pub use colorspace::{convert as convert_space, find as find_space, Space, SPACES};
pub use scopes::{compute as compute_scopes, Scopes};
pub use grade::{apply as apply_grade, bake as bake_grade, GradeCtx, Lut};
pub use transitions::blend as blend_transition;
pub use text::{font_dirs, parse_color, Bitmap, Font, Glyph};
