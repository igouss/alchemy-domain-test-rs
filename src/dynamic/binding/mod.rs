//! What only the JavaScript binding asks of the erased layer: the builders of a model defined at
//! run time, and a task's effects by name.

mod effects;
mod fault;
mod specs;
#[cfg(test)]
mod tests;
mod time;
