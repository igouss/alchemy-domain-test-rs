//! What is wrong with a driver's declaration: each problem a
//! [`DriverBuilder`](super::DriverBuilder)'s `build` finds.

use crate::dynamic::Name;
use std::fmt;

/// One problem in a driver's declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DriverProblem {
    /// Two handlers handle one command.
    TwoCommandHandlers {
        /// The command's name.
        command: Name,
    },
    /// Two handlers answer one query.
    TwoQueryHandlers {
        /// The query's name.
        query: Name,
    },
    /// Two handlers set the clock.
    TwoClocks,
    /// Two handlers move the clock forward.
    TwoAdvances,
}

impl fmt::Display for DriverProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DriverProblem::TwoCommandHandlers { command } => {
                write!(f, "two handlers handle the command {command}")
            }
            DriverProblem::TwoQueryHandlers { query } => {
                write!(f, "two handlers answer the query {query}")
            }
            DriverProblem::TwoClocks => f.write_str("two handlers set the clock"),
            DriverProblem::TwoAdvances => f.write_str("two handlers move the clock forward"),
        }
    }
}

/// Every problem in a driver's declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverError {
    /// Each problem, in the order the builder met them.
    pub problems: Vec<DriverProblem>,
}

impl fmt::Display for DriverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the driver is not well defined:")?;
        for problem in &self.problems {
            write!(f, "\n  - {problem}")?;
        }
        Ok(())
    }
}

impl std::error::Error for DriverError {}
