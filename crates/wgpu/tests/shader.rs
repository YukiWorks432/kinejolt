#[test]
fn compute_shader_validates_without_a_device() {
    let shader = include_str!("../src/render.wgsl");
    let module = naga::front::wgsl::parse_str(shader).unwrap_or_else(|error| {
        panic!("{}", error.emit_to_string(shader));
    });
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .unwrap_or_else(|error| panic!("{}", error.emit_to_string(shader)));
}
