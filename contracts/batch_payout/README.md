# sororail-batch-payout

## Purpose

Batch payout routes one transaction to many recipients: the payroll primitive.
It holds no storage and no funds — there is no `init`, and therefore no
`storage.rs` in this crate, unlike its siblings. Each call pulls straight from
the funder to each recipient and leaves nothing behind, so there is no position
to archive and no TTL to extend.

**All-or-nothing.** A single failed transfer aborts the whole invocation and
the host reverts every transfer that preceded it. Nobody is paid unless
everybody is. The contract relies on that host guarantee rather than attempting
to unwind by hand, and deliberately never catches a transfer error. Batches are
capped at `MAX_RECIPIENTS` (40) so the check fits the wasm budget.

## Entry points

| Entry point | Caller | Effect |
| --- | --- | --- |
| `execute` | funder | Pays a list of `Payment { to, amount }` entries from one token atomically. |
| `execute_equal` | funder | Pays the same `amount_each` of one token to every recipient atomically. |
| `execute_equal_split` | funder | Splits a `total` of one token evenly across recipients atomically. |
| `execute_weighted` | funder | Splits a `total` of one token by basis-point shares atomically. |
| `preview_weighted` | anyone | Returns weighted payout amounts in input order without transferring. |
| `execute_many_tokens` | funder | Pays a list of `MultiTokenPayment { token, to, amount }` entries atomically. |
| `preview` | anyone | Validates a single-token batch and returns its total without transferring. |
| `preview_equal` | anyone | Computes the `execute_equal_split` result without transferring. |
| `max_recipients` | anyone | Returns the compile-time recipient cap shared by every execute and preview path. |

### Which one to use

| Entry point | Arguments | How amounts are decided, and dust | Memo | Limits |
| --- | --- | --- | --- | --- |
| `execute` | `funder, token, recipients: Vec<Payment>, only_eoa, memo` | Each line pays its own `amount`. No division, so no dust. | Echoed in `Receipt` and `Executed` | 1..=`MAX_RECIPIENTS` lines; every `amount > 0`; total fits `i128` |
| `execute_equal` | `funder, token, recipients: Vec<Address>, amount_each, only_eoa, memo` | Every line pays `amount_each`; total is `amount_each * count`. No dust. | Echoed in `Receipt` and `Executed` | 1..=`MAX_RECIPIENTS` recipients; `amount_each > 0`; total fits `i128` |
| `execute_equal_split` | `funder, token, recipients: Vec<Address>, total, only_eoa, memo` | Each line gets `total / count`; the remainder (`< count`) goes to the **last** recipient. Zero lines make no transfer. | Echoed in `EqualSplitReceipt` and `Executed` | 1..=`MAX_RECIPIENTS` recipients; `total > 0` |
| `execute_weighted` | `funder, token, total, shares: Vec<(Address, u32)>, only_eoa, memo` | Each line but the last gets `mul_bps(total, bps)` (truncated); the **last** gets the rest, so it absorbs up to `count - 1` units of dust. | Echoed in `Receipt` and `Executed` | 1..=`MAX_RECIPIENTS` shares; `total > 0`; every share `> 0` and the shares sum to exactly `10_000` |
| `execute_many_tokens` | `funder, payments: Vec<MultiTokenPayment>, only_eoa` | Each line pays its own `amount` of its own `token`. No dust. Receipt `total` adds raw amounts across tokens, so it is informational only. | None: no memo argument; `Receipt.memo` is `None` and the event is `ExecutedMany` | 1..=`MAX_RECIPIENTS` lines; every `amount > 0`; total fits `i128` |
| `preview` | `recipients: Vec<Payment>, only_eoa` | Same validation and total as `execute`; moves nothing, emits nothing. | None (`memo` is `None`) | Same as `execute` |
| `preview_equal` | `recipients: Vec<Address>, total, only_eoa` | Same helper as `execute_equal_split`: returns `amount_each` and `dust`; moves nothing, emits nothing. | None (`memo` is `None`) | Same as `execute_equal_split` |

Every execute and preview path also rejects this contract's own address as a
recipient (`IdenticalParties`) and takes an `only_eoa` flag. When it is `true`,
a recipient that is a smart-contract address is rejected with
`BatchRecipientIsContract` (103) before any token moves. `MAX_RECIPIENTS` is
40 for every path; see `MAX_RECIPIENTS` in [src/types.rs](src/types.rs) for
how it was measured, and the `*_fits_the_budget_at_max_recipients` tests
for the recorded cost of the heavier `execute_weighted` and
`execute_many_tokens` paths. The dust rules are covered in more detail in
[docs/batch-payout-splits.md](../../docs/batch-payout-splits.md).

## Example flow

```text
1. client.preview(&payments, &only_eoa) validates size, amounts, total and
   recipient types without moving funds.
2. client.execute(&funder, &token, &payments, &only_eoa, &memo) requires the
   funder's signature and transfers each payment in order.
   Or: client.execute_equal(&funder, &token, &recipients, &amount_each,
   &only_eoa, &memo).
   Or: client.execute_weighted(&funder, &token, &total, &shares, &only_eoa,
   &memo) splits `total` by basis points.
   Or: client.execute_many_tokens(&funder, &payments, &only_eoa) pays each line
   from its own token.
3. If any transfer fails (for example, insufficient balance), the host reverts
   the whole call: no recipient keeps a payment and no receipt is emitted.
```

For `execute_many_tokens`, the receipt `total` is the arithmetic sum of raw
amounts across tokens with different denominations; treat it as informational
only.

Full CLI commands are in
[docs/CONTRACT_INVOKE.md](../../docs/CONTRACT_INVOKE.md), and the token movement
diagram is in [docs/fund-flows.md](../../docs/fund-flows.md).

## Errors

Failures use the shared `Error` enum in
[contracts/common/src/errors.rs](../common/src/errors.rs), re-exported as
`sororail_batch_payout::Error`. Batch payout owns codes 100–119; the canonical
table is [docs/ERRORS.md](../../docs/ERRORS.md).

| Variant | Raised by |
| --- | --- |
| `BatchEmpty` | a batch with no recipients |
| `BatchTooLarge` | more recipients than `MAX_RECIPIENTS` |
| `InvalidAmount` | any non-positive amount in the batch |
| `IdenticalParties` | a recipient that is this contract's own address |
| `BatchRecipientIsContract` | a contract-address recipient when `only_eoa` is `true` |
| `Overflow` | the batch total exceeding `i128` |
| `InvalidBasisPoints` | `execute_weighted` shares containing a `0` or not summing to exactly `10_000` |

Token-level failures (for example, insufficient balance) are host errors from
the token contract and revert the entire batch; they are not converted into a
typed `Error` variant.

