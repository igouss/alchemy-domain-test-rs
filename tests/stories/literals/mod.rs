//! `#[story]`: the rule case by case, each value compared with the one plain
//! Rust builds; where the attribute stands; and bare literals over the examples.

mod bank;
mod placements;
mod rules;
mod todo;

#[derive(Debug, PartialEq)]
struct Named {
    name: String,
    x: i64,
}

#[derive(Debug, PartialEq)]
struct Id(String);
