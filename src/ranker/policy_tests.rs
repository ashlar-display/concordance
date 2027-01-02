use super::*;
use alloc::format;
use alloc::string::String;
use serde::de::value::U32Deserializer;
use serde::de::{DeserializeSeed, EnumAccess, Error as _, SeqAccess, VariantAccess, Visitor};

/// A policy serialized before `frl_marginal`/`frl_unverified` existed still
/// deserializes, with the default policy's values for them.
#[test]
fn policy_without_frl_fields_deserializes_with_defaults() {
    let json = r#"{"prefer_native_resolution":true,"prefer_color_fidelity":false,"prefer_high_refresh":true,"penalize_dsc":false}"#;
    let p: NegotiationPolicy = serde_json::from_str(json).unwrap();
    assert!(p.prefer_high_refresh);
    assert_eq!(p.frl_marginal, FrlCandidateHandling::Deprioritize);
    assert_eq!(p.frl_unverified, FrlCandidateHandling::Keep);
}

/// A policy serialized before the ordering settings existed keeps the order it was saved
/// with.
#[test]
fn policy_without_ordering_settings_deserializes_with_defaults() {
    let json = r#"{"prefer_native_resolution":true,"prefer_color_fidelity":false,"prefer_high_refresh":true,"penalize_dsc":false}"#;
    let p: NegotiationPolicy = serde_json::from_str(json).unwrap();
    assert_eq!(p.native_size, NativeSize::LargestAccepted);
    assert_eq!(p.fidelity_order, FidelityOrder::DepthFirst);
    assert!(!p.prefer_preferred_refresh);
    assert_eq!(p.dsc_order, DscOrder::CompeteWhenVerified);
    assert!(!p.trust_unverified_dsc);
    assert!(!p.prefer_vrr);
    assert_eq!(p.hdr_depth_floor, 10);
}

#[test]
fn a_policy_reads_back() {
    for policy in [
        NegotiationPolicy::BEST_QUALITY,
        NegotiationPolicy {
            trust_unverified_dsc: true,
            ..NegotiationPolicy::POWER_SAVING
        },
    ] {
        let json = serde_json::to_string(&policy).unwrap();
        assert_eq!(
            serde_json::from_str::<NegotiationPolicy>(&json).unwrap(),
            policy
        );
    }
}

/// The six fields 0.6.0 wrote are all taken; a name it did not write and this release does
/// not have is refused.
#[test]
fn a_policy_takes_the_names_of_0_6_0_and_no_unknown_one() {
    let saved = r#"{"prefer_native_resolution":true,"prefer_color_fidelity":true,"prefer_high_refresh":false,"penalize_dsc":true,"frl_marginal":"Keep","frl_unverified":"Deprioritize"}"#;
    let read: NegotiationPolicy = serde_json::from_str(saved).unwrap();
    assert_eq!(read.frl_marginal, FrlCandidateHandling::Keep);
    assert_eq!(read.frl_unverified, FrlCandidateHandling::Deprioritize);

    let mistyped = saved.replace("frl_marginal", "frl_margnal");
    assert!(serde_json::from_str::<NegotiationPolicy>(&mistyped).is_err());
    let not_a_bool = saved.replace(r#""penalize_dsc":true"#, r#""penalize_dsc":1"#);
    assert!(serde_json::from_str::<NegotiationPolicy>(&not_a_bool).is_err());
    let written = serde_json::to_string(&read).unwrap();
    assert!(!written.contains("penalize_dsc"), "{written}");
}

/// `dsc_order` wins where it is stated; else `penalize_dsc: false` competes, and `true` or
/// nothing puts uncompressed first.
#[test]
fn an_old_penalize_dsc_gives_the_order_it_stood_for() {
    use DscOrder::{CompeteWhenVerified, UncompressedFirst};
    for (dsc_order, penalize_dsc, read_as) in [
        (None, None, UncompressedFirst),
        (None, Some("true"), UncompressedFirst),
        (None, Some("false"), CompeteWhenVerified),
        (Some(CompeteWhenVerified), None, CompeteWhenVerified),
        (Some(CompeteWhenVerified), Some("true"), CompeteWhenVerified),
        (
            Some(CompeteWhenVerified),
            Some("false"),
            CompeteWhenVerified,
        ),
        (Some(UncompressedFirst), None, UncompressedFirst),
        (Some(UncompressedFirst), Some("true"), UncompressedFirst),
        (Some(UncompressedFirst), Some("false"), UncompressedFirst),
    ] {
        let mut json = String::from(
            r#"{"prefer_native_resolution":true,"prefer_color_fidelity":true,"prefer_high_refresh":false"#,
        );
        if let Some(order) = dsc_order {
            json += &format!(r#","dsc_order":"{order:?}""#);
        }
        if let Some(penalize) = penalize_dsc {
            json += &format!(r#","penalize_dsc":{penalize}"#);
        }
        json += "}";
        let read: NegotiationPolicy = serde_json::from_str(&json).unwrap();
        assert_eq!(read.dsc_order, read_as, "{json}");
    }
}

/// The three presets as 0.6.0 wrote them.
#[test]
fn the_presets_of_0_6_0_are_read() {
    for (saved, fidelity, refresh, order) in [
        (
            r#"{"prefer_native_resolution":true,"prefer_color_fidelity":true,"prefer_high_refresh":false,"penalize_dsc":true,"frl_marginal":"Deprioritize","frl_unverified":"Keep"}"#,
            true,
            false,
            DscOrder::UncompressedFirst,
        ),
        (
            r#"{"prefer_native_resolution":true,"prefer_color_fidelity":false,"prefer_high_refresh":true,"penalize_dsc":false,"frl_marginal":"Deprioritize","frl_unverified":"Keep"}"#,
            false,
            true,
            DscOrder::CompeteWhenVerified,
        ),
        (
            r#"{"prefer_native_resolution":true,"prefer_color_fidelity":false,"prefer_high_refresh":false,"penalize_dsc":true,"frl_marginal":"Deprioritize","frl_unverified":"Keep"}"#,
            false,
            false,
            DscOrder::UncompressedFirst,
        ),
    ] {
        let read: NegotiationPolicy = serde_json::from_str(saved).unwrap();
        assert_eq!(
            read,
            NegotiationPolicy {
                prefer_native_resolution: true,
                prefer_color_fidelity: fidelity,
                prefer_high_refresh: refresh,
                dsc_order: order,
                trust_unverified_dsc: false,
                frl_marginal: FrlCandidateHandling::Deprioritize,
                frl_unverified: FrlCandidateHandling::Keep,
                native_size: NativeSize::LargestAccepted,
                prefer_preferred_refresh: false,
                prefer_vrr: false,
                hdr_depth_floor: 10,
                fidelity_order: FidelityOrder::DepthFirst,
            }
        );
    }
}

/// A value of a format that is not human-readable and names no fields: the values of the
/// fields, one after another.
#[derive(Debug)]
enum Value {
    Bool(bool),
    Byte(u8),
    Variant(u32),
}

struct Positional<'a>(core::slice::Iter<'a, Value>);

impl<'de> serde::Deserializer<'de> for &mut Positional<'_> {
    type Error = serde::de::value::Error;

    fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
        Err(serde::de::value::Error::custom(
            "the format says nothing of its values",
        ))
    }

    fn is_human_readable(&self) -> bool {
        false
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.0.next() {
            Some(&Value::Bool(value)) => visitor.visit_bool(value),
            other => Err(serde::de::value::Error::custom(format!(
                "a bool, not {other:?}"
            ))),
        }
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.0.next() {
            Some(&Value::Byte(value)) => visitor.visit_u8(value),
            other => Err(serde::de::value::Error::custom(format!(
                "a byte, not {other:?}"
            ))),
        }
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_enum(self)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_seq(Fields {
            from: self,
            left: fields.len(),
        })
    }

    serde::forward_to_deserialize_any! {
        i8 i16 i32 i64 u16 u32 u64 f32 f64 char str string bytes byte_buf option unit
        unit_struct newtype_struct seq tuple tuple_struct map identifier ignored_any
    }
}

