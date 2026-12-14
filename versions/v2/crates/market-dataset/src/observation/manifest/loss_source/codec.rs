use super::*;
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{Error, SeqAccess, Visitor},
    ser::SerializeTuple,
};
use std::fmt;
use v2_market_observation::{IdentityProvenance, PairIdentity, VenueId};

impl Serialize for ObservationLossSource {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let s = self.source;
        let mut row = serializer.serialize_tuple(9)?;
        row.serialize_element(&s.venue.code())?;
        row.serialize_element(&s.market_family.code())?;
        row.serialize_element(&s.route.code())?;
        row.serialize_element(&s.provenance.code())?;
        row.serialize_element(s.pair.as_str())?;
        row.serialize_element(&s.source_generation)?;
        row.serialize_element(&s.settings_revision)?;
        row.serialize_element(&s.settings_fingerprint)?;
        row.serialize_element(&match self.kind {
            RecordedInputKind::Ordinary => 1_u8,
            RecordedInputKind::RichTrade => 2,
            RecordedInputKind::Quality => 3,
            RecordedInputKind::RouteOnly => 4,
        })?;
        row.end()
    }
}
impl<'de> Deserialize<'de> for ObservationLossSource {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SourceVisitor;
        impl<'de> Visitor<'de> for SourceVisitor {
            type Value = ObservationLossSource;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("nine closed source fields")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let venue = VenueId::from_code(field(&mut seq)?)
                    .map_err(|_| A::Error::custom("unknown loss venue"))?;
                let market = M::from_code(field(&mut seq)?)
                    .map_err(|_| A::Error::custom("unknown loss market"))?;
                let route = R::from_code(field(&mut seq)?)
                    .map_err(|_| A::Error::custom("unknown loss route"))?;
                let provenance = IdentityProvenance::from_code(field(&mut seq)?)
                    .map_err(|_| A::Error::custom("unknown identity provenance"))?;
                let Pair(pair) = field(&mut seq)?;
                let generation = field(&mut seq)?;
                let revision = field(&mut seq)?;
                let fingerprint = field(&mut seq)?;
                let kind = match field::<u8, _>(&mut seq)? {
                    1 => RecordedInputKind::Ordinary,
                    2 => RecordedInputKind::RichTrade,
                    3 => RecordedInputKind::Quality,
                    4 => RecordedInputKind::RouteOnly,
                    _ => return Err(A::Error::custom("unknown loss input kind")),
                };
                if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(A::Error::custom("extra loss source fields"));
                }
                Ok(ObservationLossSource {
                    source: SourceIdentity::new(
                        venue,
                        market,
                        pair,
                        route,
                        provenance,
                        generation,
                        revision,
                        fingerprint,
                    ),
                    kind,
                })
            }
        }
        deserializer.deserialize_tuple(9, SourceVisitor)
    }
}
fn field<'de, T: Deserialize<'de>, A: SeqAccess<'de>>(seq: &mut A) -> Result<T, A::Error> {
    seq.next_element()?
        .ok_or_else(|| A::Error::custom("missing loss source field"))
}
struct Pair(PairIdentity);
impl<'de> Deserialize<'de> for Pair {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PairVisitor;
        impl Visitor<'_> for PairVisitor {
            type Value = Pair;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("bounded pair identity")
            }
            fn visit_str<E: Error>(self, value: &str) -> Result<Pair, E> {
                PairIdentity::new(value)
                    .map(Pair)
                    .map_err(|_| E::custom("invalid loss pair"))
            }
        }
        deserializer.deserialize_str(PairVisitor)
    }
}
