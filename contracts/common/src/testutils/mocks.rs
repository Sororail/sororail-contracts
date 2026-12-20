//! Mock tokens for tests. Gated by the `testutils` feature like the rest of the module.
//!
//! Re-exported from `testutils`, so `sororail_common::testutils::FeeOnTransferToken` keeps resolving.

#![allow(clippy::arithmetic_side_effects)]

#[allow(unused_imports)]
use soroban_sdk::{
    contract, contractimpl, contracttype, symbol_short,
    testutils::Address as _,
    Address, Env, String, Symbol,
};

#[allow(unused_imports)]
use crate::Error;


/// Storage keys used by {@link FeeOnTransferToken}. One instance per
/// deployed contract address.
#[contracttype]
#[derive(Clone)]
pub enum FeeTokenKey {
    /// `fee_bps` (u32), basis points skimmed on every transfer.
    FeeBps,
    /// `fee_sink` (Address), where skimmed fees land.
    FeeSink,
    /// Metadata the Soroban `token::TokenInterface` requires: decimals.
    Decimals,
    /// Token name metadata.
    Name,
    /// Token symbol metadata.
    Symbol,
    /// Per-address balance.
    Balance(Address),
    /// `(from, spender)` allowance pair with its expiration.
    Allowance(Address, Address),
}

/// Allowance a holder has granted a spender on [`FeeOnTransferToken`].
#[contracttype]
#[derive(Clone)]
pub struct FeeTokenAllowance {
    /// Remaining amount the spender may move.
    pub amount: i128,
    /// Ledger sequence number recorded with the allowance.
    pub expiration_ledger: u32,
}

/// Mock token that skims `fee_bps` basis points on every transfer.
///
/// Register it with a `TestEnv`, initialize it with `init`, and use it from
/// any contract that accepts a `token::TokenInterface`. See
/// {@link FeeOnTransferTokenHelper} below for the one-call setup most tests
/// want.
#[contract]
pub struct FeeOnTransferToken;

/// Event topic emitted on every skim, so tests can assert fees were taken.
const TOPIC_FEE_SKIMMED: Symbol = symbol_short!("fee_skim");

#[contractimpl]
impl FeeOnTransferToken {
    /// One-time setup. `fee_bps` is clamped to `[0, 10_000]` by assertion
    /// so a mis-configured test fails loudly rather than silently reducing
    /// every transfer to zero.
    pub fn init(
        env: Env,
        fee_sink: Address,
        fee_bps: u32,
        decimals: u32,
        name: String,
        symbol: String,
    ) {
        assert!(fee_bps <= 10_000, "fee_bps must be <= 10_000 (100%)");
        let storage = env.storage().instance();
        storage.set(&FeeTokenKey::FeeBps, &fee_bps);
        storage.set(&FeeTokenKey::FeeSink, &fee_sink);
        storage.set(&FeeTokenKey::Decimals, &decimals);
        storage.set(&FeeTokenKey::Name, &name);
        storage.set(&FeeTokenKey::Symbol, &symbol);
    }

    /// Test-only: bump the fee without re-initialising. Not part of the
    /// token interface.
    pub fn set_fee_bps(env: Env, fee_bps: u32) {
        assert!(fee_bps <= 10_000);
        env.storage().instance().set(&FeeTokenKey::FeeBps, &fee_bps);
    }

    /// Test-only: credit `amount` to `to` with no counterparty debit. The
    /// real production path is minting via a SAC; this is the test seam.
    pub fn mint_for_tests(env: Env, to: Address, amount: i128) {
        assert!(amount >= 0, "mint_for_tests cannot mint negative");
        let current = read_balance(&env, &to);
        write_balance(
            &env,
            &to,
            current.checked_add(amount).expect("balance overflow"),
        );
    }

    // ── token::TokenInterface ─────────────────────────────────────────────

    /// Returns the balance held by `id`.
    pub fn balance(env: Env, id: Address) -> i128 {
        read_balance(&env, &id)
    }

