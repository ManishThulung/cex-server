use serde::Deserialize;
use validator::Validate;

#[derive(Debug, Deserialize, Validate)]
pub struct CreateSpotMarketRequest {
  #[validate(length(min = 1, max = 255))]
  pub name: String,
  #[validate(length(min = 1, max = 255))]
  pub symbol: String,
  #[validate(length(min = 1, max = 255))]
  pub image_url: String,
  #[validate(range(min = 1))]
  pub base_asset_id: i16,
  #[validate(range(min = 1))]
  pub quote_asset_id: i16,
}
