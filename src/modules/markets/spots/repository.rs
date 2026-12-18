use crate::modules::markets::spots::model::{Spot, SpotDetail};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Clone)]
pub struct SpotRepository {
  pool: PgPool,
}

impl SpotRepository {
  pub fn new(pool: PgPool) -> Self {
    Self { pool }
  }

  pub async fn create(
    &self,
    id: Uuid,
    name: &str,
    symbol: &str,
    image_url: &str,
    base_asset_id: i16,
    quote_asset_id: i16,
  ) -> Result<Spot, sqlx::Error> {
    sqlx::query_as::<_, Spot>(
      r#"
        INSERT INTO spots (id, name, symbol, image_url, base_asset_id, quote_asset_id)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING id, name, symbol, image_url, base_asset_id, quote_asset_id, is_visible
        "#,
    )
    .bind(id)
    .bind(name)
    .bind(symbol)
    .bind(image_url)
    .bind(base_asset_id)
    .bind(quote_asset_id)
    .fetch_one(&self.pool)
    .await
  }

  pub async fn find_all(&self) -> Result<Vec<SpotDetail>, sqlx::Error> {
    sqlx::query_as::<_, SpotDetail>(
      r#"
            SELECT
            s.id,
            s.name,
            s.symbol,
            s.image_url,
            json_build_object(
                'id', base.id,
                'symbol', base.symbol,
                'decimals', base.decimals
            ) AS base_asset,
            json_build_object(
                'id', quote.id,
                'symbol', quote.symbol,
                'decimals', quote.decimals
            ) AS quote_asset,
            s.is_visible,
            s.created_at,
            s.updated_at
            FROM spots s
            INNER JOIN assets base
                ON base.id = s.base_asset_id
            INNER JOIN assets quote
                ON quote.id = s.quote_asset_id
            ORDER BY s.created_at DESC, s.id DESC
            LIMIT 100;
            "#,
    )
    .fetch_all(&self.pool)
    .await
  }

  pub async fn find_by_id(&self, id: Uuid) -> Result<Spot, sqlx::Error> {
    sqlx::query_as::<_, Spot>(
      r#"            
            SELECT
            s.id,
            s.name,
            s.symbol,
            s.image_url,
            json_build_object(
                'id', base.id,
                'symbol', base.symbol,
                'decimals', base.decimals
            ) AS base_asset,
            json_build_object(
                'id', quote.id,
                'symbol', quote.symbol,
                'decimals', quote.decimals
            ) AS quote_asset,
            s.is_visible,
            s.status,
            s.created_at,
            s.updated_at
            FROM spots s
            INNER JOIN assets base
                ON base.id = s.base_asset_id
            INNER JOIN assets quote
                ON quote.id = s.quote_asset_id
            where id=$1
          "#,
    )
    .bind(id)
    .fetch_one(&self.pool)
    .await
  }

  pub async fn find_by_symbol(&self, symbol: String) -> Result<SpotDetail, sqlx::Error> {
    sqlx::query_as::<_, SpotDetail>(
      r#"            
            SELECT
            s.id,
            s.name,
            s.symbol,
            s.image_url,
            json_build_object(
                'id', base.id,
                'symbol', base.symbol,
                'decimals', base.decimals
            ) AS base_asset,
            json_build_object(
                'id', quote.id,
                'symbol', quote.symbol,
                'decimals', quote.decimals
            ) AS quote_asset,
            s.is_visible,
            s.status,
            s.created_at,
            s.updated_at
            FROM spots s
            INNER JOIN assets base
                ON base.id = s.base_asset_id
            INNER JOIN assets quote
                ON quote.id = s.quote_asset_id
            where s.symbol=$1
          "#,
    )
    .bind(symbol)
    .fetch_one(&self.pool)
    .await
  }

  pub async fn update(
    &self,
    id: Uuid,
    name: &str,
    symbol: &str,
    image_url: &str,
    base_symbol: &str,
    quote_symbol: &str,
  ) -> Result<Spot, sqlx::Error> {
    sqlx::query_as::<_, Spot>(
      r#"
            UPDATE spots
            SET name = $1,
                symbol = $2,
                image_url = $3,
                base_symbol = $4,
                quote_symbol = $5,
                updated_at = NOW()
            WHERE id = $8
            RETURNING id, name, symbol, image_url, base_symbol, quote_symbol, is_visible, created_at, updated_at
            "#,
    )
    .bind(name)
    .bind(symbol)
    .bind(image_url)
    .bind(base_symbol)
    .bind(quote_symbol)
    .bind(id)
    .fetch_one(&self.pool)
    .await
  }

  pub async fn delete(&self, id: Uuid) -> Result<bool, sqlx::Error> {
    let result = sqlx::query("DELETE FROM spots WHERE id = $1")
      .bind(id)
      .execute(&self.pool)
      .await?;

    Ok(result.rows_affected() > 0)
  }
}
