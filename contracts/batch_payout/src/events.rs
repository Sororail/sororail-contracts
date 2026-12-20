//! Batch payout events.
//!
//! Follows the org convention in `sororail_common::events`.

use soroban_sdk::{contractevent, Address, BytesN, Vec};

/// A batch completed. Emitted once per batch, not once per recipient, by
/// `execute`, `execute_equal`, `execute_equal_split` and `execute_weighted`.
///
/// Indexers must correlate the token contract's `transfer` events in the same
/// transaction to recover each recipient and amount. This event intentionally
/// does not duplicate those transfers, keeping large payrolls compact.
#[contractevent(topics = ["batch_payout", "executed"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Executed {
    #[topic]
    pub funder: Address,
    pub token: Address,
    pub count: u32,
    pub total: i128,
    /// The caller's per-batch reference (#428), or `None`. Carried in the
    /// event data rather than as a topic so that the topic layout indexers
    /// already filter on is the same whether or not a memo is supplied.
    pub memo: Option<BytesN<32>>,
}

/// A multi-token batch completed. Emitted once per `execute_many_tokens` call.
///
/// Carries per-token totals so an indexer can reconstruct amounts per token
/// from this event alone.
#[contractevent(topics = ["batch_payout", "executed_many"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutedMany {
    #[topic]
    pub funder: Address,
    pub count: u32,
    /// One entry per token touched by the batch, in first-seen order, with the
    /// summed amount transferred for that token.
    pub token_totals: Vec<(Address, i128)>,
    /// The caller's per-batch reference, or `None`. Data, not a topic.
    pub memo: Option<BytesN<32>>,
}
