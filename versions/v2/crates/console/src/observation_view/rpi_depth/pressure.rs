#[derive(Clone, Copy)]
pub(crate) struct IngressPressureView {
    pub(crate) item_capacity: usize,
    pub(crate) depth: usize,
    pub(crate) item_high_water: usize,
    pub(crate) byte_capacity: usize,
    pub(crate) bytes: usize,
    pub(crate) byte_high_water: usize,
    pub(crate) drops: u64,
    pub(crate) loss_boundaries: usize,
    pub(crate) lineage_overflow: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct RecorderPressureView {
    pub(crate) available: bool,
    pub(crate) item_capacity: usize,
    pub(crate) depth: usize,
    pub(crate) item_high_water: usize,
    pub(crate) byte_capacity: usize,
    pub(crate) bytes: usize,
    pub(crate) byte_high_water: usize,
    pub(crate) drops: u64,
    pub(crate) lineage_overflow: u64,
    pub(crate) segments: u64,
    pub(crate) records: u64,
}

pub(crate) struct OperationalView {
    pub(crate) observed_cadence_us: Option<u64>,
    pub(crate) best_bid_ticks: Option<i64>,
    pub(crate) best_ask_ticks: Option<i64>,
    pub(crate) ingress: IngressPressureView,
    pub(crate) recorder_enabled: bool,
    pub(crate) recorder: Option<RecorderPressureView>,
    versioned: bool,
}

pub(super) fn parse(fields: &[&str]) -> Result<OperationalView, String> {
    if fields[0] == "r" {
        return Ok(OperationalView::legacy());
    }
    let ingress = IngressPressureView {
        item_capacity: number(fields, 34)?,
        depth: number(fields, 35)?,
        item_high_water: number(fields, 36)?,
        byte_capacity: number(fields, 37)?,
        bytes: number(fields, 38)?,
        byte_high_water: number(fields, 39)?,
        drops: number(fields, 40)?,
        loss_boundaries: number(fields, 41)?,
        lineage_overflow: number(fields, 42)?,
    };
    validate_pressure(
        ingress.item_capacity,
        ingress.depth,
        ingress.item_high_water,
        ingress.byte_capacity,
        ingress.bytes,
        ingress.byte_high_water,
        "ingress",
    )?;
    let recorder_enabled = flag(fields, 43, "recorder enabled")?;
    let recorder_present = flag(fields, 44, "recorder presence")?;
    let recorder = if recorder_present {
        if !recorder_enabled {
            return Err("disabled RPI recorder carries pressure".to_owned());
        }
        let value = RecorderPressureView {
            available: flag(fields, 45, "recorder availability")?,
            item_capacity: number(fields, 46)?,
            depth: number(fields, 47)?,
            item_high_water: number(fields, 48)?,
            byte_capacity: number(fields, 49)?,
            bytes: number(fields, 50)?,
            byte_high_water: number(fields, 51)?,
            drops: number(fields, 52)?,
            lineage_overflow: number(fields, 53)?,
            segments: number(fields, 54)?,
            records: number(fields, 55)?,
        };
        validate_pressure(
            value.item_capacity,
            value.depth,
            value.item_high_water,
            value.byte_capacity,
            value.bytes,
            value.byte_high_water,
            "recorder",
        )?;
        Some(value)
    } else {
        if fields[45..=55].iter().any(|value| *value != "0") {
            return Err("absent RPI recorder carries pressure".to_owned());
        }
        None
    };
    Ok(OperationalView {
        observed_cadence_us: optional_u64(fields, 28, 29, "observed cadence")?,
        best_bid_ticks: optional_i64(fields, 30, 31, "best bid")?,
        best_ask_ticks: optional_i64(fields, 32, 33, "best ask")?,
        ingress,
        recorder_enabled,
        recorder,
        versioned: true,
    })
}

impl OperationalView {
    fn legacy() -> Self {
        Self {
            observed_cadence_us: None,
            best_bid_ticks: None,
            best_ask_ticks: None,
            ingress: IngressPressureView {
                item_capacity: 0,
                depth: 0,
                item_high_water: 0,
                byte_capacity: 0,
                bytes: 0,
                byte_high_water: 0,
                drops: 0,
                loss_boundaries: 0,
                lineage_overflow: 0,
            },
            recorder_enabled: false,
            recorder: None,
            versioned: false,
        }
    }

