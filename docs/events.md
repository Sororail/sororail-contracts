# Events reference

SoroRail contracts emit typed `#[contractevent]` structs. This is the
human-readable index of every event: the fixed topics an indexer filters on,
the address (or position) promoted to a topic, and the remaining data fields
carried in the event body.

The table below is checked against the pinned event list in
`tests/tests/event_topics.rs` by `scripts/check_event_docs.sh`, which CI runs.
If you add, rename or remove an event, update all three in the same PR.

## Entry-point emission matrix

The following matrix lists every contract entry point that emits an event.
Views and `bump`/preview helpers are intentionally omitted because they emit
nothing. Token transfer events emitted by the token contract are not included.

| Contract | Entry point | Events emitted |
| --- | --- | --- |
| `escrow` | `init` | `Created` |
| `escrow` | `fund` | `Funded` |
| `escrow` | `release` | `Released` or `Refunded` |
| `escrow` | `refund` | `Refunded` |
| `escrow` | `dispute` | `Disputed` |
| `escrow` | `resolve` | `Resolved`, `Released` or `Refunded` |
| `escrow` | `resolve_timeout` | `Refunded` |
| `escrow` | `cancel` | `Cancelled`, `Refunded` |
| `escrow` | `extend_deadline` | `DeadlineExtended` |
| `stream` | `create` | `Created` |
| `stream` | `withdraw`, `withdraw_to` | `Withdrawn` |
| `stream` | `cancel` | `Cancelled` |
| `stream` | `top_up` | `ToppedUp` |
| `stream` | `top_up_from` | `ToppedUpFrom` |
| `stream` | `extend` | `Extended` |
| `stream` | `transfer_recipient` | `RecipientTransferred` |
| `vesting` | `create` | `Created` |
| `vesting` | `claim`, `claim_amount` | `Claimed` |
| `vesting` | `revoke` | `Revoked` |
| `vesting` | `transfer_beneficiary` | `BeneficiaryTransferred` |
| `recurring` | `authorize` | `Authorized` |
| `recurring` | `charge`, `charge_up_to` | `Charged` |
| `recurring` | `cancel` | `Cancelled` |
| `recurring` | `update_amount` | `AmountUpdated` |
| `recurring` | `pause` | `Paused` |
| `recurring` | `resume` | `Resumed` |
| `batch_payout` | `execute`, `execute_equal`, `execute_equal_split`, `execute_weighted` | `Executed` |
| `batch_payout` | `execute_many_tokens` | `ExecutedMany` |

## Topic scheme

Every event emits topics in this order:

```
[<contract>, <action>, <#[topic] fields in declaration order...>]
```

- `contract` is the crate's short name: `escrow`, `stream`, `vesting`,
  `recurring`, or `batch_payout`.
- `action` is a lower `snake_case` verb in the past tense.
- The `#[topic]` field(s) are the party the event is attributed to. Amounts are
  always data, never topics.
- The remaining fields form the data payload. A `-` in the table means the
  event has no data fields; an event with a single `#[topic]` and no data emits
  only its topics.

`contracts/common/src/events.rs` is the normative write-up of the convention;
`tests/tests/event_topics.rs` enforces the fixed-topic part mechanically.

## Table

