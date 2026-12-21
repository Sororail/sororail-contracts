// Test fixtures do plain arithmetic on known-small constants; the checked-math
// rule is for contract code.
#![allow(clippy::arithmetic_side_effects)]

use soroban_sdk::{testutils::Address as _, Address, Env};

use crate::{
    auth,
    math::{self, BPS_DENOMINATOR, MAX_BPS},
    storage, Error,
};

// The protocol's ceiling on how far a TTL may be extended (~6 months).
const MAX_TTL: u32 = 3_110_400;

// ---------------------------------------------------------------- math

#[test]
fn add_sub_mul_are_checked() {
    assert_eq!(math::add(2, 3), Ok(5));
    assert_eq!(math::sub(3, 2), Ok(1));
    assert_eq!(math::mul(3, 4), Ok(12));

    assert_eq!(math::add(i128::MAX, 1), Err(Error::Overflow));
    assert_eq!(math::sub(i128::MIN, 1), Err(Error::Underflow));
    assert_eq!(math::mul(i128::MAX, 2), Err(Error::Overflow));
}

#[test]
fn sub_underflow_returns_error() {
    assert_eq!(math::sub(i128::MIN, 1), Err(Error::Underflow));
    assert_eq!(math::sub(i128::MIN, i128::MAX), Err(Error::Underflow));
    // Sanity: the lowest representable subtraction still succeeds.
    assert_eq!(math::sub(i128::MIN + 1, 1), Ok(i128::MIN));
}

#[test]
fn mul_at_i128_boundary_returns_overflow() {
    assert_eq!(math::mul(i128::MAX, 2), Err(Error::Overflow));
    assert_eq!(math::mul(i128::MIN, 2), Err(Error::Overflow));
    assert_eq!(math::mul(i128::MIN, -1), Err(Error::Overflow));
    assert_eq!(math::mul(i128::MAX, i128::MAX), Err(Error::Overflow));
    // Sanity: boundary multiplications that fit still succeed.
    assert_eq!(math::mul(i128::MAX, 1), Ok(i128::MAX));
    assert_eq!(math::mul(i128::MIN, 1), Ok(i128::MIN));
}

#[test]
fn div_rejects_zero_divisor() {
    assert_eq!(math::div(10, 2), Ok(5));
    assert_eq!(math::div(10, 0), Err(Error::DivisionByZero));
    // i128::MIN / -1 is the one division that overflows.
    assert_eq!(math::div(i128::MIN, -1), Err(Error::Overflow));
}

#[test]
fn div_rounds_toward_zero() {
    // Rounds toward zero, not toward negative infinity: -7 / 2 is -3, not -4.
    assert_eq!(math::div(-7, 2), Ok(-3));
    assert_eq!(math::div(7, -2), Ok(-3));
    assert_eq!(math::div(-7, -2), Ok(3));
}

#[test]
fn mul_div_reports_overflow_rather_than_truncating() {
    assert_eq!(math::mul_div(100, 50, 200), Ok(25));
    // Rounds toward zero, never up.
    assert_eq!(math::mul_div(10, 1, 3), Ok(3));
    assert_eq!(math::mul_div(i128::MAX, 2, 2), Err(Error::Overflow));
}

#[test]
fn mul_bps_rejects_out_of_range() {
    assert_eq!(math::mul_bps(1_000, 0), Ok(0));
    assert_eq!(math::mul_bps(1_000, 2_500), Ok(250));
    assert_eq!(math::mul_bps(1_000, MAX_BPS), Ok(1_000));
    assert_eq!(
        math::mul_bps(1_000, MAX_BPS + 1),
        Err(Error::InvalidBasisPoints)
    );
}

#[test]
fn mul_bps_at_full_bps_returns_the_whole_amount() {
    // 10000 bps is 100%, so the result must equal the input exactly, with no
    // rounding loss, regardless of whether the amount divides evenly.
    assert_eq!(math::mul_bps(1, MAX_BPS), Ok(1));
    assert_eq!(math::mul_bps(9_999, MAX_BPS), Ok(9_999));
    assert_eq!(
        math::mul_bps(i128::MAX / 10_000, MAX_BPS),
        Ok(i128::MAX / 10_000)
    );
}

