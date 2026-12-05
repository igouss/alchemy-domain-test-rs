//! Given / when / then specifications of a model, run against the real model
//! in memory.
//!
//! Policies, sagas and views run for real. Calls to stubbed external
//! operations wait until the story answers them, calls to the others run
//! through their adapters while the story records them, and a clock the story
//! controls stamps commands and fires scheduled ones. A story fails on any
//! committed event, rejection, external call or saga defect it does not
//! account for, in any order its concurrent policies and saga steps can run.

use crate::domain::Operation;
use crate::model::Model;
use crate::runtime::{Wiring, erase_adapter};
use std::any::TypeId;
use std::future::Future;
use std::marker::PhantomData;
use std::rc::Rc;

mod expected;
mod explore;
mod report;
mod run;
mod scenario;
mod step;

pub use expected::*;
use explore::{explore, settle};
pub use report::*;
use run::run_steps;
pub use scenario::*;
pub use step::*;

/// The time a story starts at.
pub(crate) const START: i64 = 1_767_225_600_000; // 2026-01-01T00:00:00Z

/// A story with more orders of concurrent work than this fails, rather than check only some.
const MAX_ORDERS: usize = 256;

#[derive(Clone)]
pub(crate) struct Config {
    pub model: Model,
    pub wiring: Wiring,
}

/// A story runner for a model: which external operations the stories answer
/// themselves, and the adapters of the ones that run for real.
///
/// ```ignore
/// let story = Story::new(bank()).stub::<Score>();
///
/// story
///     .scenario()
///     .given(&account, [AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }])
///     .when(WithdrawMoney { account_id: "a-1".into(), amount: 30 })
///     .then(&account, [AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 }])
///     .replied(Balance { balance: 70 })
///     .when(WithdrawMoney { account_id: "a-1".into(), amount: 100 })
///     .rejected(WithdrawRejection::InsufficientFunds { balance: 70, requested: 100 })
///     .check();
/// ```
#[derive(Clone)]
pub struct Story {
    pub(crate) config: Rc<Config>,
}

impl Story {
    #[must_use]
    pub fn new(model: Model) -> Story {
        Story {
            config: Rc::new(Config {
                model,
                wiring: Wiring::default(),
            }),
        }
    }

    /// Fake an external operation: each call to it waits until the story
    /// answers it with `succeed`, `fail` or `die`.
    #[must_use]
    pub fn stub<O: Operation>(mut self) -> Story {
        Rc::make_mut(&mut self.config)
            .wiring
            .stubbed
            .insert(TypeId::of::<O>());
        self
    }

    /// Run an external operation for real, through this adapter. The story
    /// records each call, and asserts it with `call`, then `returned` or `failed`.
    #[must_use]
    pub fn adapter<O, F, Fut>(mut self, adapter: F) -> Story
    where
        O: Operation,
        F: Fn(O) -> Fut + 'static,
        Fut: Future<Output = Result<O::Output, O::Error>> + 'static,
    {
        Rc::make_mut(&mut self.config)
            .wiring
            .adapters
            .insert(TypeId::of::<O>(), erase_adapter::<O, F, Fut>(adapter));
        self
    }

    /// Start a story: add its steps, then `check` it.
    pub fn scenario(&self) -> Scenario {
        Scenario {
            config: self.config.clone(),
            steps: Vec::new(),
            last: PhantomData,
        }
    }
}
