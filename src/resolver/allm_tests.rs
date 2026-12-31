use display_types::cea861::{ForumBlocks, HdmiForumFrl, HdmiForumSinkCap, vic_to_mode};
use display_types::{ColorBitDepth, ColorFormat, LinkMode, SinkInterface};

use super::*;
use crate::resolver::tests::Recorded;
use crate::resolver::{ConfigResolver, DefaultResolver};
use crate::types::sink::hdmi_sink;
use crate::types::{
    CableCapabilities, CandidateConfig, ForumFacts, SignalRequest, SourceCapabilities,
};

/// Whether the configuration for a sink of this interface and these facts asks for ALLM when
/// `asked`; checks the warning and the step against it.
fn allm(interface: SinkInterface, forum: Option<ForumFacts>, asked: bool) -> bool {
    let mut sink = hdmi_sink().with_forum(forum);
    sink.interface = interface;
    let source = SourceCapabilities::default();
    let cable = CableCapabilities::unconstrained();
    let mode = vic_to_mode(1).unwrap();
    let candidate = CandidateConfig::new(
        &mode,
        ColorFormat::Rgb444,
        ColorBitDepth::Depth8,
        LinkMode::Tmds,
    );
    let request = SignalRequest::new().with_allm(asked);
    let mut record = Recorded::default();
    let config = DefaultResolver::<Warning>::new().resolve(
        Inputs::new(&sink, &source, &cable).with_request(&request),
        &candidate,
        candidate.declarations,
        &mut record,
    );
    if !asked {
        assert!(record.warnings.is_empty() && record.derived.is_empty());
    } else if config.allm {
        assert!(record.warnings.is_empty());
        assert_eq!(
            record.derived,
            [Derived::Allm {
                value: true,
                reason: AllmReason::Requested
            }]
        );
    } else {
        assert!(matches!(record.warnings[..], [Warning::AllmNotDeclared]));
        assert_eq!(
            record.derived,
            [Derived::Allm {
                value: false,
                reason: AllmReason::Refused
            }]
        );
    }
    config.allm
}

fn block(allm: bool) -> HdmiForumSinkCap {
    let mut block = HdmiForumSinkCap::new(
        1,
        0,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        HdmiForumFrl::NotSupported,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        None,
        None,
        None,
    );
    block.allm = allm;
    block
}

/// ALLM from each Forum block under each choice of the blocks that count.
#[test]
fn allm_is_read_from_the_blocks_that_count() {
    let (yes, no) = (block(true), block(false));
    // HF-SCDB, HF-VSDB, then what Merge, PreferScdb and PreferVsdb give.
    for (scdb, vsdb, expected) in [
        (Some(&yes), None, [true; 3]),
        (None, Some(&yes), [true; 3]),
        (Some(&no), None, [false; 3]),
        (None, Some(&no), [false; 3]),
        (Some(&yes), Some(&no), [true, true, false]),
        (Some(&no), Some(&yes), [true, false, true]),
        (Some(&yes), Some(&yes), [true; 3]),
        (Some(&no), Some(&no), [false; 3]),
    ] {
        let rules = [
            ForumBlocks::Merge,
            ForumBlocks::PreferScdb,
            ForumBlocks::PreferVsdb,
        ];
        for (rule, expected) in rules.into_iter().zip(expected) {
            let forum = ForumFacts::from_blocks(scdb, vsdb, rule);
            let found = allm(SinkInterface::Hdmi, forum, true);
            assert_eq!(found, expected, "{scdb:?} {vsdb:?} {rule:?}");
        }
    }
}

#[test]
fn allm_is_off_unless_asked_for_and_declared_by_an_hdmi_sink() {
    let declaring = ForumFacts::from_blocks(None, Some(&block(true)), ForumBlocks::Merge);
    assert!(allm(SinkInterface::Hdmi, declaring, true));
    assert!(!allm(SinkInterface::Hdmi, declaring, false));
    assert!(!allm(SinkInterface::Hdmi, None, true));
    assert!(!allm(SinkInterface::Hdmi, None, false));
    assert!(!allm(SinkInterface::Dvi, declaring, true));
    assert!(!allm(SinkInterface::Dvi, declaring, false));
}