    pub(super) fn summary(&self, compact: bool) -> String {
        if !self.versioned {
            return "operational=v1-absent".to_owned();
        }
        let cadence = display_optional(self.observed_cadence_us);
        let bid = display_optional(self.best_bid_ticks);
        let ask = display_optional(self.best_ask_ticks);
        if compact {
            format!("cad={cadence} top={bid}/{ask}")
        } else {
            format!("cadence(us)={cadence} best(ticks)={bid}/{ask}")
        }
    }

    pub(super) fn pressure_row(&self, compact: bool) -> Option<String> {
        if !self.versioned {
            return None;
        }
        let ingress = &self.ingress;
        let recorder = self.recorder.map_or_else(
            || {
                if self.recorder_enabled {
                    "recorder STARTING".to_owned()
                } else {
                    "recorder OFF".to_owned()
                }
            },
            |value| {
                let state = if value.available { "READY" } else { "DEGRADED" };
                format!(
                    "recorder {state} items={}/{} hwm={} bytes={}/{} hwm={} drops={} lineage={} segments={} records={}",
                    value.depth,
                    value.item_capacity,
                    value.item_high_water,
                    value.bytes,
                    value.byte_capacity,
                    value.byte_high_water,
                    value.drops,
                    value.lineage_overflow,
                    value.segments,
                    value.records,
                )
            },
        );
        if compact {
            let (recorder_depth, recorder_capacity, recorder_records) =
                self.recorder.map_or((0, 0, 0), |value| {
                    (value.depth, value.item_capacity, value.records)
                });
            Some(format!(
                " in={}/{} bytes={}/{} drop={} · rec={}/{} records={}",
                ingress.depth,
                ingress.item_capacity,
                ingress.bytes,
                ingress.byte_capacity,
                ingress.drops,
                recorder_depth,
                recorder_capacity,
                recorder_records,
            ))
        } else {
            Some(format!(
                " RPI pressure    ingress items={}/{} hwm={} bytes={}/{} hwm={} drops={} loss={} lineage={} · {recorder}",
                ingress.depth,
                ingress.item_capacity,
                ingress.item_high_water,
                ingress.bytes,
                ingress.byte_capacity,
                ingress.byte_high_water,
                ingress.drops,
                ingress.loss_boundaries,
                ingress.lineage_overflow,
            ))
        }
    }
}

fn validate_pressure(
    item_capacity: usize,
    depth: usize,
    item_high_water: usize,
    byte_capacity: usize,
    bytes: usize,
    byte_high_water: usize,
    label: &str,
) -> Result<(), String> {
    if item_capacity == 0
        || byte_capacity == 0
        || depth > item_high_water
        || item_high_water > item_capacity
        || bytes > byte_high_water
        || byte_high_water > byte_capacity
    {
        Err(format!("invalid RPI {label} pressure"))
    } else {
        Ok(())
    }
}

fn optional_u64(
    fields: &[&str],
    present: usize,
    value: usize,
    label: &str,
) -> Result<Option<u64>, String> {
    optional_field(fields, present, value, label)
}

fn optional_i64(
    fields: &[&str],
    present: usize,
    value: usize,
    label: &str,
) -> Result<Option<i64>, String> {
    let result = optional_field(fields, present, value, label)?;
    if result.is_some_and(|value| value <= 0) {
        Err(format!("invalid RPI {label}"))
    } else {
        Ok(result)
    }
}

fn optional_field<T: std::str::FromStr + Default + PartialEq>(
    fields: &[&str],
    present: usize,
    value: usize,
    label: &str,
) -> Result<Option<T>, String> {
    let value = number(fields, value)?;
    match (flag(fields, present, label)?, value) {
        (true, value) => Ok(Some(value)),
        (false, value) if value == T::default() => Ok(None),
        (false, _) => Err(format!("absent RPI {label} carries a value")),
    }
}

fn display_optional<T: ToString>(value: Option<T>) -> String {
    value.map_or_else(|| "none".to_owned(), |value| value.to_string())
}

fn flag(fields: &[&str], index: usize, label: &str) -> Result<bool, String> {
    match fields.get(index).copied() {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => Err(format!("invalid RPI {label}")),
    }
}

fn number<T: std::str::FromStr>(fields: &[&str], index: usize) -> Result<T, String> {
    fields
        .get(index)
        .ok_or("missing RPI operational field")?
        .parse()
        .map_err(|_| "invalid RPI operational number".to_owned())
}