#[test]
fn split_bps_conserves_the_total_exactly() {
    // The invariant escrow dispute resolution rests on: no rounding leakage,
    // at any split, for any amount -- including amounts that divide badly.
    let amounts = [
        0i128,
        1,
        2,
        3,
        7,
        99,
        100,
        101,
        9_999,
        10_001,
        i128::MAX / 10_000,
    ];
    let splits = [0u32, 1, 3, 50, 1_234, 5_000, 6_667, 9_999, 10_000];

    for amount in amounts {
        for bps in splits {
            let (a, b) = math::split_bps(amount, bps).unwrap();
            assert_eq!(
                math::add(a, b).unwrap(),
                amount,
                "split of {amount} at {bps}bps did not conserve"
            );
            assert!(
                a >= 0 && b >= 0,
                "split of {amount} at {bps}bps went negative"
            );
        }
    }
}

#[test]
fn split_bps_endpoints_are_whole() {
    assert_eq!(math::split_bps(777, 0), Ok((0, 777)));
    assert_eq!(math::split_bps(777, MAX_BPS), Ok((777, 0)));
}

/// Non-terminating fractions truncate in `mul_bps`, but the remainder leg of
/// `split_bps` must still reconstruct the original amount exactly.
#[test]
fn split_bps_conserves_on_non_terminating_fractions() {
    // 3 * 3333 / 10000 truncates to 0; 1 * 5000 / 10000 truncates to 0;
    // 7 * 1 / 10000 truncates to 0. The second leg carries the dust.
    assert_eq!(math::split_bps(3, 3_333), Ok((0, 3)));
    assert_eq!(math::split_bps(1, 5_000), Ok((0, 1)));
    assert_eq!(math::split_bps(7, 1), Ok((0, 7)));
    for (amount, bps) in [(3i128, 3_333u32), (1, 5_000), (7, 1)] {
        let (first, second) = math::split_bps(amount, bps).unwrap();
        assert_eq!(
            math::add(first, second).unwrap(),
            amount,
            "split of {amount} at {bps}bps did not conserve"
        );
    }
}

#[test]
fn amount_guards() {
    assert_eq!(math::require_positive(1), Ok(()));
    assert_eq!(math::require_positive(0), Err(Error::InvalidAmount));
    assert_eq!(math::require_positive(-1), Err(Error::InvalidAmount));

    assert_eq!(math::require_non_negative(0), Ok(()));
    assert_eq!(math::require_non_negative(-1), Err(Error::InvalidAmount));
}

#[test]
fn min_picks_the_smaller() {
    assert_eq!(math::min(3, 9), 3);
    assert_eq!(math::min(9, 3), 3);
    assert_eq!(math::min(-1, 0), -1);
}

#[test]
fn min_with_equal_inputs_returns_that_value() {
    assert_eq!(math::min(5, 5), 5);
    assert_eq!(math::min(0, 0), 0);
    assert_eq!(math::min(-3, -3), -3);
}

#[test]
fn max_and_clamp_cover_equal_and_boundary_inputs() {
    let max_cases = [
        (3i128, 9i128, 9i128),
        (9, 3, 9),
        (-1, 0, 0),
        (5, 5, 5),
        (i128::MIN, i128::MAX, i128::MAX),
    ];
    for (a, b, expected) in max_cases {
        assert_eq!(math::max(a, b), expected);
    }

    let clamp_cases = [
        (5i128, 0i128, 10i128, Ok(5i128)),
        (-5, 0, 10, Ok(0)),
        (15, 0, 10, Ok(10)),
        (0, 0, 0, Ok(0)),
        (i128::MIN, 0, i128::MAX, Ok(0)),
        (i128::MAX, i128::MIN, 100, Ok(100)),
        (5, 10, 0, Err(Error::InvalidAmount)),
    ];
    for (val, lo, hi, expected) in clamp_cases {
        assert_eq!(math::clamp(val, lo, hi), expected);
    }
}

#[test]
fn bps_denominator_matches_max_bps() {
    assert_eq!(BPS_DENOMINATOR, i128::from(MAX_BPS));
}

