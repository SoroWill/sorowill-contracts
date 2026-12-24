use soroban_sdk::{contracterror, contracttype};

/// High-level classification of a [`WillError`] (#709).
///
/// Allows callers, indexers, and client SDKs to distinguish expected
/// caller/validation errors from internal or system-level failures.
#[contracttype]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ErrorCategory {
    /// Caller, input, authorization, or will-state precondition failure.
    User,
    /// Internal invariant, storage/schema, or resource-limit failure.
    System,
}

/// Errors returned by the SoroWill contract.
///
/// Every error variant is surfaced to callers as a `#[contracterror]` so that
/// SDK and client code can match on a stable numeric code instead of parsing
/// panic messages.
///
/// # Documentation convention
///
/// Each variant below documents, in order:
/// 1. **Cause** — the condition that raises the error.
/// 2. **Recovery** — what the caller should do to proceed.
/// 3. **Example** — a short scenario showing the failure.
///
/// # Example: matching on an error code
///
/// ```ignore
/// match client.try_release_inheritance(&will_id) {
///     Err(Ok(WillError::GracePeriodNotExpired)) => {
///         // Wait until the grace period elapses, then retry.
///     }
///     Err(Ok(WillError::NotOwner)) => {
///         // Call from the owner's address.
///     }
///     other => other,
/// }
/// ```
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum WillError {
    /// No will exists for the given identifier.
    ///
    /// **Cause:** the `will_id` was never created, or was removed.
    /// **Recovery:** verify the id via `get_will`/`get_wills` before retrying.
    /// **Example:** calling `release_inheritance(999)` when no will `999` exists.
    WillNotFound = 1,
    /// The caller is not the owner of the will.
    ///
    /// **Cause:** the transaction was signed by an address other than the will's
    /// owner.
    /// **Recovery:** resubmit the call from the owner's address.
    /// **Example:** a beneficiary calls `update_beneficiaries`.
    NotOwner = 2,
    /// The requested action requires the will to be `Active`. Also returned by
    /// `update_beneficiaries` while the will is `Triggered`: the beneficiary
    /// list is frozen during a grace period; call `emergency_checkin` first to
    /// make it editable again (#732).
    ///
    /// **Cause:** the will is in a state (e.g. `Triggered`, `Released`,
    /// `Cancelled`) that does not permit the action.
    /// **Recovery:** check `get_will` status; if `Triggered`, call
    /// `emergency_checkin` to return to `Active` before retrying.
    /// **Example:** calling `update_beneficiaries` on a `Triggered` will.
    WillNotActive = 3,
    /// The requested action requires the will to be `Triggered`.
    ///
    /// **Cause:** the action (e.g. `release_inheritance`) was attempted while
    /// the will is not `Triggered`.
    /// **Recovery:** trigger the will first (via `trigger_will` or guardian
    /// quorum) and wait for the grace period.
    /// **Example:** calling `release_inheritance` on an `Active` will.
    WillNotTriggered = 4,
    /// `release_inheritance` was called before the grace period elapsed.
    ///
    /// **Cause:** the grace period after triggering has not yet passed.
    /// **Recovery:** wait until the grace period deadline, then retry.
    /// **Example:** releasing immediately after `trigger_will`.
    GracePeriodNotExpired = 5,
    /// `emergency_checkin` (or `guardian_cancel_trigger`) was called after the
    /// grace period already elapsed.
    ///
    /// **Cause:** the grace period has already expired, so the will can no
    /// longer be cancelled by check-in.
    /// **Recovery:** the will is releasable; proceed with
    /// `release_inheritance` instead.
    /// **Example:** calling `emergency_checkin` after the grace period ended.
    GracePeriodExpired = 6,
    /// Beneficiary percentages did not sum to exactly 10,000.
    ///
    /// **Cause:** the `Percentage` allocations do not total 10,000 basis
    /// points (100%).
    /// **Recovery:** adjust the percentages so they sum to exactly 10,000.
    /// **Example:** two beneficiaries at 5,000 and 4,000 (total 9,000).
    InvalidPercentages = 7,
    /// The guardian has already voted to trigger this will.
    ///
    /// **Cause:** the same guardian called `guardian_trigger` twice.
    /// **Recovery:** no action needed; the vote is already counted. Wait for
    /// other guardians to reach quorum.
    /// **Example:** a guardian re-submitting `guardian_trigger`.
    AlreadyVoted = 8,
    /// The caller is not a designated guardian of this will.
    ///
    /// **Cause:** the caller's address is not in the will's guardian list.
    /// **Recovery:** call from a designated guardian address.
    /// **Example:** a random address calls `guardian_trigger`.
    NotGuardian = 9,
    /// `trigger_will` was called before the check-in deadline passed.
    ///
    /// **Cause:** the owner's check-in deadline has not yet elapsed.
    /// **Recovery:** wait until the check-in deadline, then retry.
    /// **Example:** triggering a will whose owner just checked in.
    CheckinNotDue = 10,
    /// An amount of zero (or less) was supplied where a positive amount is required.
    ///
    /// **Cause:** a zero amount was passed to an operation requiring a positive
    /// value.
    /// **Recovery:** supply a strictly positive amount.
    /// **Example:** `create_will` with a `FixedAmount` allocation of `0`.
    ZeroAmount = 11,
    /// Too many beneficiaries (or guardians/tokens) were supplied, or the list
    /// was empty. A will may name at most `MAX_BENEFICIARIES` (10)
    /// beneficiaries; see the README FAQ for why the cap exists.
    /// A list-length cap was exceeded. Raised by:
    /// - a `beneficiaries` list that is empty or longer than
    ///   `MAX_BENEFICIARIES` — `create_will`, `update_beneficiaries`,
    ///   `update_will_settings` and each `batch_create_wills` spec;
    /// - a `renounce_beneficiary` call that would leave the will with no
    ///   beneficiaries at all: the last remaining beneficiary cannot renounce,
    ///   because a will with an empty list would have nobody for
    ///   `release_inheritance` to pay (#361);
    /// - a `guardians` list longer than `MAX_GUARDIANS` — from
    ///   `assert_valid_guardians`, reached by every entry point that installs
    ///   or replaces a guardian list;
    /// - a `batch_create_wills` spec list that is empty or longer than
    ///   `BATCH_MAX`.
    ///
    /// Token-list bounds are deliberately *not* reported here: an empty or
    /// over-long `tokens` list raises [`WillError::InvalidTokenCount`] (#390).
    ///
    /// **Recovery:** trim the offending list to within its cap (and keep at
    /// least one beneficiary).
    /// **Example:** `create_will` with 11 beneficiaries.
    TooManyBeneficiaries = 12,
    /// The requested action requires the will to be `Released` or `Cancelled`.
    ///
    /// **Cause:** the action was attempted on a will that has not settled.
    /// **Recovery:** wait until the will is released or cancelled.
    /// **Example:** querying settlement-only data on an `Active` will.
    WillNotSettled = 13,
    /// The requested action requires the will to be `Released`.
    ///
    /// **Cause:** the action was attempted on a will that is not `Released`.
    /// **Recovery:** release the will first, then retry.
    /// **Example:** calling a released-only action on a `Triggered` will.
    WillNotReleased = 23,
    /// Cannot merge: both wills must be owned by the same address.
    ///
    /// **Cause:** the two wills passed to `merge_wills` have different owners.
    /// **Recovery:** merge only wills owned by the same address.
    /// **Example:** merging will A (owner X) with will B (owner Y).
    NotSameOwner = 24,
    /// Cannot merge: one or both wills are not in Active status.
    ///
    /// **Cause:** at least one of the wills being merged is not `Active`.
    /// **Recovery:** merge only `Active` wills.
    /// **Example:** merging a will that is already `Triggered`.
    WillNotBothActive = 14,
    /// Cannot merge: same will id provided for both wills.
    ///
    /// **Cause:** `merge_wills` was called with identical ids.
    /// **Recovery:** supply two distinct will ids.
    /// **Example:** `merge_wills(5, 5)`.
    SameWillId = 15,
    /// Cannot merge: merging would result in too many beneficiaries or guardians.
    ///
    /// **Cause:** the combined beneficiary or guardian list would exceed its
    /// cap.
    /// **Recovery:** reduce the lists before merging.
    /// **Example:** merging two wills with 6 beneficiaries each (12 > 10).
    MergeWouldExceedLimits = 16,
    /// A check-in or grace period was zero, or long enough that the resulting
    /// deadline could not be represented as a ledger timestamp.
    ///
    /// **Cause:** the supplied period is `0` or overflows the timestamp range.
    /// **Recovery:** supply a positive, representable period.
    /// **Example:** `create_will` with a check-in period of `0`.
    InvalidPeriod = 25,
    /// The same address was supplied more than once in a guardian list.
    ///
    /// **Cause:** a guardian address appears twice in the list.
    /// **Recovery:** de-duplicate the guardian list.
    /// **Example:** `update_guardians([G, G])`.
    DuplicateGuardian = 26,
    /// The guardian-list cooldown has not yet elapsed; guardian_trigger is
    /// blocked until the cooldown period passes after the last guardian-list
    /// change.
    ///
    /// **Cause:** a guardian-list change happened recently and the cooldown is
    /// still active.
    /// **Recovery:** wait for the cooldown to elapse, then retry.
    /// **Example:** `guardian_trigger` right after `update_guardians`.
    GuardianCooldownActive = 27,
    /// The owner cannot designate themselves as a guardian of their own will.
    ///
    /// **Cause:** the owner's address appears in the guardian list.
    /// **Recovery:** remove the owner from the guardian list.
    /// **Example:** `update_guardians([owner, G])`.
    OwnerCannotBeGuardian = 17,
    /// A beneficiary is not found in the will's beneficiary list.
    ///
    /// **Cause:** the referenced beneficiary address is not present.
    /// **Recovery:** use an address that is in the beneficiary list.
    /// **Example:** `renounce_beneficiary` for an unknown address.
    BeneficiaryNotFound = 18,
    /// Keeper bounty basis points exceed the maximum allowed (100 bps/1%).
    ///
    /// **Cause:** the configured keeper bounty is above 100 bps.
    /// **Recovery:** set the bounty to at most 100 bps.
    /// **Example:** `update_will_settings` with a bounty of 200 bps.
    KeeperBountyExceedsMax = 19,
    /// `guardian_threshold` lies outside the range the will's guardian list can
    /// actually reach.
    ///
    /// Quorum in `guardian_trigger` / `guardian_cancel_trigger` is compared
    /// against the **accumulated vote weight** of the consenting guardians, not
    /// against a head count, so the reachable maximum depends on how the list
    /// was installed:
    /// - unweighted lists — `create_will`, `update_guardians` and
    ///   `update_will_settings` give every guardian weight 1, so the valid
    ///   range is `1..=guardians.len()`;
    /// - weighted lists — `update_guardians_weighted` validates against
    ///   `1..=sum(guardian weights)`.
    ///
    /// A threshold of 0, or one above the reachable maximum, is rejected there.
    /// `update_guardians_weighted` also raises it for any `GuardianSpec` whose
    /// `weight` is `0`: zero weights are rejected, not normalised to `1` (#489).
    /// The same error is also raised when *shrinking* a non-empty guardian list
    /// would leave the will's already-stored `guardian_threshold`
    /// permanently unreachable, and when `update_guardians_weighted` is called
    /// without a threshold on a list whose total weight is below the stored
    /// one. An empty guardian list disables the mechanism, so no threshold is
    /// checked in that case.
    ///
    /// **Recovery:** set a threshold within `1..=reachable maximum`, or grow the
    /// guardian list/weights so the stored threshold is reachable.
    /// **Example:** a 2-guardian list with `guardian_threshold = 3`.
    InvalidGuardianThreshold = 20,
    /// The sum of every `Allocation::FixedAmount` entry on a will exceeds the
    /// will's **primary-token** balance (`Will::token`, the first entry of the
    /// `tokens` list). Secondary tokens are not drawn on to satisfy a fixed
    /// amount, so they never contribute to this check (#384).
    ///
    /// `assert_valid_allocations` rejects only that over-commitment. A will
    /// whose `FixedAmount` entries do *not* exactly account for the whole
    /// primary-token balance is deliberately allowed: the unallocated headroom
    /// is what a later `add_hashed_beneficiary` call reserves for a
    /// not-yet-disclosed beneficiary (#181/#186), and if none is ever added the
    /// leftover is refunded to the owner at release time
    /// (`events::leftover_refunded`, #383) rather than stranded in the
    /// contract. Every `Percentage` share, by contrast, must still sum to
    /// exactly 10,000 basis points, or `InvalidPercentages` is raised.
    ///
    /// **Recovery:** reduce the fixed amounts so they fit within the primary
    /// token balance.
    /// **Example:** a 100-token balance with fixed allocations totalling 150.
    FixedAmountExceedsBalance = 21,
    /// A supplied token address does not respond to a read-only `decimals()`
    /// probe, indicating it is not a valid SEP-41 token.
    ///
    /// **Cause:** the token address is not a valid SEP-41 token.
    /// **Recovery:** supply a valid SEP-41 token address.
    /// **Example:** passing a non-token contract address in `tokens`.
    InvalidToken = 28,
    /// The same beneficiary address was supplied more than once.
    ///
    /// **Cause:** a beneficiary address appears twice in the list.
    /// **Recovery:** de-duplicate the beneficiary list.
    /// **Example:** `create_will` with the same beneficiary twice.
    DuplicateBeneficiary = 29,
    /// `confirm_will` was called on a will that is not `PendingConfirmation`.
    ///
    /// **Cause:** the will is not awaiting confirmation.
    /// **Recovery:** only call `confirm_will` on a `PendingConfirmation` will.
    /// **Example:** confirming an already-`Active` will.
    WillNotConfirmed = 30,
    /// `confirm_will` was called after the confirmation deadline elapsed.
    ///
    /// **Cause:** the confirmation window has closed.
    /// **Recovery:** the will can no longer be confirmed; create a new will.
    /// **Example:** confirming after the confirmation deadline.
    ConfirmationWindowExpired = 31,
    /// `get_wills` was called with more ids than `MAX_GET_WILLS_IDS`.
    ///
    /// **Cause:** the id list exceeds the batch cap.
    /// **Recovery:** split the query into smaller batches.
    /// **Example:** `get_wills` with more than `MAX_GET_WILLS_IDS` ids.
    TooManyIds = 32,
    /// `split_will` was asked to move more of a token than the will
    /// currently holds of it.
    ///
    /// **Cause:** the split amount exceeds the will's balance of that token.
    /// **Recovery:** reduce the split amount to within the balance.
    /// **Example:** splitting 150 tokens from a will holding 100.
    InsufficientBalance = 33,
    /// `split_will` was called with an empty beneficiary-to-split list, or a
    /// split that would leave the source or new will with an invalid state.
    ///
    /// **Cause:** the split spec is empty or would produce an invalid will.
    /// **Recovery:** supply a non-empty, valid split spec.
    /// **Example:** `split_will` with an empty beneficiary list.
    InvalidSplit = 34,
    /// `reveal_and_claim` was called with a pre-image that does not match any
    /// stored `HashedBeneficiary` commitment on the will.
    InvalidPreimage = 35,
    /// `reveal_and_claim` was called for a hashed beneficiary slot that has
    /// already been claimed.
    AlreadyClaimed = 36,
    /// An owner or beneficiary index list is already at
    /// `MAX_WILLS_PER_INDEX` and cannot accept another will id.
    TooManyWills = 37,
    /// A guardian has not accepted their role and cannot vote.
    GuardianNotConsented = 38,
    /// `distribute` computed per-beneficiary shares that do not add up to
    /// the will's balance for some token. Aborts the release rather than
    /// silently leaving (or over-paying) funds in the contract (#456).
    DistributionMismatch = 39,
    /// A stored will could not be decoded as the current `Will` layout or any
    /// known legacy layout (see `migration.rs`).
    ///
    /// #751 — previously also `= 39`, colliding with `DistributionMismatch`:
    /// a hard compile error (duplicate discriminant), found while fixing
    /// unrelated issues in this same file and corrected alongside them since
    /// nothing else in this repo could compile until it was.
    UnsupportedSchemaVersion = 51,
    /// Cannot merge: the two wills' primary tokens differ, so summing their
    /// legacy `balance` fields would be nonsensical.
    ///
    /// #751 — previously also `= 39`; see `UnsupportedSchemaVersion` above.
    PrimaryTokenMismatch = 52,
    /// The same token address was supplied more than once in a `tokens`
    /// list. `create_will` documents each token address as unique, and a
    /// duplicated entry would make the legacy `balance` mirror disagree with
    /// the accumulated `balances` map (#350).
    DuplicateToken = 40,
    /// A `batch_check_in` call supplied more will ids than
    /// `batch_check_in_limit::MAX_BATCH_CHECK_IN` (50).
    BatchTooLarge = 41,
    /// The `tokens` list supplied to `create_will`, `clone_will`, `split_will`
    /// or `batch_create_wills` was empty, or held more than `MAX_TOKENS`
    /// entries (#390). Also raised by `top_up` when the token being topped up
    /// is not already in the will's `balances` map and that map already holds
    /// `MAX_TOKENS` distinct tokens, since each new entry is another storage
    /// read on every release or refund (#358); topping up a token the will
    /// already holds stays allowed at the cap.
    InvalidTokenCount = 42,
    /// `reveal_and_claim` was called with a pre-image that is not exactly
    /// `SHA256_DIGEST_LEN` bytes. A shorter or longer pre-image could never
    /// hash to a stored 32-byte commitment, so it is rejected before the
    /// digest is computed (#370).
    InvalidPreimageLength = 43,
    /// A hashed-beneficiary commitment was not exactly `SHA256_DIGEST_LEN`
    /// bytes and therefore could never be matched by a pre-image (#371).
    InvalidCommitmentLength = 44,
    /// The same commitment hash is already registered on this will, making
    /// the second slot unreachable by `reveal_and_claim` (#371).
    DuplicateCommitment = 45,
    /// `reveal_and_claim` was called with a pre-image whose first 32 bytes are
    /// not a valid Soroban address, or that decode to an address other than
    /// `claimant`. The pre-image is public (it sits in the transaction
    /// arguments, in simulation results, and in the mempool), so without this
    /// binding any third party who observes it could replay it with their own
    /// address as `claimant` and take the reserved share before the real
    /// beneficiary does (#369).
    PreimageAddressMismatch = 46,
    /// `merge_wills` was called while either will still carried hashed
    /// beneficiaries that had not revealed. `merge_beneficiaries` only merges
    /// *visible* beneficiaries, so the consumed will's commitments and their
    /// committed percentages would be dropped while its balance moved to the
    /// survivor — silently stranding those beneficiaries' claim (#380).
    MergeWithHashedBeneficiaries = 47,
    /// A `batch_check_in` `will_ids` list named the same will more than once,
    /// so one will would otherwise be processed — and emit a redundant
    /// `check_in` event — up to `MAX_BATCH_CHECK_IN` times in a single call,
    /// making the reported count meaningless (#355).
    DuplicateWillId = 48,
    /// `accept_guardian_role` was called by a guardian who had already
    /// `Rejected` the role. `Rejected` is terminal for a guardian entry: they
    /// can only be asked again if the owner re-appoints them through
    /// `update_guardians` / `update_guardians_weighted`, which resets the list
    /// to `Pending` (#374).
    InvalidConsentTransition = 49,
    /// `retry_failed_payout` was called for a `(will_id, token, recipient)`
    /// tuple with no recorded failed payout — either it was never recorded,
    /// it was already retried successfully, or the arguments do not match any
    /// payout `distribute` attempted (#459).
    NoFailedPayout = 50,
    /// `update_guardians`, `update_guardians_weighted` or the guardian branch
    /// of `update_will_settings` was called while guardian-cancel votes were
    /// still recorded against the current guardian list. Replacing the list
    /// would wipe those votes and let a fresh trigger bypass a cancel that was
    /// accumulating against it, so the update is refused (#488).
    GuardianCancelInProgress = 53,
    /// A schema migration produced a will that violates a structural
    /// invariant (the version did not advance by exactly one step, a
    /// `Triggered` will has no `trigger_time`, a vote tally exceeds the
    /// guardian list, or the list caps / percentage total are exceeded), so
    /// the migrated state is rejected instead of being persisted (#596).
    MigrationInvariantViolation = 54,
    /// `distribute` was asked to pay out more transfers than the
    /// `MAX_RELEASE_PAYOUTS` budget (beneficiaries x tokens) allows, so the
    /// release is rejected up front instead of running out of Soroban
    /// transaction resources partway through the payout loop (#597).
    DistributionTooLarge = 55,
    /// A pagination cursor string was malformed and could not be decoded into
    /// a valid cursor. Cursors are opaque, contract-produced values; a caller
    /// that supplies a truncated, corrupted or otherwise ill-formed string is
    /// rejected with this error instead of being parsed, so a bad cursor can
    /// never reach the pagination logic and cause a panic (#655).
    InvalidCursor = 56,
    /// `merge_wills` was called with a will that is already `Released` (or
    /// otherwise not `Active`). Merging a released will into an active one
    /// would let the distribution logic process the same beneficiary twice,
    /// so both wills must be `Active` before a merge is accepted (#656).
    MergeWithReleasedWill = 57,
    /// A beneficiary (or hashed-beneficiary claimant) address is invalid for
    /// receiving payouts — for example, the contract's own address, which would
    /// lock distributed funds inside the contract with no withdrawal path (#711).
    InvalidBeneficiaryAddress = 58,
    /// A balance would exceed [`crate::MAX_BALANCE`] for a single token: either
    /// a deposit (`create_will`, `clone_will`, `batch_create_wills`,
    /// `top_up`) or a merged total (`merge_wills`) lands above the cap. The
    /// cap keeps every balance sum far inside `i128` (#716).
    BalanceExceedsMax = 59,
    /// `release_inheritance` was called for a will that is already `Released`
    /// or `Settled`. A repeat call must fail clearly instead of attempting a
    /// second distribution of funds that have already been paid out (#739).
    AlreadyReleased = 60,
    /// `set_guardian_cooldown` was called with a `days` value below the
    /// cooldown currently in effect. The cooldown may only be increased, never
    /// decreased, so a guardian-list change cannot be used to shorten a
    /// cooldown that is already protecting the will (#721).
    GuardianCooldownCannotDecrease = 61,
    /// `reveal_and_claim` was called with a pre-image whose salt (the last 32
    /// bytes) is all zero. An all-zero salt is the first value an attacker
    /// would try, so it is rejected before the commitment hash is even
    /// compared (#623).
    WeakPreimageSalt = 62,
    /// The owner's address was supplied in the beneficiary list. Allowing the
    /// owner to also be a beneficiary would let the address controlling the
    /// will also claim its funds, a circular claim that is rejected instead
    /// (#720).
    OwnerCannotBeBeneficiary = 63,
    /// A check-in (or other `last_checkin`-advancing) operation computed a
    /// ledger timestamp earlier than the will's currently stored
    /// `last_checkin`. `last_checkin` must only move forward (#706).
    InvalidTimestamp = 64,
    /// A token transfer failed — for example because the token is paused or
    /// the recipient account is frozen — and is surfaced as this error instead
    /// of an opaque host abort (#704).
    TokenTransferFailed = 65,
    /// Adding a guardian's weight to the running vote-weight total would
    /// overflow `u32`. Rejected rather than wrapped, so a set of weights that
    /// cannot be counted can never reach a threshold by accident (#620).
    GuardianWeightOverflow = 66,
    /// `release_inheritance` was called for a will whose release is already in
    /// progress. Soroban invocations are atomic, but a token contract invoked
    /// mid-release could call back into the will contract; this lock makes
    /// that re-entrant release fail explicitly instead of relying only on the
    /// status re-check (#586).
    ReleaseInProgress = 67,
    /// An internal division used a zero divisor. Surfaced as a clear error
    /// instead of panicking the host on the division itself (#802).
    DivisionByZero = 68,
    /// An admin is already configured (#879/#880).
    AdminAlreadySet = 69,
    /// The caller is not the admin, or no admin has been set.
    NotAdmin = 70,
    /// An address on the blacklist cannot create wills or be a beneficiary (#880).
    AddressBlacklisted = 71,
    /// The whitelist is enabled and the address is not on it (#879).
    AddressNotWhitelisted = 72,
    /// Decryption failed: the ciphertext's embedded key-id/checksum does not
    /// match the provided key, or the ciphertext is malformed (#923).
    DecryptionFailed = 73,
    /// Decompression failed: the compressed buffer's header or encoded run
    /// stream is malformed or inconsistent (#924).
    DecompressionFailed = 74,
    /// A migration tool operation was asked to run on an unsupported or
    /// out-of-range target schema version (#925).
    InvalidMigrationTarget = 75,
    /// A snapshot could not be restored because it fails its own consistency
    /// check (e.g. a tampered or truncated checksum) (#926).
    InvalidSnapshot = 76,
    /// No pool exists for the given identifier (#966).
    PoolNotFound = 77,
    /// A pool was created with an empty member list, or with a member list
    /// larger than `MAX_POOL_MEMBERS` (#966).
    InvalidPoolMembers = 78,
    /// A pool allocation or rebalance would assign more than the pool's total
    /// capacity, or a member weight of zero was supplied (#966).
    InvalidPoolAllocation = 79,
    /// A priority queue operation was attempted while the queue was already
    /// at its configured capacity.
    QueueFull = 80,
    /// A durable snapshot lookup found no snapshot for the given id.
    NoDurableSnapshot = 81,
    /// A durable snapshot's integrity check (checksum/consistency) failed.
    IntegrityCheckFailed = 82,
    /// A batch of storage operations meant to be applied atomically could
    /// not be applied as a unit and was rolled back.
    AtomicOperationFailed = 83,
    /// A consensus proposal vote was cast by fewer than the required quorum
    /// of voters, or with an invalid quorum configuration.
    InvalidQuorum = 84,
    /// No consensus proposal exists for the given identifier.
    ProposalNotFound = 85,
    /// The consensus proposal has already been finalized (approved,
    /// rejected, or expired) and can no longer be voted on.
    ProposalClosed = 86,
    /// The caller is not registered as an eligible voter for this proposal.
    NotAVoter = 87,
    /// No stored snapshot exists for the given identifier.
    SnapshotNotFound = 88,
    /// The requested migration/version target is incompatible with the
    /// contract's current schema version.
    IncompatibleVersion = 89,
    /// A timelock was scheduled with a delay outside the allowed range.
    InvalidTimelockDelay = 90,
    /// No pending timelocked operation exists for the given identifier.
    TimelockNotFound = 91,
    /// The caller is not the scheduler recorded for this timelocked
    /// operation.
    NotTimelockScheduler = 92,
    /// The per-owner will quota (#963) has been reached.
    QuotaExceeded = 93,
    /// The caller does not hold the role/permission required by this guard.
    NotAuthorized = 94,
    /// The access-control roles for this will have already been
    /// initialized and cannot be initialized again.
    RolesAlreadyInitialized = 95,
    /// The caller has exceeded the configured rate limit for this
    /// operation.
    RateLimitExceeded = 96,
    /// The call was made outside its configured allowed operation window.
    OutsideOperationWindow = 97,
    /// No signing key has been registered for this will/operation.
    SigningKeyNotSet = 98,
    /// The provided signature's nonce has already been used.
    ReplayedNonce = 99,
    /// The multisig configuration (threshold/signers) is invalid.
    InvalidMultisigConfig = 100,
    /// The caller is not a registered signer for this multisig
    /// configuration.
    NotMultisigSigner = 101,
    /// No pending multisig operation exists for the given identifier.
    MultisigOpNotFound = 102,
    /// The multisig operation does not yet have enough approvals to meet
    /// its quorum.
    MultisigQuorumNotMet = 103,
    /// No recovery key has been registered for this will.
    RecoveryKeyNotSet = 104,
    /// The provided recovery key or proof is invalid.
    InvalidRecoveryKey = 105,
    /// A recovery request exists but its waiting period has not elapsed.
    RecoveryNotReady = 106,
    /// The provided replay-protection nonce has already been consumed.
    NonceAlreadyUsed = 107,
    /// The will's cached state is stale relative to the latest ledger and
    /// must be refreshed before this operation can proceed.
    StaleWillState = 108,
    /// A sandwich-attack pattern was detected around this operation.
    SandwichDetected = 109,
    /// The realized price/amount exceeds the caller's configured slippage
    /// tolerance.
    SlippageExceeded = 110,
    /// The transaction's deadline/expiry has already passed.
    TxExpired = 111,
    /// The caller's identity has not passed the required verification
    /// check.
    IdentityNotVerified = 112,
    /// The caller is rate-limited (sybil-resistance guard).
    RateLimited = 113,
    /// The deposit amount is below the minimum required by the sybil
    /// guard.
    DepositTooSmall = 114,
    /// Suspected MEV (front-running/back-running) activity blocked this
    /// operation.
    MevSuspected = 115,
    /// This operation was blocked because it was detected as part of a
    /// flash-loan attack pattern.
    FlashLoanBlocked = 116,
    /// The contract has been sunset/deprecated and no longer accepts this
    /// operation.
    ContractSunset = 117,
    /// No commit-reveal commitment exists for the given identifier.
    CommitmentNotFound = 118,
    /// The reveal was submitted before the commitment's reveal window
    /// opened.
    RevealTooEarly = 119,
    /// The commit-reveal commitment's reveal window has expired.
    CommitmentExpired = 120,
    /// The revealed value does not match its commitment hash.
    CommitmentMismatch = 121,
    /// The caller is throttled and must wait before retrying this
    /// operation.
    Throttled = 122,
    /// The requested version/branch operation conflicts with the current
    /// version history.
    VersionConflict = 123,
    /// No version/branch snapshot exists for the given identifier.
    VersionNotFound = 124,
    /// No checkpoint exists for the given identifier.
    CheckpointNotFound = 125,
    /// This operation conflicts with another operation's exclusive
    /// isolation lock.
    IsolationConflict = 126,
    /// No recovery point exists to restore from.
    NoRecoveryPoint = 127,
    /// The recovery point's integrity verification failed.
    RecoveryVerificationFailed = 128,
}

