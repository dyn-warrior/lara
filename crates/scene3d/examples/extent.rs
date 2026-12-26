fn main() {
    let b = lara_scene3d::build("mug = cylinder(0.35, 0.8, base_z=0).hollow(0.04)").unwrap();
    let r = lara_scene3d::Renderer::new(&b.scene);
    use lara_scene3d::math::v3;
    for (x, y) in [(0.0, 0.0), (0.2, 0.0), (0.33, 0.0)] {
        println!("down at ({x}, {y}): {:?}", r.first_hit(v3(x, y, 3.0), v3(0.0, 0.0, -1.0), 0.0));
    }
}
