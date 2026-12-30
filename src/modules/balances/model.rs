use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Balance {
  pub user_id: Uuid,
  pub asset_id: i16,
  pub available: Decimal,
  pub locked: Decimal,
  pub updated_at: DateTime<Utc>,
  pub symbol: String,
}
