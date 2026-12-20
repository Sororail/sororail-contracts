#![forbid(unsafe_code)]
//! Workspace-wide lint on event topic naming.
//!
//! `sororail_common::events` makes the topic scheme normative: every
//! `#[contractevent]` declares its fixed topics as exactly `[contract, action]`,
//! where `contract` is the crate's short name. Indexers filter on that first
//! topic, so an event that drifts to a different name silently disappears from
//! every dashboard built on the convention.
//!
//! The convention cannot be checked from inside the type system -- the topics
//! are string literals passed to an attribute macro -- so this test reads the
//! contract sources directly. It walks every `contracts/<crate>/src` tree, so a
//! new contract crate or a new file holding events is covered without editing
//! this test.

#![allow(clippy::arithmetic_side_effects)]

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// Crates under `contracts/` that are libraries rather than contracts and so
/// must not declare events of their own. `common` mentions `#[contractevent]`
/// only inside doc comments, which the scan below already ignores.
const NON_CONTRACT_CRATES: &[&str] = &["common"];

/// One `#[contractevent(topics = [...])]` occurrence.
struct Occurrence {
    file: PathBuf,
    line: usize,
    topics: Vec<String>,
    event: Option<String>,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the tests crate lives one level below the workspace root")
        .to_path_buf()
}

/// Every contract crate directory, as `(short_name, path)`.
///
/// The short name is the directory name, which is also what the convention
/// uses as the first topic (`contracts/batch_payout` -> `"batch_payout"`).
fn contract_crates() -> Vec<(String, PathBuf)> {
    let contracts = workspace_root().join("contracts");
    let mut crates: Vec<(String, PathBuf)> = fs::read_dir(&contracts)
        .expect("contracts/ is readable")
        .map(|entry| entry.expect("directory entry is readable").path())
        .filter(|path| path.join("Cargo.toml").is_file())
        .map(|path| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .expect("crate directory name is UTF-8")
                .to_string();
            (name, path)
        })
        .collect();
    crates.sort();
    crates
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("source directory is readable") {
        let path = entry.expect("directory entry is readable").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Parses the string literals out of `topics = [ ... ]`, if present.
///
/// Returns `None` when the attribute has no `topics` list (a bare
/// `#[contractevent]`, which would fall back to the struct name and so breaks
/// the convention too).
fn parse_topics(attr: &str) -> Option<Vec<String>> {
    let after = &attr[attr.find("topics")?..];
    let open = after.find('[')?;
    let close = after.find(']')?;
    let list = &after[open + 1..close];
    Some(
        list.split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| t.trim_matches('"').to_string())
            .collect(),
    )
}

/// Every `#[contractevent ...]` attribute in the crate's `src/`, excluding
/// comments and doc comments.
fn occurrences(crate_dir: &Path) -> Vec<Occurrence> {
    let mut files = Vec::new();
    rust_files(&crate_dir.join("src"), &mut files);
    files.sort();

    let mut found = Vec::new();
    for file in files {
        let source = fs::read_to_string(&file).expect("source file is readable UTF-8");
        let lines: Vec<&str> = source.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let trimmed = lines[i].trim_start();
            if trimmed.starts_with("#[contractevent") {
                // An attribute may be wrapped over several lines by rustfmt;
                // join until the closing `)]` (or `]` for a bare attribute).
                let start = i;
                let mut attr = trimmed.to_string();
                let closed = |a: &str| a.contains(")]") || a == "#[contractevent]";
                while !closed(&attr) && i + 1 < lines.len() {
                    i += 1;
                    attr.push_str(lines[i].trim());
                }
                found.push(Occurrence {
                    file: file.clone(),
                    line: start + 1,
                    topics: parse_topics(&attr).unwrap_or_default(),
                    event: lines[i + 1..].iter().find_map(|line| {
                        line.trim_start()
                            .strip_prefix("pub struct ")
                            .and_then(|decl| {
                                decl.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                                    .next()
                            })
                            .map(str::to_string)
                    }),
                });
            }
            i += 1;
        }
    }
    found
}

fn is_snake_case(s: &str) -> bool {
    let valid_char = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    !s.is_empty() && s.chars().all(valid_char) && !s.starts_with('_') && !s.ends_with('_')
}

#[test]
fn every_event_uses_contract_then_action_topics() {
    let root = workspace_root();
    let mut violations = Vec::new();

    for (name, dir) in contract_crates() {
        for occ in occurrences(&dir) {
            let at = format!(
                "{}:{}",
                occ.file.strip_prefix(&root).unwrap_or(&occ.file).display(),
                occ.line
            );
            if NON_CONTRACT_CRATES.contains(&name.as_str()) {
                violations.push(format!("{at}: library crate `{name}` declares an event"));
                continue;
            }
            match occ.topics.as_slice() {
                [contract, action] => {
                    if *contract != name {
                        violations.push(format!(
                            "{at}: first topic is \"{contract}\", expected crate name \"{name}\""
                        ));
                    }
                    if !is_snake_case(action) {
                        violations.push(format!(
                            "{at}: action topic \"{action}\" is not lower snake_case"
                        ));
                    }
                }
                other => violations.push(format!(
                    "{at}: expected exactly two fixed topics [\"{name}\", action], found {other:?}"
                )),
            }
        }
    }

    assert!(
        violations.is_empty(),
        "event topics break the convention in sororail_common::events:\n  {}",
        violations.join("\n  ")
    );
}