// ---------------------------------------------------------------- storage

// These relationships hold between constants, so they are checked at compile
// time rather than at test time: a violation should fail the build, not wait
// for someone to run the suite.
const _: () = {
    assert!(storage::INSTANCE_THRESHOLD < storage::INSTANCE_BUMP);
    // Asking for more than the protocol ceiling is an error at runtime.
    assert!(storage::INSTANCE_BUMP <= MAX_TTL);
};

/// Pins every released `Error` discriminant. Clients decode failures by these
/// integers; renumbering or removing a variant must fail this test rather than
/// relying on review alone. Append new variants at the end of their range and
/// extend this table in the same PR.
#[test]
fn error_discriminants_match_the_published_abi_table() {
    let table: &[(Error, u32)] = &[
        (Error::AlreadyInitialized, 1),
        (Error::NotInitialized, 2),
        (Error::Unauthorized, 3),
        (Error::InvalidAmount, 4),
        (Error::InvalidTimeRange, 5),
        (Error::Overflow, 6),
        (Error::Underflow, 7),
        (Error::DivisionByZero, 8),
        (Error::InvalidBasisPoints, 9),
        (Error::InvalidState, 10),
        (Error::DeadlineNotReached, 11),
        (Error::DeadlinePassed, 12),
        (Error::InsufficientBalance, 13),
        (Error::InvalidDuration, 14),
        (Error::IdenticalParties, 15),
        (Error::EscrowNotFundable, 20),
        (Error::EscrowNotFunded, 21),
        (Error::EscrowClosed, 22),
        (Error::EscrowNoArbiter, 23),
        (Error::EscrowNotDisputed, 24),
        (Error::EscrowAlreadyDisputed, 25),
        (Error::EscrowNotCancellable, 26),
        (Error::EscrowArbiterNotNeutral, 27),
        (Error::EscrowNoDisputeTimeout, 28),
        (Error::EscrowDisputeTimeoutNotReached, 29),
        (Error::EscrowBalanceMismatch, 30),
        (Error::StreamNotFound, 40),
        (Error::StreamCancelled, 41),
        (Error::StreamNotCancellable, 42),
        (Error::StreamInsufficientAccrued, 43),
        (Error::StreamNotExtendable, 44),
        (Error::StreamNotMultipleOfRate, 45),
        (Error::VestingNotFound, 60),
        (Error::VestingCliffNotReached, 61),
        (Error::VestingNotRevocable, 62),
        (Error::VestingRevoked, 63),
        (Error::VestingCliffAfterEnd, 64),
        (Error::VestingNothingToClaim, 65),
        (Error::VestingScheduleOverflow, 66),
        (Error::VestingTooManyCheckpoints, 67),
        (Error::RecurringNotFound, 80),
        (Error::RecurringCancelled, 81),
        (Error::RecurringPeriodNotElapsed, 82),
        (Error::RecurringExhausted, 83),
        (Error::RecurringPaused, 84),
        (Error::RecurringNotPaused, 85),
        (Error::RecurringInsufficientAllowance, 86),
        (Error::RecurringExpired, 87),
        (Error::BatchEmpty, 100),
        (Error::BatchTooLarge, 101),
        (Error::BatchRecipientIsContract, 103),
    ];
    for &(variant, code) in table {
        assert_eq!(
            variant as u32, code,
            "{variant:?} was renumbered away from ABI code {code}"
        );
    }
}

