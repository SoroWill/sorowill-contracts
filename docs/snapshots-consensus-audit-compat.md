# Snapshots, consensus, audit log and version compatibility

This page covers four library modules in `contracts/will/src`.
Entrypoints call them; none of them changes an existing entrypoint.

## Persistent snapshots: `snapshot_store` (#863)

- `create(env, &will) -> u32` stores the will, its sha256 checksum, the
  ledger time and the sequence. Each will keeps at most `MAX_SNAPSHOTS` (5)
  snapshots, and the oldest is evicted first. Ids start at 1 and never
  repeat.
- `get`, `list` and `delete` read and remove snapshots.
- `restore(env, will_id, id) -> Result<Will, WillError>` checks the checksum
  and the will id before returning the will:
  - `SnapshotNotFound` (78) for an unknown or evicted id;
  - `InvalidSnapshot` (76) for a corrupted entry.

  The caller saves the returned will after its own authorization checks.

## Consensus: `consensus` (#864)

- `propose(env, will_id, proposer, action, payload_hash, voters, quorum, ttl)`
  fixes the voter set (at most `MAX_VOTERS`, 20, with no duplicates) and
  the quorum (`1..=voters`). Otherwise it returns `InvalidQuorum` (82).
- `vote(env, will_id, id, voter, approve)` accepts one vote per voter.
  - A proposal **passes** when yes votes reach the quorum, and **is rejected**
    once the quorum is unreachable (`no > voters - quorum`).
  - It **expires** at `created_at + ttl` while still open.
  - Errors: `ProposalNotFound` (79), `NotAVoter` (80), `AlreadyVoted` and
    `ProposalClosed` (81).
- `tally` returns the yes, no and outstanding counts, the quorum and the
  status.
- `is_passed(env, will_id, id, action, payload_hash)` is the check to run
  before executing: a vote only authorizes the exact action and argument
  hash it was cast for.

## Audit log: `audit_log` (#872)

- `record(env, will_id, actor, action, counterparty, context)` appends an
  `AuditRecord` and publishes it as an `audit` event (topics
  `("audit", will_id)`). The record holds a global sequence number, the
  ledger time and sequence, the actor, the action symbol, an optional
  counterparty, and numeric context in a `Map<Symbol, i128>`.
- Each will keeps the newest `MAX_RECORDS_PER_WILL` (100) records on-chain.
  Events keep the full history for indexers.
- Queries:
  - `get(seq)` and `count(will_id)`;
  - `page(will_id, after, limit)`, where `after` is the last `seq` seen;
  - `by_action` and `by_actor`.

  Pages are capped at `MAX_PAGE_SIZE`.

## Version compatibility: `version_compat` (#873)

| Client version | Level |
|---|---|
| 1.0.0 to 1.2.999 | `Deprecated`: still served, the client should upgrade |
| 1.3.0 to `CONTRACT_VERSION` | `Full` |
| anything else, including newer than the contract | `IncompatibleVersion` (77) |

- `check_client(version)` returns the level, or an error.
- `check_schema(schema_version)` applies the migration bounds
  (`MIN_SUPPORTED_SCHEMA_VERSION..=CURRENT_SCHEMA_VERSION`).
- `matrix(env)` returns the table above as a contract value.
