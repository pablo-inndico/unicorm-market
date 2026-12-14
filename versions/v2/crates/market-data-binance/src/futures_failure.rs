#[derive(Debug)]
pub(crate) struct Failure {
    code: u64,
    detail: String,
    pub(crate) sequence_bearing: bool,
}

impl Failure {
    pub(crate) fn transport(detail: String) -> Self {
        Self::new(1, detail, false)
    }

    pub(crate) fn parse(detail: String) -> Self {
        Self::new(2, detail, false)
    }

    pub(crate) fn full() -> Self {
        Self::new(3, "depth admission queue full".to_owned(), true)
    }

    pub(crate) fn disconnected() -> Self {
        Self::new(4, "depth consumer disconnected".to_owned(), false)
    }

    pub(crate) fn depth_disconnected() -> Self {
        Self::new(4, "depth consumer disconnected".to_owned(), true)
    }

    pub(crate) fn sequence(detail: &str) -> Self {
        Self::new(5, detail.to_owned(), true)
    }

    pub(crate) fn snapshot(detail: String) -> Self {
        Self::new(6, detail, false)
    }

    pub(crate) fn code(&self) -> u64 {
        self.code
    }

    pub(crate) fn detail(&self) -> &str {
        &self.detail
    }

    fn new(code: u64, detail: String, sequence_bearing: bool) -> Self {
        Self {
            code,
            detail,
            sequence_bearing,
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{}", self.code, self.detail)
    }
}
