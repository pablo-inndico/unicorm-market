//! Bound list allocation DURING decode, rather than after an unbounded Vec allocation.
use serde::{
    Deserialize, Deserializer,
    de::{Error, SeqAccess, Visitor},
};
use std::{fmt, marker::PhantomData};
fn list<'de, D: Deserializer<'de>, T: Deserialize<'de>, const N: usize>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    struct Bounded<T, const N: usize>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for Bounded<T, N> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            write!(f, "at most {N} artifact entries")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut values = Vec::with_capacity(N);
            while let Some(value) = seq.next_element()? {
                if values.len() == N {
                    return Err(A::Error::custom("artifact list capacity exceeded"));
                }
                values.push(value);
            }
            Ok(values)
        }
    }
    d.deserialize_seq(Bounded::<T, N>(PhantomData))
}
pub(crate) fn fields<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<crate::wire::Field>, D::Error> {
    list::<D, _, 6>(d)
}
pub(crate) fn coefficients<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Vec<v2_analysis_contracts::ModelCoefficient>, D::Error> {
    list::<D, _, 6>(d)
}
pub(crate) fn residuals<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Vec<v2_runtime_core::BasisPoints>, D::Error> {
    list::<D, _, 4096>(d)
}