/// Catches collisions between otherwise-correct ABI assignments.
#[test]
fn error_discriminants_are_unique() {
    let mut discriminants = [
        Error::AlreadyInitialized as u32,
        Error::NotInitialized as u32,
        Error::Unauthorized as u32,
        Error::InvalidAmount as u32,
        Error::InvalidTimeRange as u32,
        Error::Overflow as u32,
        Error::Underflow as u32,
        Error::DivisionByZero as u32,
        Error::InvalidBasisPoints as u32,
        Error::InvalidState as u32,
        Error::DeadlineNotReached as u32,
        Error::DeadlinePassed as u32,
        Error::InsufficientBalance as u32,
        Error::InvalidDuration as u32,
        Error::IdenticalParties as u32,
        Error::EscrowNotFundable as u32,
        Error::EscrowNotFunded as u32,
        Error::EscrowClosed as u32,
        Error::EscrowNoArbiter as u32,
        Error::EscrowNotDisputed as u32,
        Error::EscrowAlreadyDisputed as u32,
        Error::EscrowNotCancellable as u32,
        Error::EscrowArbiterNotNeutral as u32,
        Error::EscrowNoDisputeTimeout as u32,
        Error::EscrowDisputeTimeoutNotReached as u32,
        Error::EscrowBalanceMismatch as u32,
        Error::StreamNotFound as u32,
        Error::StreamCancelled as u32,
        Error::StreamNotCancellable as u32,
        Error::StreamInsufficientAccrued as u32,
        Error::StreamNotExtendable as u32,
        Error::StreamNotMultipleOfRate as u32,
        Error::VestingNotFound as u32,
        Error::VestingCliffNotReached as u32,
        Error::VestingNotRevocable as u32,
        Error::VestingRevoked as u32,
        Error::VestingCliffAfterEnd as u32,
        Error::VestingNothingToClaim as u32,
        Error::VestingScheduleOverflow as u32,
        Error::VestingTooManyCheckpoints as u32,
        Error::RecurringNotFound as u32,
        Error::RecurringCancelled as u32,
        Error::RecurringPeriodNotElapsed as u32,
        Error::RecurringExhausted as u32,
        Error::RecurringPaused as u32,
        Error::RecurringNotPaused as u32,
        Error::RecurringInsufficientAllowance as u32,
        Error::RecurringExpired as u32,
        Error::BatchEmpty as u32,
        Error::BatchTooLarge as u32,
        Error::BatchRecipientIsContract as u32,
    ];
    discriminants.sort_unstable();

    assert!(
        discriminants.windows(2).all(|pair| pair[0] != pair[1]),
        "Error variants must have unique numeric discriminants: {discriminants:?}"
    );
}

// ---------------------------------------------------------------- auth
//
// Direct calls cover rejection before authentication. The entry-point tests
// below provide the contract context needed to exercise `require_auth`.

#[test]
fn require_reports_the_given_error() {
    assert_eq!(auth::require(true, Error::Unauthorized), Ok(()));
    assert_eq!(
        auth::require(false, Error::InvalidState),
        Err(Error::InvalidState)
    );
}

#[test]
fn require_with_false_condition_errors_with_the_given_variant() {
    // The error returned must be whatever the caller passed, not a fixed one.
    assert_eq!(
        auth::require(false, Error::InvalidAmount),
        Err(Error::InvalidAmount)
    );
    assert_eq!(
        auth::require(false, Error::EscrowClosed),
        Err(Error::EscrowClosed)
    );
}

#[test]
fn require_auth_either_rejects_an_outsider() {
    let env = Env::default();
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    let outsider = Address::generate(&env);
    assert_eq!(
        auth::require_auth_either(&outsider, &a, &b),
        Err(Error::Unauthorized)
    );
}

#[test]
fn require_auth_either_opt_rejects_when_optional_party_absent() {
    let env = Env::default();
    let a = Address::generate(&env);
    let other = Address::generate(&env);
    assert_eq!(
        auth::require_auth_either_opt(&other, &a, &None),
        Err(Error::Unauthorized)
    );
}

// Drive the production two-party guards through real contract entry points so
// membership and signature requirements are checked against the host.
mod auth_entry_point_tests {
    use soroban_sdk::{contract, contractimpl, testutils::Address as _, Address, Env};

    use crate::{auth, Error};

    #[contract]
    struct AuthEntryPoint;

    #[contractimpl]
    impl AuthEntryPoint {
        pub fn act(_env: Env, caller: Address, a: Address, b: Address) -> Result<(), Error> {
            auth::require_auth_either(&caller, &a, &b)
        }

        pub fn act_optional(
            _env: Env,
            caller: Address,
            a: Address,
            b: Option<Address>,
        ) -> Result<(), Error> {
            auth::require_auth_either_opt(&caller, &a, &b)
        }
    }

