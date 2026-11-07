ALTER TABLE timing_confirmation_audit
    ADD COLUMN availability_state TEXT NOT NULL DEFAULT 'available'
        CHECK (availability_state IN ('available', 'unavailable'));

ALTER TABLE timing_confirmation_audit
    ADD COLUMN unavailable_reason TEXT;
