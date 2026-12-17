//! Authorization guards.
//!
//! Missing authorization checks are the most common Soroban vulnerability
//! class, so the intent is that a privileged entry point reads as one obvious
//! line rather than an ad-hoc comparison chain.
//!
//! Note the ordering rule these helpers enforce: **membership is checked
//! before `require_auth`**. Checking auth first would let an unrelated address
//! that happens to hold a valid signature reach the authorization prompt.
//!
//! Use [`require_auth_either`] for two fixed parties and
//! [`require_auth_either_opt`] when the second party is optional. These guards
//! compare stored addresses directly, without allocating an allow-list.

use soroban_sdk::{Address, Env};

use crate::Error;

/// Errors with `err` unless `cond` holds.
#[inline]
pub fn require(cond: bool, err: Error) -> Result<(), Error> {
    if cond {
        Ok(())
    } else {
        Err(err)
    }
}

/// Errors with [`Error::IdenticalParties`] when `a` and `b` are the same address.
///
/// Use it wherever two parties of a transfer (or a party and the contract
/// itself) must differ, so every entry point spells the check the same way.
#[inline]
pub fn require_distinct(a: &Address, b: &Address) -> Result<(), Error> {
    require(a != b, Error::IdenticalParties)
}

/// Rejects an address that names the currently executing contract.
///
/// Contract addresses are valid Soroban addresses, so callers must use this
/// guard when an entry point accepts a destination, token, or recipient that
/// must never be the contract itself.
#[inline]
pub fn require_not_self(env: &Env, address: &Address) -> Result<(), Error> {
    require_distinct(address, &env.current_contract_address())
}

/// Requires that `caller` is `expected`, then requires its authorization.
pub fn require_auth_as(caller: &Address, expected: &Address) -> Result<(), Error> {
    require(caller == expected, Error::Unauthorized)?;
    caller.require_auth();
    Ok(())
}

/// Requires that `caller` is either `a` or `b`, then requires its authorization.
pub fn require_auth_either(caller: &Address, a: &Address, b: &Address) -> Result<(), Error> {
    require(caller == a || caller == b, Error::Unauthorized)?;
    caller.require_auth();
    Ok(())
}

/// Requires that `caller` is `a`, or `b` when `b` is present.
///
/// Models the recurring "depositor or the optional arbiter" shape.
pub fn require_auth_either_opt(
    caller: &Address,
    a: &Address,
    b: &Option<Address>,
) -> Result<(), Error> {
    let permitted = caller == a || b.as_ref().is_some_and(|x| caller == x);
    require(permitted, Error::Unauthorized)?;
    caller.require_auth();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::{contract, testutils::Address as _, Env};

    #[contract]
    struct AuthTestHost;

    /// sdk 27 evaluates `require_auth` against a contract frame, so the
    /// assertions run inside `env.as_contract` on a throwaway host contract.
    fn auth_env() -> (Env, soroban_sdk::Address) {
        let env = Env::default();
        env.mock_all_auths();
        let id = env.register(AuthTestHost, ());
        (env, id)
    }

    /// Issue #272: Test require_auth_either_opt when optional party is present
    #[test]
    fn test_require_auth_either_opt_with_optional_present() {
        let (env, id) = auth_env();

        let party_a = Address::generate(&env);
        let party_b = Address::generate(&env);
        let optional_party = Some(party_b.clone());

        env.as_contract(&id, || {
            // Test with first party (a)
            let result_a = require_auth_either_opt(&party_a, &party_a, &optional_party);
            assert!(result_a.is_ok(), "Should succeed when caller is party_a");

            // Test with optional party (b)
            let result_b = require_auth_either_opt(&party_b, &party_a, &optional_party);
            assert!(
                result_b.is_ok(),
                "Should succeed when caller is optional party_b"
            );
        });
    }

    #[test]
    fn test_require_auth_either_opt_without_optional() {
        let (env, id) = auth_env();

        let party_a = Address::generate(&env);
        let unauthorized = Address::generate(&env);

        env.as_contract(&id, || {
            // Test with only party_a allowed
            let result = require_auth_either_opt(&party_a, &party_a, &None);
            assert!(
                result.is_ok(),
                "Should succeed when caller is party_a and no optional"
            );

            // Test with unauthorized party when optional is None
            let result_fail = require_auth_either_opt(&unauthorized, &party_a, &None);
            assert!(
                result_fail.is_err(),
                "Should fail when caller is neither party_a nor optional"
            );
            assert_eq!(result_fail.unwrap_err(), Error::Unauthorized);
        });
    }

    #[test]
    fn test_require() {
        assert!(require(true, Error::Unauthorized).is_ok());
        assert!(require(false, Error::Unauthorized).is_err());
    }

    #[test]
    fn test_require_auth_as() {
        let (env, id) = auth_env();

        let addr = Address::generate(&env);
        let other = Address::generate(&env);

        env.as_contract(&id, || {
            assert!(require_auth_as(&addr, &addr).is_ok());
            assert!(require_auth_as(&other, &addr).is_err());
        });
    }

    #[test]
    fn test_require_auth_either() {
        let (env, id) = auth_env();

        let addr_a = Address::generate(&env);
        let addr_b = Address::generate(&env);
        let other = Address::generate(&env);

        env.as_contract(&id, || {
            assert!(require_auth_either(&addr_a, &addr_a, &addr_b).is_ok());
            assert!(require_auth_either(&addr_b, &addr_a, &addr_b).is_ok());
            assert!(require_auth_either(&other, &addr_a, &addr_b).is_err());
        });
    }

    #[test]
    fn test_require_not_self() {
        let env = Env::default();
        let id = env.register(AuthTestHost, ());
        let other = Address::generate(&env);
        env.as_contract(&id, || {
            assert!(require_not_self(&env, &other).is_ok());
            assert_eq!(require_not_self(&env, &id), Err(Error::IdenticalParties));
        });
    }
}
