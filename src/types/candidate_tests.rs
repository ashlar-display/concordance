use super::*;
use display_types::VideoMode;

#[test]
fn new_matches_struct_literal() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let via_new = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let via_literal = CandidateConfig {
        mode: &mode,
        declarations: crate::Declarations::of(&mode),
        color_encoding: ColorFormat::Rgb444,
        bit_depth: ColorBitDepth::Depth8,
        frl_rate: HdmiForumFrl::NotSupported,
        dsc_enabled: false,
    };
    assert_eq!(via_new, via_literal);
}

/// A serialized candidate lists its declarations as modes.
#[cfg(feature = "serde")]
#[test]
fn declarations_serialize_as_a_list_of_modes() {
    let mode = VideoMode::new(1920, 1080, 60u16, false);
    let candidate = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        HdmiForumFrl::NotSupported,
        false,
    );
    let json = serde_json::to_value(&candidate).unwrap();
    assert_eq!(json["declarations"], serde_json::json!([json["mode"]]));
}
