-- Hashes are bytes, not text: they are keys, and text has several spellings of the same one.
-- Every amount here is in satoshis. A token unit on Stellar (7 decimals) is ten of them.

CREATE TABLE clients (
  id         integer     PRIMARY KEY,
  created_at timestamptz NOT NULL DEFAULT now()
);
-- Client 0 is the watcher (transfers nobody announced), client 1 everybody else.
INSERT INTO clients (id) VALUES (0), (1);

CREATE SEQUENCE deposit_salt;

-- One address per deposit transfer. It follows from the recipient, the refund address, the salt and the bridge's keys.
CREATE TABLE deposit_addresses (
  id             integer     GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  client_id      integer     NOT NULL REFERENCES clients (id),
  address        text        NOT NULL UNIQUE,
  recipient      text        NOT NULL,
  refund_address text        NOT NULL,
  refund         bytea       NOT NULL,          -- the key hash the script pays back to
  salt           bigint      NOT NULL,
  version        bigint      NOT NULL,          -- vault key version the script was built from
  witness_script bytea       NOT NULL,
  script         bytea       NOT NULL,          -- the output script, what a block is searched for
  looked_at      timestamptz,                   -- in the mempool
  created_at     timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX deposit_addresses_script_idx ON deposit_addresses (script);

-- One row per transfer: its current state, a projection of transfer_events.
CREATE TABLE transfers (
  id                 uuid        PRIMARY KEY,  -- UUIDv7, also the page cursor
  client_id          integer     NOT NULL REFERENCES clients (id),
  idempotency_key    text        NOT NULL,
  request_hash       bytea       NOT NULL,
  direction          text        NOT NULL CHECK (direction IN ('deposit','withdrawal')),
  status             text        NOT NULL,
  step               text,
  call_arguments     jsonb,                    -- the contract call a withdrawal's sender signs
  reason             text,
  amount             bigint      NOT NULL CHECK (amount >= 0),  -- satoshis: expected, then what arrived
  sent               bigint,                                              -- satoshis, null until seen
  fee                bigint      NOT NULL CHECK (fee >= 0),     -- destination units
  received           bigint,                                              -- satoshis delivered, null until final
  stellar_address    text        NOT NULL,
  external_address   text,
  deposit_address_id integer     REFERENCES deposit_addresses (id),
  withdrawal_id      bytea,                    -- the bridge's id of a withdrawal
  message_id         bytea,                    -- the bridge's record of a deposit
  source_chain_name  text        NOT NULL,
  source_tx          bytea,
  source_index       integer,
  source_height      bigint,
  dest_tx            bytea,
  dest_height        bigint,
  refund_tx          bytea,
  refund_height      bigint,
  version            integer     NOT NULL DEFAULT 1,
  looked_at          timestamptz,              -- a withdrawal, by the approving job
  expires_at         timestamptz,
  created_at         timestamptz NOT NULL DEFAULT now(),
  updated_at         timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX transfers_message_idx ON transfers (message_id) WHERE message_id IS NOT NULL;
CREATE UNIQUE INDEX transfers_idempotency_idx ON transfers (client_id, idempotency_key);
CREATE UNIQUE INDEX transfers_withdrawal_idx  ON transfers (withdrawal_id) WHERE withdrawal_id IS NOT NULL;
-- One transfer per deposit output, ever.
CREATE UNIQUE INDEX transfers_source_idx      ON transfers (source_tx, source_index) WHERE direction = 'deposit' AND source_tx IS NOT NULL;
CREATE INDEX transfers_source_tx_idx ON transfers (source_tx) WHERE source_tx IS NOT NULL;
CREATE INDEX transfers_dest_tx_idx   ON transfers (dest_tx)   WHERE dest_tx IS NOT NULL;
CREATE INDEX transfers_refund_tx_idx ON transfers (refund_tx) WHERE refund_tx IS NOT NULL;
-- Lists show a transfer once something arrived for it. Anybody can make any number that nothing arrives for.
CREATE INDEX transfers_listed_idx    ON transfers (id DESC) WHERE source_tx IS NOT NULL;
CREATE INDEX transfers_stellar_idx   ON transfers (stellar_address, id DESC) WHERE source_tx IS NOT NULL;
CREATE INDEX transfers_external_idx  ON transfers (external_address, id DESC) WHERE source_tx IS NOT NULL;
CREATE INDEX transfers_address_idx   ON transfers (deposit_address_id, id DESC) WHERE deposit_address_id IS NOT NULL;
CREATE INDEX transfers_client_idx    ON transfers (client_id, id DESC) WHERE client_id > 1;
CREATE INDEX transfers_open_idx      ON transfers (status) WHERE status NOT IN ('completed','refunded','expired');

CREATE INDEX deposit_addresses_refund_idx ON deposit_addresses (refund_address);

CREATE TABLE transfer_events (
  transfer_id uuid        NOT NULL REFERENCES transfers (id),
  seq         integer     NOT NULL,
  status      text        NOT NULL,
  step        text,
  reason      text,
  detail      text        NOT NULL,
  tx_chain    text,
  tx_hash     bytea,
  at          timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (transfer_id, seq)
);

-- Outputs paying one of our deposit addresses, as last read from Bitcoin and the bridge.
CREATE TABLE deposits (
  txid       bytea       NOT NULL,
  vout       integer     NOT NULL,
  address_id integer     NOT NULL REFERENCES deposit_addresses (id),
  sats       bigint      NOT NULL,
  height     bigint,                           -- null while in the mempool
  state      text        NOT NULL DEFAULT 'seen' CHECK (state IN ('seen','credited','refused','gone')),
  relocated  boolean     NOT NULL DEFAULT false,
  first_seen timestamptz NOT NULL DEFAULT now(),
  -- Too small or too old, for good. No job spends a place on it again.
  parked     boolean     NOT NULL DEFAULT false,
  looked_at  timestamptz,
  credit_looked_at timestamptz,
  PRIMARY KEY (txid, vout)
);
CREATE INDEX deposits_open_idx ON deposits (state) WHERE state = 'seen' OR (state = 'credited' AND NOT relocated);

-- The last few hundred blocks, to notice when one disappears.
CREATE TABLE blocks (
  height bigint PRIMARY KEY,
  hash   bytea  NOT NULL
);

-- Outputs of mined blocks that are ours: deposit addresses, the vault and the fee wallet.
CREATE TABLE coins (
  txid         bytea  NOT NULL,
  vout         integer NOT NULL,
  script       bytea  NOT NULL,
  sats         bigint NOT NULL,
  height       bigint NOT NULL,
  coinbase     boolean NOT NULL DEFAULT false, -- a block reward, which Bitcoin lets nobody spend for 100 blocks
  spent_height bigint,
  spent_by     bytea,
  PRIMARY KEY (txid, vout)
);
CREATE INDEX coins_unspent_idx ON coins (script) WHERE spent_height IS NULL;
CREATE INDEX coins_height_idx ON coins (height);
CREATE INDEX coins_spent_idx ON coins (spent_height) WHERE spent_height IS NOT NULL;
CREATE INDEX coins_spent_by_idx ON coins (spent_by) WHERE spent_by IS NOT NULL;

-- Payout orders the bridge has recorded.
CREATE TABLE orders (
  txid         bytea       PRIMARY KEY,
  state        text        NOT NULL DEFAULT 'signing' 
    -- lost: something else spent its coin. skipped: a refund that is worth less than its fee.
    CHECK (state IN ('signing','broadcast','mined','done','lost','skipped')),
  height       bigint,
  created_at   timestamptz NOT NULL DEFAULT now(),
  broadcast_at timestamptz,
  unfunded     boolean     NOT NULL DEFAULT false, -- signed, but the fee wallet cannot pay for it
  -- The signed payout and the child that pays for it, stored before they are sent.
  parent       bytea,
  child        bytea,
  fee_rate     bigint,
  child_height bigint,
  offered_at   timestamptz,                   -- to guardians, so that records take turns
  looked_at    timestamptz                    -- by the job that sends them, for the same reason
);

-- Coins of the fee wallet a waiting child spends. No other child may take them.
CREATE TABLE child_inputs (
  txid       bytea   NOT NULL,
  vout       integer NOT NULL,
  order_txid bytea   NOT NULL REFERENCES orders (txid),
  PRIMARY KEY (txid, vout)
);
CREATE INDEX orders_open_idx ON orders (state) WHERE state IN ('signing','broadcast','mined');

-- Both tables only ever hold signatures that were checked against the keys on Stellar.
CREATE TABLE attestations (
  txid         bytea       NOT NULL,
  vout         integer     NOT NULL,
  guardian_set bigint      NOT NULL,
  expiry       bigint      NOT NULL,
  key          bytea       NOT NULL,
  signature    bytea       NOT NULL,
  created_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (txid, vout, guardian_set, expiry, key)
);
CREATE TABLE payout_signatures (
  order_txid bytea       NOT NULL REFERENCES orders (txid),
  key        bytea       NOT NULL,
  signatures bytea[]     NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (order_txid, key)
);

-- Signed Stellar transactions, stored before they are first sent. One account carries one at a time, and the
-- index makes that hold with any number of workers.
CREATE TABLE chain_txs (
  tx_hash     bytea       PRIMARY KEY,
  account     text        NOT NULL,
  purpose     text        NOT NULL,             -- headers, credit:<txid>:<vout>, approve:<ids>, settle:<txid>, ...
  envelope    bytea       NOT NULL,
  built_at    bigint      NOT NULL,             -- the chain's own clock, never ours
  valid_until bigint      NOT NULL,
  state       text        NOT NULL DEFAULT 'open' CHECK (state IN ('open','applied','failed','dead')),
  -- Guardian keys whose signatures a credit carries, until its ledger's time is known.
  signers     bytea[],
  created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX chain_txs_open_idx ON chain_txs (account) WHERE state = 'open';
CREATE INDEX chain_txs_purpose_idx ON chain_txs (purpose, created_at DESC);

-- The last transaction a chain accepted with a signature of each guardian key.
CREATE TABLE last_signed (
  key   bytea  PRIMARY KEY,
  chain text   NOT NULL,
  tx    bytea  NOT NULL,
  at    bigint NOT NULL
);

-- Stops and resumptions from the bridge's events, which the RPC forgets after some days.
CREATE TABLE stop_events (
  tx         bytea   NOT NULL,
  direction  text    NOT NULL CHECK (direction IN ('deposit','withdrawal')),
  stopped    boolean NOT NULL,
  by_account text,
  until      bigint,
  ledger     bigint  NOT NULL,
  at         bigint,
  PRIMARY KEY (tx, direction)
);

-- Work to do. run_at is the schedule and the lease: claiming pushes it forward, so a job whose worker died comes
-- due again by itself. attempts is the fencing token.
CREATE TABLE jobs (
  id         bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  kind       text        NOT NULL,
  dedup_key  text        NOT NULL UNIQUE,
  payload    jsonb       NOT NULL DEFAULT '{}',
  run_at     timestamptz NOT NULL DEFAULT now(),
  attempts   integer     NOT NULL DEFAULT 0,
  last_error text
);
CREATE INDEX jobs_due_idx ON jobs (run_at);

-- The last answer of each chain read, so that an answer can say how old it is when a chain cannot be reached.
CREATE TABLE snapshots (
  name        text        PRIMARY KEY,
  value       jsonb       NOT NULL,
  observed_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE cursors (
  name  text PRIMARY KEY,
  value text NOT NULL
);