#[test]
fn every_contract_crate_declares_at_least_one_event() {
    // Guards the scan itself: if a refactor moved events somewhere the walk
    // above cannot see (or changed the attribute spelling), the topic test
    // would pass vacuously. Every contract emits at least one event today.
    let silent: Vec<String> = contract_crates()
        .into_iter()
        .filter(|(name, _)| !NON_CONTRACT_CRATES.contains(&name.as_str()))
        .filter(|(_, dir)| occurrences(dir).is_empty())
        .map(|(name, _)| name)
        .collect();

    assert!(
        silent.is_empty(),
        "no #[contractevent] found in: {silent:?}"
    );
}

#[test]
fn every_public_event_has_a_pinned_topic_name() {
    let root = workspace_root();
    let mut pinned = Vec::new();

    for (name, dir) in contract_crates() {
        if NON_CONTRACT_CRATES.contains(&name.as_str()) {
            continue;
        }
        for occurrence in occurrences(&dir) {
            let event = occurrence.event.unwrap_or_else(|| {
                panic!(
                    "{}:{} has no adjacent public event struct",
                    occurrence.file.display(),
                    occurrence.line
                )
            });
            let topic = occurrence.topics.get(1).unwrap_or_else(|| {
                panic!(
                    "{}:{} has no action topic",
                    occurrence.file.display(),
                    occurrence.line
                )
            });
            pinned.push((name.clone(), event, topic.clone()));
        }
    }

    pinned.sort();
    let expected = vec![
        ("batch_payout", "Executed", "executed"),
        ("batch_payout", "ExecutedMany", "executed_many"),
        ("escrow", "Cancelled", "cancelled"),
        ("escrow", "Created", "created"),
        ("escrow", "DeadlineExtended", "deadline_extended"),
        ("escrow", "Disputed", "disputed"),
        ("escrow", "Funded", "funded"),
        ("escrow", "Refunded", "refunded"),
        ("escrow", "Released", "released"),
        ("escrow", "Resolved", "resolved"),
        ("recurring", "AmountUpdated", "amount_updated"),
        ("recurring", "Authorized", "authorized"),
        ("recurring", "Cancelled", "cancelled"),
        ("recurring", "Charged", "charged"),
        ("recurring", "ChargedUpTo", "charged_up_to"),
        ("recurring", "Paused", "paused"),
        ("recurring", "Resumed", "resumed"),
        ("stream", "Cancelled", "cancelled"),
        ("stream", "Created", "created"),
        ("stream", "Extended", "extended"),
        ("stream", "RecipientTransferred", "recipient_transferred"),
        ("stream", "ToppedUp", "topped_up"),
        ("stream", "ToppedUpFrom", "topped_up_from"),
        ("stream", "Withdrawn", "withdrawn"),
        ("vesting", "BeneficiaryTransferred", "beneficiary_transferred"),
        ("vesting", "Claimed", "claimed"),
        ("vesting", "Created", "created"),
        ("vesting", "Revoked", "revoked"),
    ]
    .into_iter()
    .map(|(contract, event, topic)| (contract.to_string(), event.to_string(), topic.to_string()))
    .collect::<Vec<_>>();

    assert_eq!(
        pinned,
        expected,
        "public event topic names changed; review indexer compatibility in {}",
        root.display()
    );
}

#[test]
fn every_event_topic_pair_is_unique_across_contracts() {
    // Action symbols such as `cancelled` are intentionally reused by different
    // contracts. The full [contract, action] pair is the topic identity used
    // by indexers, and it must identify exactly one event across the workspace.
    let mut occurrences_by_topic: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();

    for (name, dir) in contract_crates() {
        if NON_CONTRACT_CRATES.contains(&name.as_str()) {
            continue;
        }

        for occurrence in occurrences(&dir) {
            let contract = occurrence.topics.first().unwrap_or_else(|| {
                panic!(
                    "{}:{} has no contract topic",
                    occurrence.file.display(),
                    occurrence.line
                )
            });
            let action = occurrence.topics.get(1).unwrap_or_else(|| {
                panic!(
                    "{}:{} has no action topic",
                    occurrence.file.display(),
                    occurrence.line
                )
            });
            occurrences_by_topic
                .entry((contract.clone(), action.clone()))
                .or_default()
                .push(format!("{}:{}", occurrence.file.display(), occurrence.line));
        }
    }

    let duplicates: Vec<_> = occurrences_by_topic
        .into_iter()
        .filter(|(_, locations)| locations.len() > 1)
        .collect();
    assert!(
        duplicates.is_empty(),
        "event topic pairs must identify exactly one event across the workspace; duplicates: {duplicates:?}"
    );
}