    #[test]
    fn an_outsider_is_rejected_before_any_authorization_is_requested() {
        // No auths are mocked. If `require_auth` ran first it would fail in the
        // host for the unsigned outsider; instead the membership check returns
        // `Unauthorized` without ever reaching it.
        let env = Env::default();
        let client = AuthEntryPointClient::new(&env, &env.register(AuthEntryPoint, ()));
        let a = Address::generate(&env);
        let b = Address::generate(&env);
        let outsider = Address::generate(&env);

        assert_eq!(
            client.try_act(&outsider, &a, &b),
            Err(Ok(Error::Unauthorized))
        );
        assert_eq!(
            client.try_act_optional(&outsider, &a, &Some(b.clone())),
            Err(Ok(Error::Unauthorized))
        );
        assert_eq!(
            client.try_act_optional(&b, &a, &None),
            Err(Ok(Error::Unauthorized))
        );
    }

    #[test]
    fn each_allowed_caller_is_accepted_with_its_authorization() {
        let env = Env::default();
        env.mock_all_auths();
        let client = AuthEntryPointClient::new(&env, &env.register(AuthEntryPoint, ()));
        let a = Address::generate(&env);
        let b = Address::generate(&env);

        client.act(&a, &a, &b);
        client.act(&b, &a, &b);
        client.act_optional(&a, &a, &Some(b.clone()));
        client.act_optional(&b, &a, &Some(b.clone()));
        client.act_optional(&a, &a, &None);
    }

    #[test]
    fn an_allowed_caller_without_its_authorization_is_rejected_by_the_host() {
        // Membership passes, so `require_auth` is reached and, with no auth
        // mocked for `a`, fails in the host.
        let env = Env::default();
        let client = AuthEntryPointClient::new(&env, &env.register(AuthEntryPoint, ()));
        let a = Address::generate(&env);
        let b = Address::generate(&env);

        for caller in [&a, &b] {
            assert!(matches!(client.try_act(caller, &a, &b), Err(Err(_))));
            assert!(matches!(
                client.try_act_optional(caller, &a, &Some(b.clone())),
                Err(Err(_))
            ));
        }
        assert!(matches!(
            client.try_act_optional(&a, &a, &None),
            Err(Err(_))
        ));
    }
}

// ---------------------------------------------------------------- storage
//
// `impl_single_position_storage!` is a macro, not a function, so it is
// exercised here against a throwaway key/type rather than against the
// generated code of a real contract.

mod storage_tests {
    use soroban_sdk::{contract, contracttype, Env};

    use crate::{impl_single_position_storage, Error};

    #[contract]
    struct StorageTestContract;

    #[contracttype]
    enum TestKey {
        Value,
    }

    impl_single_position_storage!(u32, TestKey::Value);

    #[test]
    fn is_initialized_is_false_before_init_and_true_after() {
        let env = Env::default();
        let id = env.register(StorageTestContract, ());
        env.as_contract(&id, || {
            assert!(!is_initialized(&env));
            save(&env, &1);
            assert!(is_initialized(&env));
        });
    }

    #[test]
    fn load_view_on_an_uninitialized_contract_matches_load() {
        let env = Env::default();
        let id = env.register(StorageTestContract, ());
        env.as_contract(&id, || {
            assert_eq!(load_view(&env), Err(Error::NotInitialized));
            assert_eq!(load(&env), Err(Error::NotInitialized));
        });
    }
}

