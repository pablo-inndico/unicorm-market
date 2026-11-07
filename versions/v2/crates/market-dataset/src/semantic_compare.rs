use serde_json::Value;

pub(crate) fn semantically_equal(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::Number(expected), Value::Number(actual)) => {
            match (expected.as_f64(), actual.as_f64()) {
                (Some(expected), Some(actual)) => {
                    let scale = expected.abs().max(actual.abs()).max(1.0);
                    (expected - actual).abs() <= f64::EPSILON * scale * 8.0
                }
                _ => expected == actual,
            }
        }
        (Value::Array(expected), Value::Array(actual)) => {
            expected.len() == actual.len()
                && expected
                    .iter()
                    .zip(actual)
                    .all(|(expected, actual)| semantically_equal(expected, actual))
        }
        (Value::Object(expected), Value::Object(actual)) => {
            expected.len() == actual.len()
                && expected.iter().all(|(name, expected)| {
                    actual
                        .get(name)
                        .is_some_and(|actual| semantically_equal(expected, actual))
                })
        }
        _ => expected == actual,
    }
}

pub(crate) fn first_difference(expected: &Value, actual: &Value, path: &str) -> String {
    match (expected, actual) {
        (Value::Object(expected), Value::Object(actual)) => {
            for (name, expected) in expected {
                let next = format!("{path}.{name}");
                let Some(actual) = actual.get(name) else {
                    return format!("{next} (missing)");
                };
                if !semantically_equal(expected, actual) {
                    return first_difference(expected, actual, &next);
                }
            }
            format!("{path} (unexpected object field)")
        }
        (Value::Array(expected), Value::Array(actual)) => expected
            .iter()
            .zip(actual)
            .enumerate()
            .find_map(|(index, (expected, actual))| {
                (!semantically_equal(expected, actual))
                    .then(|| first_difference(expected, actual, &format!("{path}[{index}]")))
            })
            .unwrap_or_else(|| format!("{path} (array length)")),
        _ => format!("{path} (expected {expected}, actual {actual})"),
    }
}
