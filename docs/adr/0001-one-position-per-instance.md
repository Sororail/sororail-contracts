# ADR 0001: One position per contract instance

- **Status:** Accepted
- **Date:** 2026-12-18

## Context

Streams, vesting grants, escrows, and recurring authorizations each have a
small state record with a distinct lifecycle. Packing several positions into a
single contract would require position identifiers on every entry point and
event, introduce unbounded iteration, and make storage TTL management harder to
audit.

## Decision

Deploy one contract instance for one position. A factory or application keeps
the catalogue of instances; the instance owns only its position and its
associated token flow. Events therefore do not need a position-id topic.

## Consequences

The ABI stays small and authorization is explicit, storage costs are bounded,
and each instance can be archived or bumped independently. Applications that
need many positions must index the factory-created instances and batch their
own reads, rather than asking one contract to scan an unbounded collection.

