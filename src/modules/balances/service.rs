use crate::errors::AppError;

use super::{model::Balance, repository::BalanceRepository};
use rust_decimal::Decimal;
use uuid::Uuid;

#[derive(Clone)]
pub struct BalanceService {
  repository: BalanceRepository,
}

impl BalanceService {
  pub fn new(repository: BalanceRepository) -> Self {
    Self { repository }
  }

  pub async fn get_user_balances(&self, user_id: Uuid) -> Result<Vec<Balance>, AppError> {
    Ok(self.repository.find_all_by_user(user_id).await?)
  }

  pub async fn get_balance(&self, user_id: Uuid, asset_id: i16) -> Result<Balance, AppError> {
    self
      .repository
      .find_by_user_and_asset(user_id, asset_id)
      .await?
      .ok_or(AppError::NotFound)
  }

  pub async fn create_balance(&self, user_id: Uuid, asset_id: i16) -> Result<Balance, AppError> {
    self
      .repository
      .create_if_not_exists(user_id, asset_id)
      .await
      .map_err(|error| {
        if matches!(&error, sqlx::Error::RowNotFound) {
          AppError::NotFound
        } else {
          AppError::Database(error)
        }
      })
  }

  /// Internal operation for verified deposits or authorized credits.
  pub async fn credit_balance(
    &self,
    user_id: Uuid,
    asset_id: i16,
    amount: Decimal,
  ) -> Result<Balance, AppError> {
    if amount <= Decimal::ZERO {
      return Err(AppError::Validation(
        "amount cannot be less than 0.".to_string(),
      ));
    }

    self
      .repository
      .credit(user_id, asset_id, amount)
      .await?
      .ok_or(AppError::NotFound)
  }

  /// Internal operation for verified withdrawals or authorized debits.
  pub async fn debit_balance(
    &self,
    user_id: Uuid,
    asset_id: i16,
    amount: Decimal,
  ) -> Result<Balance, AppError> {
    if amount <= Decimal::ZERO {
      return Err(AppError::Validation(
        "amount cannot be less than 0.".to_string(),
      ));
    }

    self
      .repository
      .debit(user_id, asset_id, amount)
      .await?
      .ok_or(AppError::NotFound)
  }
}
