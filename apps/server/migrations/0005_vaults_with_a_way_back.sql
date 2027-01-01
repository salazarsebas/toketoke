-- Vaults whose guardians change, deposits that their depositor can take back, and memos.
--
-- The rows that are here belong to vaults and gateways of earlier deployments. Nothing is deleted: they are marked
-- 'retired' and get the asset 'retired:<asset>', and this server does nothing with them any more. New vaults number
-- their deposits from the start again, so an old row with the same number would hide a new deposit. Coins and tokens
-- that are still under way on the old contracts are for the tools of that deployment.

ALTER TABLE route_addresses
  ADD refund         bytea,         -- the 32 bytes that may take back what was not swept. Null: retired
  ADD refund_address text,          -- the same as that network writes it
  ADD inner_commit   bytea,         -- commit = keccak256(inner_commit || refund)
  ADD memo           text,          -- 64 bits, more than a bigint holds
  ADD waiting        bigint      NOT NULL DEFAULT 0, -- units at the address when it was last asked
  ADD gone_at        timestamptz,   -- since when coins that waited are no longer there and no deposit says why
  ADD held           text,          -- why a sweep is not asked for, as the reason of a transfer
  ADD offered_at     timestamptz;   -- to guardians, so that sweeps take turns

-- History first: it has to be written while the old status still tells which transfers these are.
WITH old AS (
  UPDATE transfers SET
    status = CASE WHEN status = 'awaiting_funds' THEN 'expired' ELSE 'on_hold' END,
    reason = CASE WHEN status = 'awaiting_funds' THEN NULL ELSE 'deployment_retired' END,
    step = NULL, version = version + 1, updated_at = now()
  WHERE asset <> 'btc' AND status NOT IN ('completed', 'refunded', 'expired')
  RETURNING id, version, status, reason
)
INSERT INTO transfer_events (transfer_id, seq, status, reason, detail)
SELECT id, version, status, reason, 'This belongs to an earlier deployment of the vault, which is no longer served.'
FROM old;

ALTER TABLE route_deposits DROP CONSTRAINT route_deposits_state_check,
  ADD CHECK (state IN ('open','credited','retired'));
UPDATE route_deposits SET state = 'retired' WHERE state = 'open';
ALTER TABLE route_withdrawals DROP CONSTRAINT route_withdrawals_state_check,
  ADD CHECK (state IN ('open','released','retired'));
UPDATE route_withdrawals SET state = 'retired' WHERE state = 'open';
ALTER TABLE route_txs DROP CONSTRAINT route_txs_state_check,
  ADD CHECK (state IN ('open','applied','failed','dead','retired'));
UPDATE route_txs SET state = 'retired' WHERE state = 'open';

ALTER TABLE route_deposits DROP CONSTRAINT route_deposits_asset_commit_fkey;
UPDATE route_addresses SET asset = 'retired:' || asset;
UPDATE route_deposits SET asset = 'retired:' || asset;
UPDATE route_withdrawals SET asset = 'retired:' || asset;
UPDATE route_attestations SET asset = 'retired:' || asset;
UPDATE route_signatures SET asset = 'retired:' || asset;
UPDATE route_txs SET asset = 'retired:' || asset;
ALTER TABLE route_deposits ADD CONSTRAINT route_deposits_asset_commit_fkey
  FOREIGN KEY (asset, commit) REFERENCES route_addresses (asset, commit);
-- The same for what a transfer is found by. Client 0 stands for what was seen on a chain without a request here. The
-- id of a withdrawal stays in `message_id`.
UPDATE transfers SET idempotency_key = 'retired:' || idempotency_key WHERE asset <> 'btc' AND client_id = 0;
UPDATE transfers SET message_id = COALESCE(message_id, withdrawal_id), withdrawal_id = NULL
WHERE asset <> 'btc' AND withdrawal_id IS NOT NULL;

-- A new vault is read from its first block.
UPDATE cursors SET name = 'retired:' || name WHERE name LIKE 'route-deposits:%' OR name LIKE 'route-events:%';

-- A release is signed again for every set of the vault's guardians.
ALTER TABLE route_signatures ADD guardian_set bigint NOT NULL DEFAULT 0;
ALTER TABLE route_signatures DROP CONSTRAINT route_signatures_pkey,
  ADD PRIMARY KEY (asset, id, guardian, guardian_set);

-- Signatures that have the vault take in what waits at an address. Checked before they are stored, and dropped when
-- they expire.
CREATE TABLE route_sweeps (
  asset        text   NOT NULL,
  commit       bytea  NOT NULL,
  guardian_set bigint NOT NULL,
  expiry       bigint NOT NULL,
  guardian     bytea  NOT NULL,
  signature    bytea  NOT NULL,
  PRIMARY KEY (asset, commit, guardian_set, expiry, guardian),
  FOREIGN KEY (asset, commit) REFERENCES route_addresses (asset, commit)
);

-- Signs of life: the vault's current groups named again.
CREATE TABLE route_lives (
  asset        text   NOT NULL,
  guardian_set bigint NOT NULL,
  expiry       bigint NOT NULL,
  guardian     bytea  NOT NULL,
  signature    bytea  NOT NULL,
  PRIMARY KEY (asset, guardian_set, expiry, guardian)
);
