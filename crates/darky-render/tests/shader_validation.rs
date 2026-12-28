//! Headless WGSL validation (QA-3) using naga's parser and validator, so
//! shader regressions are caught in CI without a GPU adapter.

use darky_render::shaders::{COMPOSITE_WGSL, IMAGE_WGSL, QUAD_WGSL};

fn validate(name: &str, source: &str) {
    let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|err| {
        panic!(
            "{name} failed WGSL parsing:\n{}",
            err.emit_to_string(source)
        )
    });
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );
    validator
        .validate(&module)
        .unwrap_or_else(|err| panic!("{name} failed naga validation: {err:?}"));
    assert!(
        !module.entry_points.is_empty(),
        "{name} should declare at least one entry point"
    );
}

#[test]
fn quad_shader_is_valid_wgsl() {
    validate("QUAD_WGSL", QUAD_WGSL);
}

#[test]
fn image_shader_is_valid_wgsl() {
    validate("IMAGE_WGSL", IMAGE_WGSL);
}

#[test]
fn composite_shader_is_valid_wgsl() {
    validate("COMPOSITE_WGSL", COMPOSITE_WGSL);
}

#[test]
fn quad_border_mixes_fill_into_border_not_the_reverse() {
    assert!(QUAD_WGSL.contains("mix(fill, border_pm, border_mask)"));
    assert!(!QUAD_WGSL.contains("mix(border_pm, fill, border_mask)"));
}

#[test]
fn validator_rejects_broken_wgsl() {
    let broken = r#"
        @vertex fn vs() -> @builtin(position) vec4<f32> {
            return vec4<f32>(this_function_does_not_exist());
        }
    "#;
    let parsed = naga::front::wgsl::parse_str(broken);
    assert!(parsed.is_err(), "malformed WGSL must not parse");
}
