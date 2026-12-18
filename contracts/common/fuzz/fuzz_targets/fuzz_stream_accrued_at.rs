//! Fuzz target for `sororail_stream::Stream::accrued_at` (#607).
//!
//! Builds streams from raw input and checks three things on every run:
//! * no panic (an `Err` from overflow is allowed; a panic is a bug),
//! * monotonicity: a later timestamp never accrues less than an earlier one,
//! * the bounds: every accrued value is between 0 and `deposited`, and a
//!   cancelled stream accrues the same at any time after cancellation as at
//!   the cancellation time.
#![no_main]

use libfuzzer_sys::fuzz_target;
use soroban_sdk::{testutils::Address as _, Address, Env};
use sororail_stream::Stream;

fuzz_target!(|data: (u64, u64, u64, u64, u64, Option<u64>, bool, u64, u64)| {
    let (start, stop, rate, deposited, scale, cancelled_at, use_scaled, at_a, at_b) = data;

    let env = Env::default();
    let rate_i = i128::from(rate);
    let deposited_i = i128::from(deposited);
    // A zero scale is a configuration error, not a fuzz target: keep it at least 1.
    let scale_i = i128::from(scale).max(1);

    let stream = Stream {
        sender: Address::generate(&env),
        recipient: Address::generate(&env),
        token: Address::generate(&env),
        rate_per_second: rate_i,
        start,
        stop,
        cancellable: true,
        deposited: deposited_i,
        withdrawn: 0,
        refunded: 0,
        cancelled_at,
        rate_per_second_scaled: if use_scaled { Some(rate_i) } else { None },
        rate_scale: if use_scaled { Some(scale_i) } else { None },
    };

    let (lo, hi) = if at_a <= at_b { (at_a, at_b) } else { (at_b, at_a) };
    let low = stream.accrued_at(lo);
    let high = stream.accrued_at(hi);

    for result in [&low, &high] {
        if let Ok(v) = result {
            assert!(*v >= 0, "accrued_at went negative: {v}");
            assert!(*v <= deposited_i, "accrued_at {v} exceeds deposited {deposited_i}");
        }
    }

    if let (Ok(a), Ok(b)) = (low, high) {
        assert!(a <= b, "accrued_at decreased: at {lo} gave {a}, at {hi} gave {b}");
    }

    if let Some(c) = cancelled_at {
        let at_c = stream.accrued_at(c);
        let at_later = stream.accrued_at(hi.max(c));
        if let (Ok(x), Ok(y)) = (at_c, at_later) {
            assert_eq!(x, y, "accrual must freeze at cancellation {c}");
        }
    }
});
