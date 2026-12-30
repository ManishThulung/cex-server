use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use super::model::Balance;

#[derive(Clone)]
pub struct BalanceRepository {
  db: PgPool,
}

impl BalanceRepository {
  pub fn new(db: PgPool) -> Self {
    Self { db }
  }

  /// Returns all balances belonging to a user.
  pub async fn find_all_by_user(&self, user_id: Uuid) -> Result<Vec<Balance>, sqlx::Error> {
    sqlx::query_as::<_, Balance>(
      r#"
            SELECT b.user_id, b.asset_id, b.available, b.locked, b.updated_at, a.symbol
            FROM balances b
            INNER JOIN assets a
            ON b.asset_id = a.id
            WHERE user_id = $1
            ORDER BY asset_id ASC
            "#,
    )
    .bind(user_id)
    .fetch_all(&self.db)
    .await
  }

  /// Returns a user's balance for a particular asset.
  pub async fn find_by_user_and_asset(
    &self,
    user_id: Uuid,
    asset_id: i16,
  ) -> Result<Option<Balance>, sqlx::Error> {
    sqlx::query_as::<_, Balance>(
      r#"
            SELECT user_id, asset_id, available, locked, updated_at
            FROM balances
            WHERE user_id = $1 AND asset_id = $2
            "#,
    )
    .bind(user_id)
    .bind(asset_id)
    .fetch_optional(&self.db)
    .await
  }

  /// Creates a zero balance if one does not already exist.
  pub async fn create_if_not_exists(
    &self,
    user_id: Uuid,
    asset_id: i16,
  ) -> Result<Balance, sqlx::Error> {
    sqlx::query_as::<_, Balance>(
      r#"
            INSERT INTO balances (user_id, asset_id)
            SELECT $1, id
            FROM assets
            WHERE id = $2 AND is_active = TRUE
            ON CONFLICT (user_id, asset_id)
            DO UPDATE SET updated_at = balances.updated_at
            RETURNING user_id, asset_id, available, locked, updated_at
            "#,
    )
    .bind(user_id)
    .bind(asset_id)
    .fetch_one(&self.db)
    .await
  }

  /// Credits available balance.
  ///
  /// This must only be called by a trusted deposit/admin workflow.
  pub async fn credit(
    &self,
    user_id: Uuid,
    asset_id: i16,
    amount: Decimal,
  ) -> Result<Option<Balance>, sqlx::Error> {
    sqlx::query_as::<_, Balance>(
      r#"
            INSERT INTO balances (user_id, asset_id, available)
            SELECT $1, id, $3
            FROM assets
            WHERE id = $2 AND is_active = TRUE

            ON CONFLICT (user_id, asset_id)
            DO UPDATE SET
                available = balances.available + EXCLUDED.available,
                updated_at = NOW()

            RETURNING user_id, asset_id, available, locked, updated_at
            "#,
    )
    .bind(user_id)
    .bind(asset_id)
    .bind(amount)
    .fetch_optional(&self.db)
    .await
  }

  /// Debits available balance.
  ///
  /// This must only be called by a trusted deposit/admin workflow.
  pub async fn debit(
    &self,
    user_id: Uuid,
    asset_id: i16,
    amount: Decimal,
  ) -> Result<Option<Balance>, sqlx::Error> {
    sqlx::query_as::<_, Balance>(
      r#"
            UPDATE balances
            SET locked = locked - $3,
                updated_at = NOW()
            WHERE user_id = $1 AND asset_id = $2 AND available >= $3
            RETURNING user_id, asset_id, available, locked, updated_at
            "#,
    )
    .bind(user_id)
    .bind(asset_id)
    .bind(amount)
    .fetch_optional(&self.db)
    .await
  }
}
