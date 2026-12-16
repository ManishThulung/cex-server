CREATE TABLE assets (
  id               SMALLINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  symbol           TEXT     NOT NULL,                    
  name             TEXT     NOT NULL,
  asset_type       TEXT     NOT NULL CHECK (asset_type IN ('fiat', 'native', 'token')),
  chain            TEXT,                                 -- 'solana', 'ethereum'; NULL for fiat
  contract_address TEXT,                                 -- token contract / SPL mint; NULL for fiat and native
  decimals         SMALLINT NOT NULL CHECK (decimals BETWEEN 0 AND 18),
  is_active        BOOLEAN  NOT NULL DEFAULT TRUE,
  created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),

  CONSTRAINT assets_shape CHECK (
    (asset_type = 'fiat'   AND chain IS NULL     AND contract_address IS NULL) OR
    (asset_type = 'native' AND chain IS NOT NULL AND contract_address IS NULL) OR
    (asset_type = 'token'  AND chain IS NOT NULL AND contract_address IS NOT NULL)
  )
);

CREATE TABLE spots (
    id UUID PRIMARY KEY,

    name VARCHAR(100) NOT NULL,
    symbol VARCHAR(30) NOT NULL UNIQUE,
    image_url TEXT NOT NULL,

    base_asset_id   SMALLINT NOT NULL REFERENCES assets (id) ON DELETE RESTRICT,
    quote_asset_id   SMALLINT NOT NULL REFERENCES assets (id) ON DELETE RESTRICT,

    is_visible BOOLEAN NOT NULL DEFAULT TRUE,

    status VARCHAR(20) NOT NULL DEFAULT 'active',

    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),

    CONSTRAINT spots_status_check
      CHECK (status IN ('active', 'inactive', 'paused', 'suspended')),

    CONSTRAINT spots_base_quote_check
      CHECK (base_asset_id <> quote_asset_id),
    
    CONSTRAINT spots_base_quote_unique
      UNIQUE (base_asset_id, quote_asset_id)
);

CREATE INDEX idx_spots_visibility_status
    ON spots (is_visible, status);

CREATE INDEX idx_spots_created_at
    ON spots (created_at DESC);