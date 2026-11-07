use parquet::{
    data_type::{ByteArray, ByteArrayType, Int64Type},
    file::writer::SerializedRowGroupWriter,
};

pub(crate) fn write_i64<W: std::io::Write + Send>(
    group: &mut SerializedRowGroupWriter<'_, W>,
    values: Vec<i64>,
) -> Result<(), String> {
    let mut column = next_column(group)?;
    column
        .typed::<Int64Type>()
        .write_batch(&values, None, None)
        .map_err(|error| error.to_string())?;
    column.close().map_err(|error| error.to_string())?;
    Ok(())
}

pub(crate) fn write_optional_i64<W: std::io::Write + Send>(
    group: &mut SerializedRowGroupWriter<'_, W>,
    values: Vec<Option<u64>>,
) -> Result<(), String> {
    let definitions = values
        .iter()
        .map(|value| i16::from(value.is_some()))
        .collect::<Vec<_>>();
    let values = values
        .into_iter()
        .flatten()
        .map(|value| value as i64)
        .collect::<Vec<_>>();
    let mut column = next_column(group)?;
    column
        .typed::<Int64Type>()
        .write_batch(&values, Some(&definitions), None)
        .map_err(|error| error.to_string())?;
    column.close().map_err(|error| error.to_string())?;
    Ok(())
}

pub(crate) fn write_bytes<W: std::io::Write + Send>(
    group: &mut SerializedRowGroupWriter<'_, W>,
    values: Vec<&str>,
) -> Result<(), String> {
    let values = values.into_iter().map(ByteArray::from).collect::<Vec<_>>();
    let mut column = next_column(group)?;
    column
        .typed::<ByteArrayType>()
        .write_batch(&values, None, None)
        .map_err(|error| error.to_string())?;
    column.close().map_err(|error| error.to_string())?;
    Ok(())
}

fn next_column<'a, W: std::io::Write + Send>(
    group: &'a mut SerializedRowGroupWriter<'_, W>,
) -> Result<parquet::file::writer::SerializedColumnWriter<'a>, String> {
    group
        .next_column()
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "missing parquet column".to_owned())
}