/// As many elements as the struct has fields, whether or not each takes a value.
struct Fields<'a, 'b> {
    from: &'a mut Positional<'b>,
    left: usize,
}

impl<'de> SeqAccess<'de> for Fields<'_, '_> {
    type Error = serde::de::value::Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Self::Error> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        seed.deserialize(&mut *self.from).map(Some)
    }
}

impl<'de> EnumAccess<'de> for &mut Positional<'_> {
    type Error = serde::de::value::Error;
    type Variant = Self;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self), Self::Error> {
        let Some(&Value::Variant(index)) = self.0.next() else {
            return Err(serde::de::value::Error::custom("a variant"));
        };
        let value = seed.deserialize(U32Deserializer::<Self::Error>::new(index))?;
        Ok((value, self))
    }
}

impl<'de> VariantAccess<'de> for &mut Positional<'_> {
    type Error = serde::de::value::Error;

    fn unit_variant(self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, _: T) -> Result<T::Value, Self::Error> {
        Err(serde::de::value::Error::custom("unit variants only"))
    }

    fn tuple_variant<V: Visitor<'de>>(self, _: usize, _: V) -> Result<V::Value, Self::Error> {
        Err(serde::de::value::Error::custom("unit variants only"))
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _: &'static [&'static str],
        _: V,
    ) -> Result<V::Value, Self::Error> {
        Err(serde::de::value::Error::custom("unit variants only"))
    }
}

/// A positional format reads back what this release writes: every field in order, and
/// nothing for the setting that is gone.
#[test]
fn a_positional_format_reads_a_policy_back() {
    use Value::{Bool, Byte, Variant};
    let written = [
        Bool(true),
        Bool(false),
        Bool(true),
        Variant(0), // CompeteWhenVerified
        Bool(true),
        Variant(0), // Keep
        Variant(1), // Deprioritize
        Variant(2), // Preferred
        Bool(true),
        Bool(true),
        Byte(12),
        Variant(1), // DepthFirst
    ];
    let mut format = Positional(written.iter());
    let read = <NegotiationPolicy as serde::Deserialize>::deserialize(&mut format).unwrap();
    assert_eq!(
        read,
        NegotiationPolicy {
            prefer_native_resolution: true,
            prefer_color_fidelity: false,
            prefer_high_refresh: true,
            dsc_order: DscOrder::CompeteWhenVerified,
            trust_unverified_dsc: true,
            frl_marginal: FrlCandidateHandling::Keep,
            frl_unverified: FrlCandidateHandling::Deprioritize,
            native_size: NativeSize::Preferred,
            prefer_preferred_refresh: true,
            prefer_vrr: true,
            hdr_depth_floor: 12,
            fidelity_order: FidelityOrder::DepthFirst,
        }
    );
    assert_eq!(format.0.len(), 0);
}
