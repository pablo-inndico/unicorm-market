//! The day the conviction and the activity compare against, as a text
//! file a restart resumes from. Each sample keeps its exchange time, so
//! a resumed day drops what fell out of its window by itself: a restart
//! after an hour keeps the other twenty-three.
//!
//! Format, one line each: `unicorm-day-memory/1`, then `r <name> <series>`
//! for each reading, `s <series>` for the conviction sizes and
//! `a <series>` for the activity's sigma, where `<series>` is
//! `at:value` pairs joined by `,`.

/// Samples of one series, oldest first: (exchange time, value).
pub type Samples = Vec<(u64, f64)>;

const HEADER: &str = "unicorm-day-memory/1";

/// Everything the day of a run remembers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DayMemory {
    pub readings: Vec<(String, Samples)>,
    pub sizes: Samples,
    pub sigma: Samples,
}

fn series(samples: &Samples) -> String {
    samples
        .iter()
        .map(|(at, value)| format!("{at}:{value}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn parse(text: &str) -> Option<Samples> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    text.split(',')
        .map(|pair| {
            let (at, value) = pair.split_once(':')?;
            let value: f64 = value.parse().ok()?;
            value.is_finite().then_some(())?;
            Some((at.parse().ok()?, value))
        })
        .collect()
}

impl DayMemory {
    /// The memory as text.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut text = format!("{HEADER}\n");
        for (name, samples) in &self.readings {
            text.push_str(&format!("r {name} {}\n", series(samples)));
        }
        text.push_str(&format!("s {}\n", series(&self.sizes)));
        text.push_str(&format!("a {}\n", series(&self.sigma)));
        text
    }

    /// The memory of `text`; `None` when any line does not read.
    #[must_use]
    pub fn decode(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        (lines.next()? == HEADER).then_some(())?;
        let mut memory = Self::default();
        for line in lines {
            let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
            match kind {
                "r" => {
                    let (name, samples) = rest.split_once(' ').unwrap_or((rest, ""));
                    memory.readings.push((name.to_owned(), parse(samples)?));
                }
                "s" => memory.sizes = parse(rest)?,
                "a" => memory.sigma = parse(rest)?,
                _ => return None,
            }
        }
        Some(memory)
    }
}

#[cfg(test)]
mod spec {
    use super::DayMemory;

    #[test]
    fn the_memory_reads_back_as_it_was_written() {
        let memory = DayMemory {
            readings: vec![
                ("thesis".into(), vec![(1, 0.5), (2, -0.25)]),
                ("floor_pulled".into(), Vec::new()),
            ],
            sizes: vec![(3, 0.1)],
            sigma: vec![(4, 18.5)],
        };
        assert_eq!(DayMemory::decode(&memory.encode()), Some(memory));
        assert_eq!(DayMemory::decode("other/1\n"), None);
        assert_eq!(DayMemory::decode("unicorm-day-memory/1\ns 1:x\n"), None);
    }
}
