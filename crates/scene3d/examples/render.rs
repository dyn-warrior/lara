//! Render a scene to raw RGBA: `cargo run --release --example render -- scene.lshape out.rgba 1280 720 0 final iso`
//! (a .json file is a JSON scene; anything else is a LaraShape script).
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&a[1]).expect("scene file");
    let scene = if a[1].ends_with(".json") { lara_scene3d::Scene::parse(&text) } else { lara_scene3d::build(&text).map(|b| b.scene) }.unwrap_or_else(|e| panic!("{e}"));
    let (w, h, t) = (a[3].parse().unwrap(), a[4].parse().unwrap(), a[5].parse().unwrap());
    let q = lara_scene3d::Quality::named(a.get(6).map(String::as_str).unwrap_or("draft"));
    let view = a.get(7).map(String::as_str).unwrap_or("camera");
    let start = std::time::Instant::now();
    let px = lara_scene3d::render_view(&scene, view, w, h, t, q).unwrap_or_else(|e| panic!("{e}"));
    eprintln!("{}x{} {view} in {:.2} s\n{}", w, h, start.elapsed().as_secs_f64(), lara_scene3d::check(&scene));
    std::fs::write(&a[2], px).unwrap();
}