/// Every `Error` variant must be listed once, with a unique name (#592).
///
/// `index` is exhaustive with no wildcard: a new variant stops this module
/// compiling until it gets an index here. The `listed` array must then gain it
/// too, or the position check below fails. `as_str` is covered by the name check.
#[test]
fn every_error_variant_is_listed_once_with_a_unique_name() {
    fn index(e: Error) -> usize {
        match e {
            Error::AlreadyInitialized => 0,
            Error::NotInitialized => 1,
            Error::Unauthorized => 2,
            Error::InvalidAmount => 3,
            Error::InvalidTimeRange => 4,
            Error::Overflow => 5,
            Error::Underflow => 6,
            Error::DivisionByZero => 7,
            Error::InvalidBasisPoints => 8,
            Error::InvalidState => 9,
            Error::DeadlineNotReached => 10,
            Error::DeadlinePassed => 11,
            Error::InsufficientBalance => 12,
            Error::InvalidDuration => 13,
            Error::IdenticalParties => 14,
            Error::EscrowNotFundable => 15,
            Error::EscrowNotFunded => 16,
            Error::EscrowClosed => 17,
            Error::EscrowNoArbiter => 18,
            Error::EscrowNotDisputed => 19,
            Error::EscrowAlreadyDisputed => 20,
            Error::EscrowNotCancellable => 21,
            Error::EscrowArbiterNotNeutral => 22,
            Error::EscrowNoDisputeTimeout => 23,
            Error::EscrowDisputeTimeoutNotReached => 24,
            Error::EscrowBalanceMismatch => 25,
            Error::StreamNotFound => 26,
            Error::StreamCancelled => 27,
            Error::StreamNotCancellable => 28,
            Error::StreamInsufficientAccrued => 29,
            Error::StreamNotExtendable => 30,
            Error::StreamNotMultipleOfRate => 31,
            Error::VestingNotFound => 32,
            Error::VestingCliffNotReached => 33,
            Error::VestingNotRevocable => 34,
            Error::VestingRevoked => 35,
            Error::VestingCliffAfterEnd => 36,
            Error::VestingNothingToClaim => 37,
            Error::VestingScheduleOverflow => 38,
            Error::VestingTooManyCheckpoints => 39,
            Error::RecurringNotFound => 40,
            Error::RecurringCancelled => 41,
            Error::RecurringPeriodNotElapsed => 42,
            Error::RecurringExhausted => 43,
            Error::RecurringPaused => 44,
            Error::RecurringNotPaused => 45,
            Error::RecurringInsufficientAllowance => 46,
            Error::RecurringExpired => 47,
            Error::BatchEmpty => 48,
            Error::BatchTooLarge => 49,
            Error::BatchRecipientIsContract => 50,
        }
    }

    let listed: &[Error] = &[
        Error::AlreadyInitialized,
        Error::NotInitialized,
        Error::Unauthorized,
        Error::InvalidAmount,
        Error::InvalidTimeRange,
        Error::Overflow,
        Error::Underflow,
        Error::DivisionByZero,
        Error::InvalidBasisPoints,
        Error::InvalidState,
        Error::DeadlineNotReached,
        Error::DeadlinePassed,
        Error::InsufficientBalance,
        Error::InvalidDuration,
        Error::IdenticalParties,
        Error::EscrowNotFundable,
        Error::EscrowNotFunded,
        Error::EscrowClosed,
        Error::EscrowNoArbiter,
        Error::EscrowNotDisputed,
        Error::EscrowAlreadyDisputed,
        Error::EscrowNotCancellable,
        Error::EscrowArbiterNotNeutral,
        Error::EscrowNoDisputeTimeout,
        Error::EscrowDisputeTimeoutNotReached,
        Error::EscrowBalanceMismatch,
        Error::StreamNotFound,
        Error::StreamCancelled,
        Error::StreamNotCancellable,
        Error::StreamInsufficientAccrued,
        Error::StreamNotExtendable,
        Error::StreamNotMultipleOfRate,
        Error::VestingNotFound,
        Error::VestingCliffNotReached,
        Error::VestingNotRevocable,
        Error::VestingRevoked,
        Error::VestingCliffAfterEnd,
        Error::VestingNothingToClaim,
        Error::VestingScheduleOverflow,
        Error::VestingTooManyCheckpoints,
        Error::RecurringNotFound,
        Error::RecurringCancelled,
        Error::RecurringPeriodNotElapsed,
        Error::RecurringExhausted,
        Error::RecurringPaused,
        Error::RecurringNotPaused,
        Error::RecurringInsufficientAllowance,
        Error::RecurringExpired,
        Error::BatchEmpty,
        Error::BatchTooLarge,
        Error::BatchRecipientIsContract,
    ];
    for (i, e) in listed.iter().enumerate() {
        assert_eq!(index(*e), i, "{e:?} is listed at the wrong position");
    }

    let mut names: Vec<&str> = listed.iter().map(|e| e.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), listed.len(), "two Error variants share a name");
}
