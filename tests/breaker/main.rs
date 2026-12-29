//! Consolidated breaker integration test suite: black-box spec invariants, white-box
//! targeted attacks, property/differential tests, bolero fuzzing, and mutant-kill tests.

#[cfg(feature = "bolero")]
mod bolero_tests;
#[cfg(all(feature = "bolero", feature = "wire"))]
mod bolero_wire_tests;
mod coverage_climb;
mod decision_spec;
#[cfg(kani)]
mod kani_proofs;
mod misc_spec;
mod mutant_kills;
mod mutant_wave2;
#[cfg(feature = "proptest")]
mod prop_inductive;
#[cfg(feature = "proptest")]
mod prop_parsers;
#[cfg(feature = "proptest")]
mod prop_stateful;
#[cfg(feature = "proptest")]
mod prop_vault;
mod rewrite_spec;
mod rug_async_cancel;
mod rug_compound_faults;
mod rug_derive_hygiene;
#[cfg(feature = "proptest")]
mod rug_metamorphic;
mod rug_mutant_swaps;
mod rug_shrinker_dos;
#[cfg(feature = "proptest")]
mod rug_shrinker_prop;
mod saga_spec;
#[cfg(feature = "serde")]
mod serde_tests;
mod time_spec;
mod vault_spec;
mod whitebox_a;
mod whitebox_b;
mod whitebox_c;
#[cfg(feature = "wire")]
mod wire_tests;
