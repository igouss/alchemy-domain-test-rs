//! What convention (b) costs where nothing is symbolic: the same loop over
//! `i64` and over `Int`. Prints the times; asserts only that both agree.

use alchemy_domain_test::symbolic::Int;
use std::hint::black_box;
use std::ops::{Add, Rem, Sub};
use std::time::{Duration, Instant};

fn work<N>(amounts: &[N], zero: N, three: N, seven: i64) -> N
where
    N: Copy + PartialOrd + Add<Output = N> + Sub<Output = N> + Rem<i64, Output = N>,
{
    let mut balance = zero;
    for &amount in amounts {
        if amount > balance {
            balance = balance + three;
        } else {
            balance = balance - amount % seven;
        }
    }
    balance
}

fn best_of<T>(runs: usize, f: impl Fn() -> T) -> (T, Duration) {
    let mut best = Duration::MAX;
    let mut value = None;
    for _ in 0..runs {
        let t = Instant::now();
        value = Some(black_box(f()));
        best = best.min(t.elapsed());
    }
    (value.unwrap(), best)
}

#[test]
fn concrete_int_costs_little_next_to_i64() {
    let raw: Vec<i64> = (0..1_000_000_i64).map(|i| (i * 7919) % 1000).collect();
    let ints: Vec<Int> = raw.iter().copied().map(Int::from).collect();
    let (a, t_i64) = best_of(5, || work(black_box(&raw), 0, 3, 7));
    let (b, t_int) = best_of(5, || work(black_box(&ints), Int::ZERO, Int::new(3), 7));
    assert_eq!(b, a);
    #[expect(
        clippy::cast_precision_loss,
        reason = "a ratio of two durations, printed to one decimal"
    )]
    let ratio = t_int.as_nanos() as f64 / t_i64.as_nanos() as f64;
    eprintln!("1e6 iterations: i64 {t_i64:?}, Int {t_int:?} ({ratio:.1}x)");
}
