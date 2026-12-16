CREATE TABLE balances (
  user_id    UUID     NOT NULL REFERENCES users (id)  ON DELETE RESTRICT,
  asset_id   SMALLINT NOT NULL REFERENCES assets (id) ON DELETE RESTRICT,
  available  NUMERIC(38, 18) NOT NULL DEFAULT 0,
  locked     NUMERIC(38, 18) NOT NULL DEFAULT 0,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),

  PRIMARY KEY (user_id, asset_id),

  -- The database refuses to go negative even if application code has a bug.
  CONSTRAINT balances_available_non_negative CHECK (available >= 0),
  CONSTRAINT balances_locked_non_negative    CHECK (locked    >= 0)
);