use super::*;

pub(super) fn validate(
    pairs: &[LivePairedScore],
    protocol: &FrozenStudyProtocol,
) -> Result<[CalendarSupport; 3], InputReason> {
    if pairs.len() > 642 {
        return Err(InputReason::Capacity);
    }
    let stride = protocol.origin_stride_us();
    let mut mask = [[false; 214]; 3];
    let mut result = [CalendarSupport::default(); 3];
    let mut routes = None;
    let mut last = None;
    let mut epochs: [Option<[u64; 3]>; 3] = [None; 3];
    let mut first = [None; 3];
    for p in pairs {
        if p.block > 2 {
            return Err(InputReason::WrongScope);
        }
        if !p.improvement_bps.is_finite() {
            return Err(InputReason::NonFinite);
        }
        let mut current_routes = [[0; 32]; 3];
        let mut current_epochs = [0; 3];
        for k in 0..3 {
            let (route, generation) = p.epochs[k].ok_or(InputReason::MissingProvenance)?;
            if generation == 0 {
                return Err(InputReason::MissingProvenance);
            }
            current_routes[k] = route;
            current_epochs[k] = generation;
        }
        if routes.is_some_and(|r| r != current_routes) {
            return Err(InputReason::WrongSource);
        }
        routes = Some(current_routes);
        let block = protocol.test_blocks()[p.block];
        let offset = p
            .scheduled_us
            .checked_sub(block.start_us)
            .ok_or(InputReason::WrongScope)?;
        if stride == 0 || offset % stride != 0 || p.scheduled_us >= block.end_us {
            return Err(InputReason::WrongScope);
        }
        let slot = (offset / stride) as usize;
        if slot >= 214 {
            return Err(InputReason::WrongScope);
        }
        if last.is_some_and(|t| p.scheduled_us <= t) {
            return Err(InputReason::OutOfOrder);
        }
        last = Some(p.scheduled_us);
        mask[p.block][slot] = true;
        let s = &mut result[p.block];
        s.selected += 1;
        s.prefix_slots = slot + 1;
        s.scheduled_slots = 214;
        s.post_quota_slots = 214 - s.prefix_slots;
        s.selected_span_us = p.scheduled_us - *first[p.block].get_or_insert(p.scheduled_us);
        if let Some(old) = epochs[p.block] {
            for k in 0..3 {
                s.observed_epoch_changes[k] += usize::from(old[k] != current_epochs[k]);
            }
        }
        epochs[p.block] = Some(current_epochs);
    }
    for block in 0..3 {
        if result[block].selected > STUDY_TEST_ROWS[block] {
            return Err(InputReason::WrongScope);
        }
        if result[block].selected < STUDY_TEST_ROWS[block] {
            result[block].prefix_slots = 214;
            result[block].post_quota_slots = 0;
        }
        result[block].scheduled_slots = 214;
        let mut cells = [false; 11];
        let mut gap = 0;
        for (i, selected) in mask[block][..result[block].prefix_slots].iter().enumerate() {
            if *selected {
                cells[i / 20] = true;
                gap = 0;
            } else {
                gap += 1;
                result[block].longest_unselected_gap =
                    result[block].longest_unselected_gap.max(gap);
            }
        }
        result[block].occupied_l20_cells = cells.iter().filter(|x| **x).count();
    }
    Ok(result)
}