impl WillError {
    /// Classifies this error as either a [`ErrorCategory::User`] (validation,
    /// authorization, or state precondition) or [`ErrorCategory::System`]
    /// (internal invariant, storage/schema, or resource-budget failure) (#709).
    pub const fn category(&self) -> ErrorCategory {
        match self {
            Self::DistributionMismatch
            | Self::UnsupportedSchemaVersion
            | Self::MigrationInvariantViolation
            | Self::DistributionTooLarge
            | Self::InvalidTimestamp
            | Self::TokenTransferFailed
            | Self::ReleaseInProgress
            | Self::DecryptionFailed
            | Self::DecompressionFailed
            | Self::InvalidSnapshot
            | Self::NoDurableSnapshot
            | Self::IntegrityCheckFailed
            | Self::AtomicOperationFailed
            | Self::QueueFull
            | Self::IncompatibleVersion
            | Self::RolesAlreadyInitialized
            | Self::StaleWillState
            | Self::ContractSunset
            | Self::CheckpointNotFound
            | Self::IsolationConflict
            | Self::NoRecoveryPoint
            | Self::RecoveryVerificationFailed
            | Self::DivisionByZero => ErrorCategory::System,

            Self::WillNotFound
            | Self::NotOwner
            | Self::WillNotActive
            | Self::WillNotTriggered
            | Self::GracePeriodNotExpired
            | Self::GracePeriodExpired
            | Self::InvalidPercentages
            | Self::AlreadyVoted
            | Self::NotGuardian
            | Self::CheckinNotDue
            | Self::ZeroAmount
            | Self::TooManyBeneficiaries
            | Self::WillNotSettled
            | Self::WillNotReleased
            | Self::NotSameOwner
            | Self::WillNotBothActive
            | Self::SameWillId
            | Self::MergeWouldExceedLimits
            | Self::InvalidPeriod
            | Self::DuplicateGuardian
            | Self::GuardianCooldownActive
            | Self::OwnerCannotBeGuardian
            | Self::BeneficiaryNotFound
            | Self::KeeperBountyExceedsMax
            | Self::InvalidGuardianThreshold
            | Self::FixedAmountExceedsBalance
            | Self::InvalidToken
            | Self::DuplicateBeneficiary
            | Self::WillNotConfirmed
            | Self::ConfirmationWindowExpired
            | Self::TooManyIds
            | Self::InsufficientBalance
            | Self::InvalidSplit
            | Self::InvalidPreimage
            | Self::AlreadyClaimed
            | Self::TooManyWills
            | Self::GuardianNotConsented
            | Self::PrimaryTokenMismatch
            | Self::DuplicateToken
            | Self::BatchTooLarge
            | Self::InvalidTokenCount
            | Self::InvalidPreimageLength
            | Self::InvalidCommitmentLength
            | Self::DuplicateCommitment
            | Self::PreimageAddressMismatch
            | Self::MergeWithHashedBeneficiaries
            | Self::DuplicateWillId
            | Self::InvalidConsentTransition
            | Self::NoFailedPayout
            | Self::GuardianCancelInProgress
            | Self::InvalidCursor
            | Self::MergeWithReleasedWill
            | Self::InvalidBeneficiaryAddress
            | Self::BalanceExceedsMax
            | Self::AlreadyReleased
            | Self::GuardianCooldownCannotDecrease
            | Self::WeakPreimageSalt
            | Self::OwnerCannotBeBeneficiary
            | Self::AdminAlreadySet
            | Self::NotAdmin
            | Self::AddressBlacklisted
            | Self::AddressNotWhitelisted
            | Self::InvalidMigrationTarget
            | Self::GuardianWeightOverflow
            | Self::PoolNotFound
            | Self::InvalidPoolMembers
            | Self::InvalidPoolAllocation
            | Self::InvalidQuorum
            | Self::ProposalNotFound
            | Self::ProposalClosed
            | Self::NotAVoter
            | Self::SnapshotNotFound
            | Self::InvalidTimelockDelay
            | Self::TimelockNotFound
            | Self::NotTimelockScheduler
            | Self::QuotaExceeded
            | Self::NotAuthorized
            | Self::RateLimitExceeded
            | Self::OutsideOperationWindow
            | Self::SigningKeyNotSet
            | Self::ReplayedNonce
            | Self::InvalidMultisigConfig
            | Self::NotMultisigSigner
            | Self::MultisigOpNotFound
            | Self::MultisigQuorumNotMet
            | Self::RecoveryKeyNotSet
            | Self::InvalidRecoveryKey
            | Self::RecoveryNotReady
            | Self::NonceAlreadyUsed
            | Self::SandwichDetected
            | Self::SlippageExceeded
            | Self::TxExpired
            | Self::IdentityNotVerified
            | Self::RateLimited
            | Self::DepositTooSmall
            | Self::MevSuspected
            | Self::FlashLoanBlocked
            | Self::CommitmentNotFound
            | Self::RevealTooEarly
            | Self::CommitmentExpired
            | Self::CommitmentMismatch
            | Self::Throttled
            | Self::VersionConflict
            | Self::VersionNotFound => ErrorCategory::User,
        }
    }

    /// Returns `true` if this error represents a user/caller validation,
    /// authorization, or precondition failure.
    pub const fn is_user_error(&self) -> bool {
        matches!(self.category(), ErrorCategory::User)
    }

    /// Returns `true` if this error represents an internal invariant,
    /// storage/schema, or system-level failure.
    pub const fn is_system_error(&self) -> bool {
        matches!(self.category(), ErrorCategory::System)
    }
}