    /// Moves `amount` from `from` to `to`, skimming the configured fee into the
    /// fee sink. Requires `from`'s authorization.
    #[allow(deprecated)]
    pub fn transfer(env: Env, from: Address, to: Address, amount: i128) {
        from.require_auth();
        assert!(amount >= 0, "transfer amount must be non-negative");
        let fee = fee_on(&env, amount);
        let net = amount.checked_sub(fee).expect("fee > amount");

        let from_balance = read_balance(&env, &from);
        assert!(from_balance >= amount, "insufficient balance");
        write_balance(&env, &from, from_balance - amount);

        let to_balance = read_balance(&env, &to);
        write_balance(
            &env,
            &to,
            to_balance.checked_add(net).expect("balance overflow"),
        );

        if fee > 0 {
            let sink: Address = env.storage().instance().get(&FeeTokenKey::FeeSink).unwrap();
            let sink_balance = read_balance(&env, &sink);
            write_balance(
                &env,
                &sink,
                sink_balance.checked_add(fee).expect("sink overflow"),
            );
            env.events()
                .publish((TOPIC_FEE_SKIMMED, from.clone(), to.clone()), (amount, fee));
        }
    }

    /// Moves `amount` from `from` to `to` on behalf of `spender`, spending the
    /// allowance and skimming the configured fee. Requires `spender`'s
    /// authorization.
    #[allow(deprecated)]
    pub fn transfer_from(env: Env, spender: Address, from: Address, to: Address, amount: i128) {
        spender.require_auth();
        assert!(amount >= 0, "transfer amount must be non-negative");
        spend_allowance(&env, &from, &spender, amount);

        let fee = fee_on(&env, amount);
        let net = amount.checked_sub(fee).expect("fee > amount");

        let from_balance = read_balance(&env, &from);
        assert!(from_balance >= amount, "insufficient balance");
        write_balance(&env, &from, from_balance - amount);

        let to_balance = read_balance(&env, &to);
        write_balance(
            &env,
            &to,
            to_balance.checked_add(net).expect("balance overflow"),
        );

        if fee > 0 {
            let sink: Address = env.storage().instance().get(&FeeTokenKey::FeeSink).unwrap();
            let sink_balance = read_balance(&env, &sink);
            write_balance(
                &env,
                &sink,
                sink_balance.checked_add(fee).expect("sink overflow"),
            );
            env.events()
                .publish((TOPIC_FEE_SKIMMED, from.clone(), to.clone()), (amount, fee));
        }
    }

    /// Sets `spender`'s allowance over `from`'s balance to `amount`, recorded
    /// with `expiration_ledger`. Requires `from`'s authorization.
    pub fn approve(
        env: Env,
        from: Address,
        spender: Address,
        amount: i128,
        expiration_ledger: u32,
    ) {
        from.require_auth();
        assert!(amount >= 0, "allowance cannot be negative");
        env.storage().temporary().set(
            &FeeTokenKey::Allowance(from, spender),
            &FeeTokenAllowance {
                amount,
                expiration_ledger,
            },
        );
    }

    /// Returns the remaining allowance `spender` holds over `from`'s balance.
    pub fn allowance(env: Env, from: Address, spender: Address) -> i128 {
        read_allowance(&env, &from, &spender).amount
    }

    /// Returns the configured decimals, defaulting to `7`.
    pub fn decimals(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&FeeTokenKey::Decimals)
            .unwrap_or(7)
    }

    /// Returns the configured token name, defaulting to `FeeMock`.
    pub fn name(env: Env) -> String {
        env.storage()
            .instance()
            .get(&FeeTokenKey::Name)
            .unwrap_or_else(|| String::from_str(&env, "FeeMock"))
    }

    /// Returns the configured token symbol, defaulting to `FEE`.
    pub fn symbol(env: Env) -> String {
        env.storage()
            .instance()
            .get(&FeeTokenKey::Symbol)
            .unwrap_or_else(|| String::from_str(&env, "FEE"))
    }

    /// Destroys `amount` of `from`'s balance. Requires `from`'s authorization.
    pub fn burn(env: Env, from: Address, amount: i128) {
        from.require_auth();
        assert!(amount >= 0);
        let b = read_balance(&env, &from);
        assert!(b >= amount, "insufficient balance");
        write_balance(&env, &from, b - amount);
    }

    /// Destroys `amount` of `from`'s balance on behalf of `spender`, spending
    /// the allowance. Requires `spender`'s authorization.
    pub fn burn_from(env: Env, spender: Address, from: Address, amount: i128) {
        spender.require_auth();
        assert!(amount >= 0);
        spend_allowance(&env, &from, &spender, amount);
        let b = read_balance(&env, &from);
        assert!(b >= amount, "insufficient balance");
        write_balance(&env, &from, b - amount);
    }
}