| Contract | Event | Action topic | `#[topic]` field(s) | Data fields |
|---|---|---|---|---|
| `batch_payout` | `Executed` | `executed` | `funder` | `token`, `count`, `total`, `memo` |
| `batch_payout` | `ExecutedMany` | `executed_many` | `funder` | `count`, `token_totals`, `memo` |
| `escrow` | `Created` | `created` | `depositor` | `beneficiary`, `token`, `amount`, `deadline`, `arbiter_fee_bps`, `dispute_timeout` |
| `escrow` | `Funded` | `funded` | `depositor` | `amount` |
| `escrow` | `Released` | `released` | `beneficiary` | `amount`, `released_by` |
| `escrow` | `Refunded` | `refunded` | `depositor` | `amount`, `refunded_by` |
| `escrow` | `DeadlineExtended` | `deadline_extended` | `depositor` | `beneficiary`, `old_deadline`, `new_deadline` |
| `escrow` | `Disputed` | `disputed` | `raised_by` | `disputed_at` |
| `escrow` | `Resolved` | `resolved` | `arbiter` | `split_bps`, `to_beneficiary`, `to_depositor` |
| `escrow` | `Cancelled` | `cancelled` | `depositor` | - |
| `stream` | `Created` | `created` | `sender` | `recipient`, `token`, `rate_per_second`, `start`, `stop`, `cancellable`, `deposited` |
| `stream` | `Withdrawn` | `withdrawn` | `recipient` | `amount`, `total_withdrawn`, `destination` |
| `stream` | `Cancelled` | `cancelled` | `sender` | `settled_to_recipient`, `refunded_to_sender`, `cancelled_at` |
| `stream` | `ToppedUp` | `topped_up` | `sender` | `amount`, `new_stop`, `deposited` |
| `stream` | `ToppedUpFrom` | `topped_up_from` | `funder` | `sender`, `amount`, `new_stop`, `deposited` |
| `stream` | `Extended` | `extended` | `sender` | `added`, `old_stop`, `new_stop`, `deposited` |
| `stream` | `RecipientTransferred` | `recipient_transferred` | `from` | `to`, `withdrawn`, `available` |
| `vesting` | `Created` | `created` | `grantor` | `beneficiary`, `token`, `total`, `start`, `cliff`, `duration`, `revocable` |
| `vesting` | `BeneficiaryTransferred` | `beneficiary_transferred` | `from` | `to` |
| `vesting` | `Claimed` | `claimed` | `beneficiary` | `amount`, `total_claimed` |
| `vesting` | `Revoked` | `revoked` | `grantor` | `returned_to_grantor`, `still_claimable`, `revoked_at` |
| `recurring` | `Authorized` | `authorized` | `payer` | `payee`, `token`, `amount_per_period`, `period_seconds`, `max_periods`, `first_chargeable_at`, `valid_until` |
| `recurring` | `Charged` | `charged` | `payee` | `payer`, `amount`, `period_index`, `periods_charged`, `next_chargeable_at`, `remaining` |
| `recurring` | `ChargedUpTo` | `charged_up_to` | `payee` | `payer`, `periods`, `total`, `periods_charged`, `next_chargeable_at`, `remaining` |
| `recurring` | `Cancelled` | `cancelled` | `cancelled_by` | `periods_charged`, `cancelled_at` |
| `recurring` | `AmountUpdated` | `amount_updated` | - | `old_amount`, `new_amount`, `effective_from` |
| `recurring` | `Paused` | `paused` | `payer` | `paused_at` |
| `recurring` | `Resumed` | `resumed` | `payer` | `resumed_at`, `paused_seconds`, `next_chargeable_at` |

Every contract has at least one event; the five contracts account for 24
events in total.

## Stream authorization and events

`withdraw_to` is authorized by the stream recipient, just like `withdraw`;
the destination is only the payment address selected by that recipient. The
call emits `Withdrawn` with the destination in its data payload.

`top_up_from` is authorized by the `funder`, who signs the token transfer. The
funder does not become a stream party and gains no withdrawal or cancellation
rights. Successful calls emit `ToppedUpFrom`, with the funder as its topic and
the stream sender as data.

`stream` `Created` carries `rate_per_second` and `deposited`, so an indexer can
rebuild the stream's economics from that event alone. `deposited` always equals
`rate_per_second * (stop - start)` at creation. The payload layout is pinned by
`stream_created_payload_lays_out_the_economics` in `tests/tests/event_topics.rs`.

## Notes for indexers

- **Escrow resolution.** There is no separate full-win event. `Resolved.split_bps`
  is the beneficiary's share: `0` is a full win for the depositor, `10000` a
  full win for the beneficiary. Treat the boundaries as the full-win cases.
- **Batch payout.** `Executed` covers `execute`, `execute_equal`,
  `execute_equal_split` and `execute_weighted`, and fires once per batch, not
  once per recipient. `memo` is the caller's optional 32-byte pay-run
  reference (`Option<BytesN<32>>`); it is data, not a topic, so the topics are
  the same whether it is `None` or set. `ExecutedMany` covers
  `execute_many_tokens` and carries `token_totals` (one `(token, amount)` per
  token, first-seen order) plus the same `memo` field. Neither duplicates the
  per-recipient transfers; indexers can reconstruct per-token totals from
  `ExecutedMany` alone or join against token `transfer` events in the same
  transaction.
- **Recurring charges.** `Charged.period_index` is one-based;
  `periods_charged` is the cumulative count, and `remaining` is `null` when the
  authorization is uncapped.
- **Recurring pause and resume.** `Paused` and `Resumed` are attributed to the
  `payer`. Paused time shifts the schedule: `Resumed.next_chargeable_at` is the
  previous due date plus `paused_seconds`.
- **Recurring amount updates.** `AmountUpdated` is the one event with no
  `#[topic]` address; it is attributed only by its two fixed topics. Its new
  amount becomes effective at `effective_from`, not at the block that emitted
  the event.
- **Third-party stream top-ups.** `stream` `ToppedUpFrom` is attributed to the
  `funder`, who may be neither party to the stream. `sender` is data, not a
  topic, because the sender still receives any refund on cancellation. The
  sender's `ToppedUp` event is unchanged, so filter on `topped_up_from` to
  see third-party funding.
- **One position per instance.** Stream and vesting events carry no position-id
  topic because each deployed instance holds exactly one position (see
  [architecture.md](architecture.md)).
- **Event topics are ABI.** A changed action topic silently breaks every
  dashboard filtering on it. Only add rows; do not rename an existing action
  without a migration plan for downstream indexers.

