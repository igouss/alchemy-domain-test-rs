//! What a story's steps hold of the JavaScript binding without the feature `wasm`: nothing.

use super::Provider;
use crate::dynamic::Key;
use crate::model::Services;

/// A service a story defined at run time provides by its name: none is, without the feature.
#[derive(Clone)]
pub(crate) enum Service {}

impl Service {
    pub(crate) fn computed(&self) -> bool {
        match *self {}
    }

    pub(crate) fn carry(&self, _: &mut Services, _: &mut Vec<(Key, Provider)>) {
        match *self {}
    }
}
