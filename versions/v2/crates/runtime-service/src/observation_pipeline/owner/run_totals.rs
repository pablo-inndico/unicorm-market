use super::*;
impl OwnerState {
    pub(super) fn sync_audit_totals_unit(&mut self) {
        #[cfg(test)]
        let diagnostic = diag::begin(&self.settings, &self.processing, Unit::Totals, None);
        let ticket = super::continuation::begin(&mut self.processing);
        self.open_interest.sync_audit_totals(
            self.audit.accepted(),
            self.audit.dropped(),
            self.audit.unbound(),
        );
        super::continuation::finish(&mut self.processing, ticket);
        #[cfg(test)]
        diag::finish(diagnostic, &self.processing);
    }
}
