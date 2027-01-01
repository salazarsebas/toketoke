-- XLM that is used on Thruput. Numbers of burns start again with every deployment, so all rows name their escrow. None
-- of this has transfers.

-- Locks, as the escrow recorded them. Nobody here has to do anything for them.
CREATE TABLE thruput_locks (
  escrow     text        NOT NULL,
  id         bytea       NOT NULL,
  owner      text        NOT NULL,
  recipient  bytea       NOT NULL,          -- on Thruput
  units      bigint      NOT NULL CHECK (units >= 0), -- what is made there
  fee        bigint      NOT NULL,
  tx         bytea       NOT NULL,
  locked_at  timestamptz NOT NULL,
  paid       boolean     NOT NULL DEFAULT false,
  looked_at  timestamptz,
  PRIMARY KEY (escrow, id)
);
CREATE INDEX thruput_locks_open_idx ON thruput_locks (escrow, looked_at) WHERE NOT paid;

CREATE TABLE thruput_burns (
  escrow     text        NOT NULL,
  number     bigint      NOT NULL CHECK (number >= 0),
  owner      bytea       NOT NULL,          -- on Thruput
  recipient  text        NOT NULL,          -- G... or C...
  units      bigint      NOT NULL CHECK (units >= 0),
  burned_at  timestamptz NOT NULL,
  released   boolean     NOT NULL DEFAULT false,
  reason     text,                          -- why it waits, if not for guardians
  wait_until timestamptz,                   -- the escrow refused it, so it is not tried before this
  looked_at  timestamptz,
  offered_at timestamptz,                   -- to guardians, so that burns take turns
  PRIMARY KEY (escrow, number)
);
CREATE INDEX thruput_burns_open_idx ON thruput_burns (escrow, looked_at) WHERE NOT released;

-- What the escrow announced, which may be read before the burn is.
CREATE TABLE thruput_releases (
  escrow text   NOT NULL,
  id     bytea  NOT NULL,
  tx     bytea  NOT NULL,
  fee    bigint NOT NULL,
  PRIMARY KEY (escrow, id)
);

-- Checked before they are stored.
CREATE TABLE thruput_attestations (
  escrow       text    NOT NULL,
  number       bigint  NOT NULL,
  cosigner     boolean NOT NULL,            -- which of the two groups
  guardian_set bigint  NOT NULL,
  expiry       bigint  NOT NULL,
  key          bytea   NOT NULL,
  signature    bytea   NOT NULL,
  PRIMARY KEY (escrow, number, cosigner, guardian_set, expiry, key),
  FOREIGN KEY (escrow, number) REFERENCES thruput_burns (escrow, number)
);