fn read_balance(env: &Env, id: &Address) -> i128 {
    env.storage()
        .persistent()
        .get(&FeeTokenKey::Balance(id.clone()))
        .unwrap_or(0)
}

fn write_balance(env: &Env, id: &Address, amount: i128) {
    env.storage()
        .persistent()
        .set(&FeeTokenKey::Balance(id.clone()), &amount);
}

fn read_allowance(env: &Env, from: &Address, spender: &Address) -> FeeTokenAllowance {
    env.storage()
        .temporary()
        .get(&FeeTokenKey::Allowance(from.clone(), spender.clone()))
        .unwrap_or(FeeTokenAllowance {
            amount: 0,
            expiration_ledger: 0,
        })
}

fn spend_allowance(env: &Env, from: &Address, spender: &Address, amount: i128) {
    let current = read_allowance(env, from, spender);
    assert!(current.amount >= amount, "insufficient allowance");
    env.storage().temporary().set(
        &FeeTokenKey::Allowance(from.clone(), spender.clone()),
        &FeeTokenAllowance {
            amount: current.amount - amount,
            expiration_ledger: current.expiration_ledger,
        },
    );
}

fn fee_on(env: &Env, amount: i128) -> i128 {
    let bps: u32 = env
        .storage()
        .instance()
        .get(&FeeTokenKey::FeeBps)
        .unwrap_or(0);
    if bps == 0 || amount == 0 {
        return 0;
    }
    // Round the fee down so `net = amount - fee` is always >= 0.
    (amount * i128::from(bps)) / 10_000
}

/// One-call helper the test suites expect: registers a {@link FeeOnTransferToken}
/// in the given env, initialises it with `fee_bps` basis points (e.g. `25`
/// for 0.25%), and returns `(address, fee_sink)`. Mint balances with
/// `FeeOnTransferTokenClient::new(env, &address).mint_for_tests(&who, &amount)`.
pub fn deploy_fee_on_transfer_token(env: &Env, fee_bps: u32) -> (Address, Address) {
    let contract_id = env.register(FeeOnTransferToken, ());
    let sink = Address::generate(env);
    FeeOnTransferTokenClient::new(env, &contract_id).init(
        &sink,
        &fee_bps,
        &7u32,
        &String::from_str(env, "FeeMockToken"),
        &String::from_str(env, "FEE"),
    );
    (contract_id, sink)
}

// ── Fault-injecting token (#599, #600) ────────────────────────────────────────

/// Storage keys for [`FaultyToken`].
#[contracttype]
#[derive(Clone)]
pub enum FaultTokenKey {
    /// `reject_zero` (bool): when set, a zero-value transfer panics (#599).
    RejectZero,
    /// `fail_recipient` (Option<Address>): transfers to this address panic (#600).
    FailRecipient,
    /// Per-address balance.
    Balance(Address),
}

/// Mock token whose transfers can be made to fail on purpose.
///
/// Two faults, each off by default:
/// * `set_reject_zero(true)`: a zero-value transfer panics. Use it to prove a
///   zero-skip guard is load-bearing (#599): removing `if amount > 0` must fail a test.
/// * `set_fail_recipient(Some(addr))`: a transfer to `addr` panics. Use it to prove
///   a batch is atomic (#600): when one leg fails, no balance may change.
///
/// Only `transfer` and `balance` are implemented, since the contracts under test
/// move funds with `transfer`.
#[contract]
pub struct FaultyToken;

#[contractimpl]
impl FaultyToken {
    /// One-time setup with both faults configured.
    pub fn init(env: Env, reject_zero: bool, fail_recipient: Option<Address>) {
        let storage = env.storage().instance();
        storage.set(&FaultTokenKey::RejectZero, &reject_zero);
        storage.set(&FaultTokenKey::FailRecipient, &fail_recipient);
    }

