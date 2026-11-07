ALTER TABLE shadow_trades ADD COLUMN pretrade_loss_valid_quantity REAL NOT NULL DEFAULT 0.0;
ALTER TABLE shadow_trades ADD COLUMN pretrade_impact_valid_quantity REAL NOT NULL DEFAULT 0.0;
ALTER TABLE shadow_trades ADD COLUMN pretrade_near_touch_visible_depth REAL NOT NULL DEFAULT 0.0;
ALTER TABLE shadow_trades ADD COLUMN pretrade_impact_participation_ratio REAL NOT NULL DEFAULT 0.0;
ALTER TABLE shadow_trades ADD COLUMN pretrade_estimated_impact_bps REAL NOT NULL DEFAULT 0.0;
ALTER TABLE shadow_trades ADD COLUMN pretrade_impact_limiter TEXT;

ALTER TABLE execution_assessments ADD COLUMN impact_bps REAL;
ALTER TABLE execution_assessments ADD COLUMN near_touch_visible_depth REAL;
ALTER TABLE execution_assessments ADD COLUMN participation_ratio REAL;
