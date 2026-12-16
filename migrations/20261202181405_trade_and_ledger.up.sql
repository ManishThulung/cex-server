CREATE TABLE trades (
  id uuid PRIMARY KEY,
  seq BIGINT NOT NULL UNIQUE,
  taker_order_id  uuid NOT NULL,
  maker_order_id  uuid NOT NULL,
  taker_user_id  uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
  maker_user_id  uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
  base_asset_id SMALLINT NOT NULL REFERENCES assets (id) ON DELETE RESTRICT,
  quote_asset_id SMALLINT NOT NULL REFERENCES assets (id) ON DELETE RESTRICT,
  price     NUMERIC(38, 18) NOT NULL CHECK(price>0),
  quantity  NUMERIC(38, 18) NOT NULL CHECK(quantity>0),
  taker_side      TEXT NOT NULL,
  created_at timestamp NOT NULL DEFAULT now(),

  CONSTRAINT trades_side_check
    CHECK (taker_side IN ('buy', 'sell')),
  CONSTRAINT trades_no_self_trade CHECK (taker_user_id <> maker_user_id)
);


CREATE INDEX IF NOT EXISTS idx_trades_taker_user ON trades (taker_user_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_trades_maker_user ON trades (maker_user_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_trades_orders ON trades (taker_order_id, maker_order_id);

CREATE TABLE balance_ledger (
  id uuid PRIMARY KEY,
  user_id uuid NOT NULL REFERENCES users (id) ON DELETE RESTRICT,
  asset_id SMALLINT NOT NULL REFERENCES assets (id) ON DELETE RESTRICT,
  locked NUMERIC(38, 18) NOT NULL,
  available NUMERIC(38, 18) NOT NULL,
  created_at timestamp NOT NULL DEFAULT now()
);