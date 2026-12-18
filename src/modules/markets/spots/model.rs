use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Serialize, FromRow)]
pub struct Spot {
  pub id: Uuid,
  pub name: String,
  pub symbol: String,
  pub image_url: String,
  pub base_asset_id: i16,
  pub quote_asset_id: i16,
  pub is_visible: bool,
  // pub status: OrderbookStatus,
  pub created_at: DateTime<Utc>,
  pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct SpotDetail {
  pub id: Uuid,
  pub name: String,
  pub symbol: String,
  pub image_url: String,
  pub base_asset: sqlx::types::Json<Asset>,
  pub quote_asset: sqlx::types::Json<Asset>,
  pub is_visible: bool,
  pub created_at: DateTime<Utc>,
  pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, FromRow, sqlx::Type)]
pub struct Asset {
  pub id: i16,
  pub symbol: String,
  pub decimals: i16,
  // pub base_asset: i16,
  // pub quote_asset: i16,
  // pub is_visible: bool,
  // pub created_at: DateTime<Utc>,
  // pub updated_at: DateTime<Utc>,
}

// #[derive(Debug, Serialize, Deserialize, sqlx::Type)]
// #[sqlx(type_name = "orderbook_status", rename_all = "lowercase")]
// pub enum OrderbookStatus {
//   Active,
//   Inactive,
//   Suspended,
//   Paused,
// }

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum OrderbookStatus {
  Active,
  Inactive,
  Suspended,
  Paused,
}
