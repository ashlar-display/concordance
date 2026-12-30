use display_types::{Eotf, PictureAspect, PixelRepetition, SignalColorimetry, SignalRange};

use super::SignalRequest;
use crate::types::sink::hdmi_sink;
use crate::types::{CableCapabilities, Inputs, SourceCapabilities};

#[test]
fn a_new_request_asks_for_nothing() {
    let request = SignalRequest::new();
    assert_eq!(request.range, None);
    assert_eq!(request.picture_aspect, None);
    assert_eq!(request.pixel_repetition, None);
    assert_eq!(request.transfer, Eotf::TraditionalGammaSdr);
    assert_eq!(request.colorimetry, SignalColorimetry::Standard);
    assert!(!request.allm);
    assert!(!request.vrr);
    assert_eq!(request, SignalRequest::default());
}

#[test]
fn each_with_method_sets_its_own_field() {
    let new = SignalRequest::new();

    let mut expected = new;
    expected.range = Some(SignalRange::Limited);
    let limited = new.with_range(Some(SignalRange::Limited));
    assert_eq!(limited, expected);
    assert_eq!(limited.with_range(None), new);

    let mut expected = new;
    expected.picture_aspect = Some(PictureAspect::R4_3);
    let narrow = new.with_picture_aspect(Some(PictureAspect::R4_3));
    assert_eq!(narrow, expected);
    assert_eq!(narrow.with_picture_aspect(None), new);

    let mut expected = new;
    expected.pixel_repetition = PixelRepetition::new(3);
    let repeated = new.with_pixel_repetition(PixelRepetition::new(3));
    assert_eq!(repeated, expected);
    assert_eq!(repeated.with_pixel_repetition(None), new);

    let mut expected = new;
    expected.transfer = Eotf::Pq;
    let pq = new.with_transfer(Eotf::Pq);
    assert_eq!(pq, expected);
    assert_eq!(pq.with_transfer(Eotf::TraditionalGammaSdr), new);

    let mut expected = new;
    expected.colorimetry = SignalColorimetry::OpRgb;
    let wide = new.with_colorimetry(SignalColorimetry::OpRgb);
    assert_eq!(wide, expected);
    assert_eq!(wide.with_colorimetry(SignalColorimetry::Standard), new);

    let mut expected = new;
    expected.allm = true;
    let low_latency = new.with_allm(true);
    assert_eq!(low_latency, expected);
    assert_eq!(low_latency.with_allm(false), new);

    let mut expected = new;
    expected.vrr = true;
    let variable = new.with_vrr(true);
    assert_eq!(variable, expected);
    assert_eq!(variable.with_vrr(false), new);
}

#[test]
fn inputs_ask_for_nothing_until_told_to() {
    let sink = hdmi_sink();
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::default();
    let inputs = Inputs::new(&sink, &source, &cable);
    assert_eq!(*inputs.request, SignalRequest::new());

    let request = SignalRequest::new().with_range(Some(SignalRange::Full));
    let asked = inputs.with_request(&request);
    assert_eq!(*asked.request, request);
    assert_eq!(asked.rules, inputs.rules);
}

#[cfg(feature = "serde")]
#[test]
fn an_absent_field_asks_for_nothing() {
    let request: SignalRequest = serde_json::from_str("{}").unwrap();
    assert_eq!(request, SignalRequest::new());
    let request: SignalRequest = serde_json::from_str(r#"{"range":"Full"}"#).unwrap();
    assert_eq!(
        request,
        SignalRequest::new().with_range(Some(SignalRange::Full))
    );
    let asked = SignalRequest::new()
        .with_range(Some(SignalRange::Limited))
        .with_picture_aspect(Some(PictureAspect::R64_27))
        .with_pixel_repetition(PixelRepetition::new(1))
        .with_transfer(Eotf::Hlg)
        .with_colorimetry(SignalColorimetry::Bt2020ConstantLuminance)
        .with_allm(true)
        .with_vrr(true);
    let json = serde_json::to_string(&asked).unwrap();
    assert_eq!(serde_json::from_str::<SignalRequest>(&json).unwrap(), asked);
}
