-- Routes to Ethereum, Solana and Starknet. Their amounts are units of the token on Stellar (7 decimals), also in the
-- columns of `transfers` that hold satoshis for Bitcoin.

ALTER TABLE transfers ADD asset text NOT NULL DEFAULT 'btc';
-- The deposit address of a route that a transfer waits at, or waited at.
ALTER TABLE transfers ADD route_commit bytea;
-- A gateway and the bridge derive ids of withdrawals the same way, so an id is unique per asset.
DROP INDEX transfers_withdrawal_idx;
CREATE UNIQUE INDEX transfers_withdrawal_idx ON transfers (withdrawal_id, asset) WHERE withdrawal_id IS NOT NULL;
CREATE INDEX transfers_route_idx ON transfers (asset, route_commit, id DESC) WHERE route_commit IS NOT NULL;

-- One deposit address per recipient and salt.
CREATE TABLE route_addresses (
  asset      text        NOT NULL,
  commit     bytea       NOT NULL,
  address    text        NOT NULL,          -- as that network writes it
  recipient  text        NOT NULL,
  salt       bigint      NOT NULL,
  seen       integer     NOT NULL DEFAULT 0, -- deposits of this commit that were stored
  looked_at  timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (asset, commit)
);
CREATE INDEX route_addresses_due_idx ON route_addresses (asset, created_at, looked_at);
CREATE INDEX route_addresses_address_idx ON route_addresses (address);

-- Coins a vault took in, once nothing can undo that.
CREATE TABLE route_deposits (
  asset       text        NOT NULL,
  id          bytea       NOT NULL,
  commit      bytea       NOT NULL,
  units       bigint      NOT NULL CHECK (units >= 0),
  tx          text        NOT NULL,          -- as explorers write it
  state       text        NOT NULL DEFAULT 'open' CHECK (state IN ('open','credited')),
  transfer_id uuid        NOT NULL REFERENCES transfers (id),
  looked_at   timestamptz,
  offered_at  timestamptz,                   -- to guardians, so that deposits take turns
  first_seen  timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (asset, id),
  FOREIGN KEY (asset, commit) REFERENCES route_addresses (asset, commit)
);
CREATE INDEX route_deposits_open_idx ON route_deposits (asset, looked_at) WHERE state = 'open';
CREATE INDEX route_deposits_transfer_idx ON route_deposits (transfer_id);

-- Tokens burned on Stellar that a vault has to pay.
CREATE TABLE route_withdrawals (
  asset       text        NOT NULL,
  id          bytea       NOT NULL,
  recipient   bytea       NOT NULL,          -- the 32 bytes the gateway stored
  units       bigint      NOT NULL CHECK (units >= 0),  -- what the vault pays
  state       text        NOT NULL DEFAULT 'open' CHECK (state IN ('open','released')),
  transfer_id uuid        NOT NULL REFERENCES transfers (id),
  looked_at   timestamptz,
  offered_at  timestamptz,
  first_seen  timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (asset, id)
);
CREATE INDEX route_withdrawals_open_idx ON route_withdrawals (asset, looked_at) WHERE state = 'open';

-- Both tables only ever hold signatures that were checked before they were stored.
CREATE TABLE route_attestations (
  asset        text        NOT NULL,
  id           bytea       NOT NULL,
  cosigner     boolean     NOT NULL,         -- which of the two groups
  guardian_set bigint      NOT NULL,
  expiry       bigint      NOT NULL,
  key          bytea       NOT NULL,
  signature    bytea       NOT NULL,
  created_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (asset, id, cosigner, guardian_set, expiry, key)
);
CREATE TABLE route_signatures (
  asset      text        NOT NULL,
  id         bytea       NOT NULL,
  guardian   bytea       NOT NULL,
  signature  bytea       NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (asset, id, guardian)
);

-- Our transactions on those networks, stored before they are first sent. One account carries one at a time.
CREATE TABLE route_txs (
  asset      text        NOT NULL,
  tx         text        NOT NULL,
  purpose    text        NOT NULL,           -- sweep:<commit>:<known>, release:<id>
  envelope   bytea       NOT NULL,
  state      text        NOT NULL DEFAULT 'open' CHECK (state IN ('open','applied','failed','dead')),
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (asset, tx)
);
CREATE UNIQUE INDEX route_txs_open_idx ON route_txs (asset) WHERE state = 'open';
CREATE INDEX route_txs_purpose_idx ON route_txs (asset, purpose, created_at DESC);
