# Security Policy

## Status: unaudited, testnet only

**These contracts have not been audited. Do not deploy them to mainnet and do
not use them to handle real value.** No mainnet addresses will be published
until an external audit is complete.

This is stated here, in the README, and in the reference application's UI. The
credibility of this project rests on not overstating its maturity.

## Maintainers

| Role               | GitHub                                                   | Contact                                 |
| ------------------ | -------------------------------------------------------- | --------------------------------------- |
| Primary maintainer | [@Chidubemkingsley](https://github.com/Chidubemkingsley) | via GitHub private advisory (preferred) |
| Backup escalation  | [@Chidubemkingsley](https://github.com/Chidubemkingsley) | rubelu2017@gmail.com                    |

The primary maintainer is responsible for meeting the response-time commitments
below. If a report receives no acknowledgement within 72 hours, use the backup
contact directly. Both contacts are monitored; the private advisory channel is
preferred because it keeps the disclosure trail in one place.

## Reporting a vulnerability

**Do not open a public issue for a security report.**

Use GitHub's private vulnerability reporting on this repository
(Security → Report a vulnerability), which opens a private advisory visible
only to maintainers.

Please include: the affected contract and version or commit, a description of
the impact, and the smallest reproduction you have — ideally a failing test.

We aim to acknowledge a report within 72 hours and to give an assessment with a
remediation timeline within seven days. We will credit reporters in the
advisory unless asked not to.

## Scope

In scope: the contracts in this repository — incorrect authorization, loss or
lock-up of funds, conservation violations (withdrawn + refunded + remaining not
equalling deposited), arithmetic errors, and state-machine transitions that
should be illegal.

**Note on `batch_payout`:** the conservation-invariant item above applies to
`escrow`, `stream`, `vesting`, and `recurring`, all of which hold deposited
funds on behalf of parties. `batch_payout` is stateless and holds no funds
between calls — it routes a transfer atomically and exits, so there is no
deposited balance and no conservation invariant to violate in the same sense.
Security findings against `batch_payout` are still in scope (incorrect
authorization, arithmetic errors in the fee/amount split, or a malformed
recipients list that causes unexpected behaviour), but conservation-invariant
analysis does not apply to it.

Out of scope: findings that require a compromised wallet or leaked key,
issues in the Stellar network or `soroban-sdk` itself (report those upstream),
and anything that depends on deploying to mainnet, which we ask you not to do.

For per-contract trust assumptions, attacker capabilities, mitigations and
residual risks, see [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md).

## Known limitations and design decisions

### Supported token assumptions

All five contracts interact with Stellar tokens through the [SEP-41 token interface](https://github.com/stellar/stellar-protocol/blob/master/ecosystem/sep-0041.md). They assume **well-behaved, standard tokens** and are **not** designed to handle the following token types:

| Token type | Description | Why it is out of scope |
| --- | --- | --- |
| Fee-on-transfer | A portion of each `transfer` is deducted as a fee, so the recipient receives less than the amount specified. | `escrow`, `stream`, `vesting`, and `recurring` compute exact amounts to transfer. If a fee is silently deducted, the contract holds less than it believes, breaking the conservation invariant (`withdrawn + refunded + remaining == deposited`). |
| Rebasing | The token's balance of a held address changes over time without any transfer. | A rebasing token that increases balances after a stream is funded gives the contract a surplus it has no mechanism to distribute. A rebasing token that decreases balances causes the contract to hold less than it owes, which can break payouts. |
| Callback / re-entrant | The token calls back into the contract during a `transfer`. | Entry points persist state _before_ calling the token (see e.g. `escrow::fund`, `stream::cancel`) to defend against re-entry. A callback token that re-enters via a different entry point still observes a valid, persisted state, but multi-entry-point re-entry has not been exhaustively tested. Such tokens should be treated as untrusted. |

**How these assumptions are defended in practice:**

- `stream::create` and `vesting::create` pull the full deposit up front. If the amount that arrives in the contract differs from what was requested (fee-on-transfer), the stream or grant is misconfigured from the start, but the contracts have no mechanism to detect this at creation time.
- `recurring` holds no funds and uses `transfer_from`; a fee-on-transfer token would cause the payee to receive less than `amount_per_period`, which is a semantic error but does not violate the pull invariant (`periods_charged * amount_per_period`), because that invariant tracks what was _requested_, not what was _received_.
- State is always persisted before the token call (`storage::save` before `transfer`), so a re-entrant token observes the post-transition state rather than the pre-transition one. This is intentional and documented inline in `contract.rs` for each contract.

**Relevant tests:**

- Conservation invariants: `contracts/stream/src/test.rs` (`assert_conserved`), `contracts/vesting/src/test/conservation.rs`
- Re-entry defense: `escrow` saves state before `transfer` in `fund`, `release`, `refund`, and `resolve`; `stream` saves before `pay`/`pull` in all mutating entry points.

Integrators who need to support fee-on-transfer or rebasing tokens must wrap these contracts or handle the discrepancy off-chain.

### Escrow dispute timeout

The `escrow` contract requires an arbiter to resolve disputed escrows by calling
`resolve()`. If the arbiter's key is lost or they become unresponsive, funds
would otherwise be locked permanently in the `Disputed` state. To mitigate this:

- Once the original `deadline` passes, a 7-day grace period begins
  (`DISPUTE_GRACE_PERIOD_SECONDS` in `contracts/escrow/src/contract.rs`).
- If a dispute remains unresolved after this grace period, **anyone** may call
  `refund()` to return the full amount to the original depositor, recovering
  funds from an unresponsive arbiter.
- This design prioritizes recovery over absolute arbiter authority. An arbiter
  who cares about their role should resolve disputes well before the deadline.

Integrators relying on escrow should document this assumption: arbiters are
trusted to respond within 7 days of the original deadline, or funds become
recoverable by the depositor unilaterally.

#### Optional per-escrow dispute timeout

`init` can take a `dispute_timeout` (seconds, requires an arbiter). When it is
set, either party may call `resolve_timeout` once that long has passed since
`dispute`, which refunds the depositor. This is opt-in because it moves trust
from the arbiter to the clock:

- **The beneficiary can be refunded without the arbiter's consent.** Once the
  timeout passes, the depositor can unilaterally recover the funds, even if the
  arbiter would have ruled for the beneficiary. A beneficiary who relies on a
  slow arbiter loses that protection.
- **The depositor controls when a dispute can be ended by time.** A depositor
  who raises a dispute and then waits out the timeout recovers the funds
  without anyone else signing off. Use this option only if the beneficiary
  accepts that outcome.
- **The arbiter's authority does not expire.** `resolve` stays callable while
  the escrow is `Disputed`, so the first transaction after the timeout to land
  decides the outcome. An arbiter who resolves at `disputed_at + dispute_timeout
  - 1` always wins. An arbiter who resolves after the timeout but before anyone
  calls `resolve_timeout` still wins.
- **Pick a timeout longer than the arbiter's realistic response time.** A short
  timeout turns an arbiter's delay into a refund. `dispute_timeout = None` keeps
  the arbiter as the only path out of a dispute, apart from the 7-day grace
  period above.

#### How the dispute timeout and the grace period combine

Two clocks can end a dispute in the depositor's favour. They are independent,
and **whichever opens first applies**:

- `resolve_timeout` opens at `disputed_at + dispute_timeout` and is callable by
  the depositor or the beneficiary only.
- `refund` opens at `deadline + 7 days` and is callable by anyone.

Both refund the full amount to the depositor, and both lose to the arbiter's
`resolve` until one of them lands. Raising a dispute after the `deadline` does
not restart the grace period, because it is measured from the `deadline`.

```text
Case 1  Dispute before the deadline, short timeout
  time ──►  D            T           deadline                  deadline+7d
            │            │              │                          │
            dispute      resolve_timeout opens (parties only)      refund opens (anyone)
  first to open: resolve_timeout

Case 2  Dispute before the deadline, long timeout
  time ──►  D          deadline          deadline+7d              T
            │             │                  │                    │
            dispute       │                  refund opens (anyone)  resolve_timeout opens
  first to open: refund

Case 3  Dispute after the deadline, inside the grace period
  time ──►  deadline        D          T                 deadline+7d
               │            │          │                      │
               │            dispute    resolve_timeout opens  refund opens (anyone)
  first to open: resolve_timeout (refund stays closed until deadline+7d)

Case 4  Dispute after the grace period
  time ──►  deadline        deadline+7d      D
               │                │            │
               │                │            dispute: refund is already open (anyone)
  first to open: refund, immediately (timeout is irrelevant)
```

`D` is `disputed_at`, `T` is `disputed_at + dispute_timeout`. Each boundary is
inclusive. With `dispute_timeout = None`, only the `refund` clock exists.

| Path | Test |
| --- | --- |
| Case 1: `resolve_timeout` opens first | `timeline_a_dispute_before_deadline_timeout_opens_before_the_deadline` |
| Case 2: grace refund opens first | `timeline_b_dispute_before_deadline_grace_opens_first_when_timeout_is_longer` |
| Grace boundary, one second early | `timeline_c_grace_refund_is_closed_one_second_before_the_grace_ends` |
| Case 3: dispute after the deadline | `timeline_d_dispute_after_deadline_timeout_opens_inside_the_grace_period` |
| Case 4: dispute after the grace period | `timeline_e_dispute_after_the_grace_period_is_refundable_immediately` |
| Timeout boundary, inclusive | `resolve_timeout_is_rejected_one_second_before_the_timeout`, `resolve_timeout_refunds_the_depositor_at_exactly_the_timeout` |
| Arbiter wins before either clock lands | `arbiter_resolving_just_before_the_timeout_wins` |

All of these tests are in `contracts/escrow/src/test/dispute_timeout.rs`.

### Token authorization revocation

A Stellar Asset Contract with `AUTH_REQUIRED` and `AUTH_REVOCABLE` can
deauthorize a stream recipient mid-stream. The token transfer then fails and the
host rolls back the stream state, so the failed `withdraw` changes no balances
or accounting. Recovery is for the token admin to call
`StellarAssetClient::set_authorized(recipient, true)`; the accrued amount remains
withdrawable and the next `withdraw` succeeds. If authorization cannot be
restored, the sender can `cancel` to settle accrued funds to the recipient and
refund the rest. This path is tested in
[contracts/stream/src/test.rs](contracts/stream/src/test.rs) and analysed in
[docs/THREAT_MODEL.md](docs/THREAT_MODEL.md).

### Third-party top-ups (`stream::top_up_from`)

`stream::top_up_from(funder, amount)` lets any address add funds to an existing
stream. The funder must authorize the token transfer, so no one can pull tokens
from another account. The funds count toward `deposited` exactly as a sender
top-up does. Funding confers no rights on the funder:

- **Refunds go to the sender.** Cancellation returns the unaccrued remainder to
  the sender, including whatever a third party contributed. The funder cannot
  reclaim it.
- **No rights over the stream.** The funder cannot withdraw, cancel, extend or
  transfer the stream. Those calls stay with the recipient and the sender.
- **The sender can recover it.** A cancellable stream lets the sender take back
  the unaccrued funds, including a third party's contribution. Treat a
  third-party funder as trusting the sender, or create the stream as
  non-cancellable.
- **Funding is irrevocable by the funder.** Once transferred, the tokens can
  only leave the contract through accrual to the recipient or the sender's
  cancellation refund.

Integrators who expose `top_up_from` to a treasury or another wallet should
state these rules to that wallet's owner. Tests:
`contracts/stream/src/test.rs` (`top_up_from_*`).

## Public disclosure and security advisories

Once a vulnerability is fixed and the patched release is published, we will
publish a GitHub Security Advisory on this repository so that downstream
integrators can assess their retroactive exposure. The advisory will include:
the affected versions, a description of the impact, the fix commit, and credit
to the reporter (unless they asked to remain anonymous).

Our target timeline from fix-merged to advisory-published is **14 days**. This
window gives integrators who track the repository time to upgrade before the
full technical details are public, while keeping the dark period short enough
that people who missed the patch notice are not left exposed indefinitely.

If coordinated disclosure with a third party (e.g. a downstream project or the
Stellar bug bounty program) requires a longer embargo, we will say so in our
initial response to the reporter and agree on a date. We will not extend an
embargo past **90 days** from the original report without the reporter's
explicit consent.

For reporters: you are welcome to publish your own write-up after the advisory
goes live. Please link to the advisory so readers can verify the fix.

## Automated checks

CI runs `cargo audit` on every pull request and on every push to `main`, via
the `audit` job in `.github/workflows/ci.yml` (`rustsec/audit-check` v2.0.0,
pinned by commit SHA). It scans `Cargo.lock` against the
[RustSec advisory database](https://rustsec.org/advisories/).

**Failure policy.** The action has no severity-threshold setting. It decides
pass/fail by advisory _type_, not by CVSS score:

| Finding                                                                                           | Effect on CI                        |
| ------------------------------------------------------------------------------------------------- | ----------------------------------- |
| Vulnerability advisory, **any severity** (low, medium, high or critical, or no CVSS score at all) | **Fails the build**                 |
| Informational advisory: `unmaintained`, `unsound`, `notice`                                       | Reported as a warning, build passes |
| Yanked crate version                                                                              | Reported as a warning, build passes |

In other words, a dependency with any known vulnerability blocks the PR, even
a low-severity one. Unmaintained, unsound and yanked dependencies are
surfaced in the "Security audit" check output but do not block. Maintainers
should still review those warnings when they appear. PRs from forks follow
the same rule: the action can't publish a check run there, so it prints the
report to the job log and fails the job itself.

Ignored advisories are listed in `.cargo/audit.toml` and mirrored in the
`audit` job's `ignore` input in `ci.yml`, each with a comment explaining why
the advisory does not affect these contracts. Adding a new ignore requires
the same justification and must go through normal review.

Adding CoinFabrik's Scout, an open-source static analyzer built for Soroban,
is tracked as follow-up work.

Verifiable builds are documented in
[docs/reproducible-builds.md](docs/reproducible-builds.md). CI builds the WASM
twice in clean containers and compares SHA-256 hashes before a release is
trusted.

The Stellar bug bounty covers Soroban platform exploits; contract-level
findings in this repository are ours, not theirs.