    /// Test-only: turn the zero-value rejection on or off.
    pub fn set_reject_zero(env: Env, reject: bool) {
        env.storage().instance().set(&FaultTokenKey::RejectZero, &reject);
    }

    /// Test-only: choose the recipient whose incoming transfers fail, or `None`.
    pub fn set_fail_recipient(env: Env, recipient: Option<Address>) {
        env.storage().instance().set(&FaultTokenKey::FailRecipient, &recipient);
    }

    /// Test-only: credit `amount` to `to`.
    pub fn mint_for_tests(env: Env, to: Address, amount: i128) {
        assert!(amount >= 0, "mint_for_tests cannot mint negative");
        let current = fault_read_balance(&env, &to);
        fault_write_balance(&env, &to, current.checked_add(amount).expect("balance overflow"));
    }

    /// Returns the balance held by `id`.
    pub fn balance(env: Env, id: Address) -> i128 {
        fault_read_balance(&env, &id)
    }

    /// Moves `amount` from `from` to `to`. Panics on the configured faults; a panic
    /// reverts the whole invocation, so no balance changes.
    pub fn transfer(env: Env, from: Address, to: Address, amount: i128) {
        from.require_auth();
        assert!(amount >= 0, "transfer amount must be non-negative");

        let reject_zero: bool = env.storage().instance().get(&FaultTokenKey::RejectZero).unwrap_or(false);
        if amount == 0 && reject_zero {
            panic!("zero-value transfer rejected");
        }
        let fail_recipient: Option<Address> = env
            .storage()
            .instance()
            .get(&FaultTokenKey::FailRecipient)
            .unwrap_or(None);
        if fail_recipient.as_ref() == Some(&to) {
            panic!("transfer to failing recipient");
        }

        let from_balance = fault_read_balance(&env, &from);
        assert!(from_balance >= amount, "insufficient balance");
        fault_write_balance(&env, &from, from_balance - amount);
        let to_balance = fault_read_balance(&env, &to);
        fault_write_balance(&env, &to, to_balance.checked_add(amount).expect("balance overflow"));
    }
}

fn fault_read_balance(env: &Env, id: &Address) -> i128 {
    env.storage()
        .persistent()
        .get(&FaultTokenKey::Balance(id.clone()))
        .unwrap_or(0)
}

fn fault_write_balance(env: &Env, id: &Address, amount: i128) {
    env.storage()
        .persistent()
        .set(&FaultTokenKey::Balance(id.clone()), &amount);
}

#[cfg(test)]
mod faulty_token_smoke {
    use super::*;
    use soroban_sdk::testutils::Address as _;

    fn setup(reject_zero: bool, fail: Option<Address>) -> (Env, FaultyTokenClient<'static>, Address, Address) {
        let env = Env::default();
        env.mock_all_auths();
        let id = env.register(FaultyToken, ());
        let client = FaultyTokenClient::new(&env, &id);
        let alice = Address::generate(&env);
        let bob = Address::generate(&env);
        client.init(&reject_zero, &fail);
        client.mint_for_tests(&alice, &1_000);
        (env, client, alice, bob)
    }

    #[test]
    fn zero_transfer_is_rejected_when_enabled() {
        let (_env, client, alice, bob) = setup(true, None);
        assert!(client.try_transfer(&alice, &bob, &0).is_err());
        assert_eq!(client.balance(&alice), 1_000);
    }

    #[test]
    fn zero_transfer_is_allowed_by_default() {
        let (_env, client, alice, bob) = setup(false, None);
        client.transfer(&alice, &bob, &0);
        assert_eq!(client.balance(&bob), 0);
    }

    #[test]
    fn transfer_to_failing_recipient_moves_nothing() {
        let (_env, client, alice, bob) = setup(false, None);
        client.set_fail_recipient(&Some(bob.clone()));
        assert!(client.try_transfer(&alice, &bob, &100).is_err());
        assert_eq!(client.balance(&alice), 1_000);
        assert_eq!(client.balance(&bob), 0);
    }
}
