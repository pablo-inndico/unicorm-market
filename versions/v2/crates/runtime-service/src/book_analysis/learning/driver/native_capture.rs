//! Read the existing native port; analytical publication delay is not source loss.
use super::*;
pub(crate) fn capture_native(
    cache: &Mutex<LaneCache>,
    a: &CurrentAuthority,
    reader: &NativeReader,
    mut clock: impl FnMut() -> u64,
) -> Result<(Arc<AnalysisInputView>, AnalysisReadContext), InputReason> {
    {
        let cache = cache.try_lock().map_err(|_| InputReason::Capacity)?;
        if cache
            .settings
            .as_ref()
            .is_some_and(|s| !Arc::ptr_eq(s, &a.settings))
        {
            return Err(InputReason::ForeignSettings);
        }
    }
    let epoch = reader.loss_epoch().ok_or(InputReason::OutOfOrder)?;
    if a.fence.is_some_and(|f| f.loss != epoch) {
        return Err(InputReason::OutOfOrder);
    }
    let before = clock();
    if before < a.assessed_at_us {
        return Err(InputReason::FutureInput);
    }
    let mut native = reader
        .read(&a.settings, before)
        .ok_or(InputReason::Capacity)?;
    let completed = clock();
    if completed < before || native.published_at_us > completed {
        return Err(InputReason::FutureInput);
    }
    if native.fence.loss != epoch
        || reader.loss_epoch() != Some(epoch)
        || reader.stable_fence() != Some(native.fence)
    {
        return Err(InputReason::OutOfOrder);
    }
    Arc::get_mut(&mut native.input)
        .ok_or(InputReason::Capacity)?
        .assessed_at_us = completed;
    native.context.as_of_us = completed;
    Ok((native.input, native.context))
}
