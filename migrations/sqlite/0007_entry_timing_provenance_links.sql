ALTER TABLE entry_timing_evaluations ADD COLUMN session_id TEXT;
ALTER TABLE entry_timing_evaluations ADD COLUMN feature_snapshot_id TEXT;
ALTER TABLE entry_timing_evaluations ADD COLUMN belief_version TEXT;
ALTER TABLE entry_timing_evaluations ADD COLUMN risk_snapshot_id TEXT;
ALTER TABLE entry_timing_evaluations ADD COLUMN execution_assessment_id TEXT;
ALTER TABLE entry_timing_evaluations ADD COLUMN barrier_model_version TEXT;
ALTER TABLE entry_timing_evaluations ADD COLUMN cost_schedule_id TEXT;
ALTER TABLE entry_timing_evaluations ADD COLUMN model_version TEXT;
UPDATE entry_timing_evaluations
SET session_id = COALESCE(session_id, 'unavailable'),
    feature_snapshot_id = COALESCE(feature_snapshot_id, 'unavailable'),
    belief_version = COALESCE(belief_version, 'unavailable'),
    risk_snapshot_id = COALESCE(risk_snapshot_id, 'unavailable'),
    execution_assessment_id = COALESCE(execution_assessment_id, 'unavailable'),
    barrier_model_version = COALESCE(barrier_model_version, 'unavailable'),
    cost_schedule_id = COALESCE(cost_schedule_id, 'unavailable'),
    model_version = COALESCE(model_version, 'unavailable');
