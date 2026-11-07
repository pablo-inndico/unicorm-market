use v2_runtime_core::UnixMicros;

/// Validation failure for typed observation identities.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdentityError {
    UnknownCode,
    InvalidPair,
    NonCausalTime,
    ZeroWindow,
}

macro_rules! closed_code_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $code:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub enum $name { $($variant),+ }

        impl $name {
            /// Every supported value in stable code order.
            pub const ALL: [Self; closed_code_enum!(@count $($variant),+)] = [$(Self::$variant),+];

            /// Stable persistence and wire code.
            #[must_use]
            pub const fn code(self) -> u16 {
                match self { $(Self::$variant => $code),+ }
            }

            /// Decodes a stable code and rejects unknown future values.
            pub const fn from_code(code: u16) -> Result<Self, IdentityError> {
                match code {
                    $($code => Ok(Self::$variant),)+
                    _ => Err(IdentityError::UnknownCode),
                }
            }
        }
    };
    (@count $($item:ident),+) => { <[()]>::len(&[$(closed_code_enum!(@unit $item)),+]) };
    (@unit $item:ident) => { () };
}

closed_code_enum! {
    /// Closed provenance class; no class is inferred from a payload name.
    DataClass {
        DirectMarketEvent = 1,
        ProviderAggregateSample = 2,
        V2DerivedMetric = 3,
        QualityMetadata = 4,
    }
}

closed_code_enum! {
    /// Independently degradable observation ownership family.
    ObservationFamily {
        ExecutedTrade = 1,
        RpiDepth = 2,
        ReferencePrice = 3,
        ForcedLiquidation = 4,
        CurrentOpenInterest = 5,
        HistoricalOpenInterest = 6,
        GlobalAccountRatio = 7,
        TopTraderAccountRatio = 8,
        TopTraderPositionRatio = 9,
        DerivedMetric = 10,
        FundingPolicy = 11,
        ProviderBasis = 12,
    }
}

closed_code_enum! {
    /// How the market identity was established at the adapter boundary.
    IdentityProvenance {
        RouteConfigured = 1,
        PayloadVerified = 2,
        CompatibilityRoute = 3,
    }
}

closed_code_enum! {
    /// Known semantic limitations that survive persistence and replay.
    LimitationCode {
        PayloadIdentityMissing = 1,
        PartialProviderCoverage = 2,
        MissingNonRpiQuantity = 3,
        CredentialUnavailable = 4,
        RateLimited = 5,
        StaleInput = 6,
        ExcessiveJoinSkew = 7,
        SequenceGap = 8,
        AdmissionLoss = 9,
        RecorderLoss = 10,
        UnsupportedRoute = 11,
        InvalidProviderValue = 12,
        ZeroDenominator = 13,
        ReducerCapacityLoss = 14,
        ArithmeticOverflow = 15,
        ProviderAggregatedExecution = 16,
        ProviderNotReported = 17,
        ProvisionalProviderPeriod = 18,
        ProviderPeriodOutsideRetention = 19,
        NotComparablePeriod = 20,
        SourceUnavailable = 21,
        SourceStartFailed = 22,
        SourceSaturated = 23,
        ProviderUnitNotExplicit = 24,
        DatasetOnly = 25,
        LateArrival = 26,
        RecordingDisabled = 27,
        BaseCaptureUnavailable = 28,
        RecorderSaturated = 29,
        MissingReferencePrice = 30,
        LateSample = 31,
    }
}

closed_code_enum! {
    /// Venue owning the observation route.
    VenueId { Binance = 1 }
}

closed_code_enum! {
    /// Exchange market family; Spot, USD-M, and COIN-M never alias.
    MarketFamily {
        Spot = 1,
        UsdM = 2,
        CoinM = 3,
    }
}

closed_code_enum! {
    /// Typed provider route identity, independent of payload strings.
    SourceRoute {
        FuturesPublicTrade = 1,
        SpotPublicTrade = 2,
        NormalDepth = 3,
        RpiDepth = 4,
        MarkPrice = 5,
        ForcedLiquidation = 6,
        CurrentOpenInterest = 7,
        HistoricalOpenInterest = 8,
        FundingPolicy = 9,
        ProviderBasis = 10,
        GlobalAccountRatio = 11,
        TopTraderAccountRatio = 12,
        TopTraderPositionRatio = 13,
    }
}

/// Validated uppercase provider pair identity with no heap allocation.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PairIdentity {
    bytes: [u8; 24],
    len: u8,
}

impl PairIdentity {
    pub fn new(value: &str) -> Result<Self, IdentityError> {
        if !(5..=24).contains(&value.len())
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        {
            return Err(IdentityError::InvalidPair);
        }
        let mut bytes = [0; 24];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Ok(Self {
            bytes,
            len: value.len() as u8,
        })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)])
            .expect("pair validation accepts only ASCII")
    }
}

/// Fixed-size limitation bitset used on the non-blocking handoff path.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LimitationSet(u64);

impl LimitationSet {
    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    #[must_use]
    pub fn from_codes(values: impl IntoIterator<Item = LimitationCode>) -> Self {
        values.into_iter().fold(Self::default(), |mut set, value| {
            set.0 |= 1_u64 << (value.code() - 1);
            set
        })
    }

    #[must_use]
    pub const fn contains(self, value: LimitationCode) -> bool {
        self.0 & (1_u64 << (value.code() - 1)) != 0
    }

    #[must_use]
    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn insert(&mut self, value: LimitationCode) {
        self.0 |= 1_u64 << (value.code() - 1);
    }

    /// Returns every active limitation in stable code order.
    pub fn iter(self) -> impl Iterator<Item = LimitationCode> {
        LimitationCode::ALL
            .into_iter()
            .filter(move |code| self.contains(*code))
    }
}

/// Route-authoritative source identity with complete Settings provenance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceIdentity {
    pub venue: VenueId,
    pub market_family: MarketFamily,
    pub pair: PairIdentity,
    pub route: SourceRoute,
    pub provenance: IdentityProvenance,
    pub source_generation: u64,
    pub settings_revision: u64,
    pub settings_fingerprint: u64,
}

impl SourceIdentity {
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        venue: VenueId,
        market_family: MarketFamily,
        pair: PairIdentity,
        route: SourceRoute,
        provenance: IdentityProvenance,
        source_generation: u64,
        settings_revision: u64,
        settings_fingerprint: u64,
    ) -> Self {
        Self {
            venue,
            market_family,
            pair,
            route,
            provenance,
            source_generation,
            settings_revision,
            settings_fingerprint,
        }
    }
}

/// One causally timestamped provider event or sampled response.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProviderSampleIdentity {
    pub source: SourceIdentity,
    pub provider_sequence: u64,
    pub event_time_us: UnixMicros,
    pub receive_time_us: UnixMicros,
}

impl ProviderSampleIdentity {
    pub fn new(
        source: SourceIdentity,
        provider_sequence: u64,
        event_time_us: UnixMicros,
        receive_time_us: UnixMicros,
    ) -> Result<Self, IdentityError> {
        if receive_time_us < event_time_us {
            return Err(IdentityError::NonCausalTime);
        }
        Ok(Self {
            source,
            provider_sequence,
            event_time_us,
            receive_time_us,
        })
    }

    #[must_use]
    pub const fn receive_lag_us(&self) -> u64 {
        self.receive_time_us - self.event_time_us
    }
}