#[test]
fn batch_payout_executed_follows_the_convention() {
    // batch_payout is the structurally odd one out -- stateless, no
    // `storage.rs` -- so pin its one event explicitly (#64).
    let (_, dir) = contract_crates()
        .into_iter()
        .find(|(name, _)| name == "batch_payout")
        .expect("contracts/batch_payout exists");
    let topics: Vec<Vec<String>> = occurrences(&dir).into_iter().map(|o| o.topics).collect();
    assert!(
        topics.contains(&vec!["batch_payout".to_string(), "executed".to_string()]),
        "batch_payout events: {topics:?}"
    );
}

#[test]
fn batch_payout_memo_is_event_data_not_a_topic() {
    // #428/#532: per-batch memos ride in event data, so the topics indexers
    // filter on are identical whether the memo is `None` or `Some`.
    let source = fs::read_to_string(workspace_root().join("contracts/batch_payout/src/events.rs"))
        .expect("batch_payout events.rs is readable");
    let lines: Vec<&str> = source.lines().map(str::trim).collect();
    let memo_positions: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.starts_with("pub memo:").then_some(i))
        .collect();
    assert!(!memo_positions.is_empty(), "no memo field found");
    for memo in memo_positions {
        let attribute = lines[..memo]
            .iter()
            .rev()
            .find(|l| !l.starts_with("///") && !l.starts_with("//"))
            .expect("memo is inside a struct");
        assert_ne!(*attribute, "#[topic]", "memo must not be a topic");
        assert!(
            lines[memo].contains("Option<BytesN<32>>"),
            "memo type changed: {}",
            lines[memo]
        );
    }
}

#[test]
fn stream_created_payload_lays_out_the_economics() {
    // #401: an indexer must be able to rebuild a stream's economics from the
    // `Created` event alone, without a follow-up `get()`. The payload carries
    // the rate and the span, and `deposited` is the funded total
    // (`rate_per_second * (stop - start)`). Pin the field names, their order
    // and their types so the layout cannot drift silently.
    let source = fs::read_to_string(workspace_root().join("contracts/stream/src/events.rs"))
        .expect("stream events.rs is readable");
    let body = source
        .split("pub struct Created {")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("stream::Created is declared");
    let fields: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("pub "))
        .collect();
    assert_eq!(
        fields,
        [
            "pub sender: Address,",
            "pub recipient: Address,",
            "pub token: Address,",
            "pub rate_per_second: i128,",
            "pub start: u64,",
            "pub stop: u64,",
            "pub cancellable: bool,",
            "pub deposited: i128,",
        ],
        "stream::Created data layout changed; update docs/events.md and indexers"
    );
}

#[test]
fn stream_withdrawn_payload_names_the_destination() {
    // #391: `withdraw_to` pays an address other than the recipient, so the
    // `Withdrawn` payload carries the `destination` while the recipient stays
    // the indexed topic. Pin the field names, order and types.
    let source = fs::read_to_string(workspace_root().join("contracts/stream/src/events.rs"))
        .expect("stream events.rs is readable");
    let body = source
        .split("pub struct Withdrawn {")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("stream::Withdrawn is declared");
    let lines: Vec<&str> = body.lines().map(str::trim).collect();
    let fields: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| line.starts_with("pub "))
        .collect();
    assert_eq!(
        fields,
        [
            "pub recipient: Address,",
            "pub amount: i128,",
            "pub total_withdrawn: i128,",
            "pub destination: Address,",
        ],
        "stream::Withdrawn data layout changed; update docs/events.md and indexers"
    );
    // Only the recipient is a topic; the destination is data.
    let topic_fields: Vec<&str> = lines
        .windows(2)
        .filter(|pair| pair[0] == "#[topic]")
        .map(|pair| pair[1])
        .collect();
    assert_eq!(topic_fields, ["pub recipient: Address,"]);
}

#[test]
fn vesting_claimed_payload_carries_partial_claim_progress() {
    // #555: partial claims share `claim_internal`, so every claim -- the full
    // sweep `claim` or a partial `claim_amount` -- emits the same `Claimed`
    // payload. An indexer watching two partial claims needs `amount` (this
    // claim) and `total_claimed` (cumulative after this call) to rebuild the
    // beneficiary's progress without a follow-up `get()`. Pin the field names,
    // order and types so the layout cannot drift silently.
    let source = fs::read_to_string(workspace_root().join("contracts/vesting/src/events.rs"))
        .expect("vesting events.rs is readable");
    let body = source
        .split("pub struct Claimed {")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("vesting::Claimed is declared");
    let lines: Vec<&str> = body.lines().map(str::trim).collect();
    let fields: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|line| line.starts_with("pub "))
        .collect();
    assert_eq!(
        fields,
        [
            "pub beneficiary: Address,",
            "pub amount: i128,",
            "pub total_claimed: i128,",
        ],
        "vesting::Claimed data layout changed; update docs/events.md and indexers"
    );
    // Only the beneficiary is a topic; the per-claim amount and the running
    // total are data.
    let topic_fields: Vec<&str> = lines
        .windows(2)
        .filter(|pair| pair[0] == "#[topic]")
        .map(|pair| pair[1])
        .collect();
    assert_eq!(topic_fields, ["pub beneficiary: Address,"]);
}
