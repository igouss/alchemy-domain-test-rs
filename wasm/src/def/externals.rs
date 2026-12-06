//! The operations of the external systems.

use super::ModelDef;
use crate::js::{self, get, invalid};
use alchemy_domain_test::dynamic::{Name, OperationRef};
use wasm_bindgen::JsValue;

pub struct OperationDef {
    pub system: Name,
    pub name: Name,
}

impl OperationDef {
    /// The operation, as a call or a story names it.
    pub fn reference(&self) -> OperationRef {
        OperationRef::new(self.system.clone(), self.name.clone())
    }
}

impl ModelDef {
    pub fn operation(&self, system: &str, name: &str) -> Result<usize, JsValue> {
        self.operations
            .iter()
            .position(|op| op.system == system && op.name == name)
            .ok_or_else(|| self.missing("external operation", &format!("{system}.{name}")))
    }

    /// The operations of a system, by index.
    pub fn operations_of(&self, system: &str) -> Result<Vec<usize>, JsValue> {
        let found: Vec<usize> = (0..self.operations.len())
            .filter(|at| self.operations[*at].system == system)
            .collect();
        if found.is_empty() {
            return Err(self.missing("external system", system));
        }
        Ok(found)
    }
}

/// The operations of the external systems.
pub(super) fn read_operations(def: &JsValue) -> Result<Vec<OperationDef>, JsValue> {
    let mut operations: Vec<OperationDef> = Vec::new();
    for x in js::list(&get(def, "externals"), "externals")? {
        let system = Name::from(js::string(&get(&x, "system"), "an external system's name")?);
        if operations.iter().any(|op| op.system == system) {
            return Err(invalid(format!("two external systems are named {system}")));
        }
        for op in js::strings(&get(&x, "operations"), &format!("{system}.operations"))? {
            if operations
                .iter()
                .any(|known| known.system == system && known.name == op.as_str())
            {
                return Err(invalid(format!("{system} has two operations named {op}")));
            }
            operations.push(OperationDef {
                system: system.clone(),
                name: Name::from(op),
            });
        }
    }
    Ok(operations)
}
