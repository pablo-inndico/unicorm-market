//! Revocation must precede the native value's Drop, including during unwind.
use super::RecorderPublication;
use std::ops::{Deref, DerefMut};
pub(crate) struct RevokingOwner<'a, T> {
    value: T,
    _publication: &'a RecorderPublication,
}
impl<'a, T> RevokingOwner<'a, T> {
    pub(super) fn new(publication: &'a RecorderPublication, value: T) -> Self {
        Self {
            value,
            _publication: publication,
        }
    }
}
impl<T> Deref for RevokingOwner<'_, T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}
impl<T> DerefMut for RevokingOwner<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.value
    }
}
impl<T> Drop for RevokingOwner<'_, T> {
    fn drop(&mut self) {
        self._publication.close();
    }
}
