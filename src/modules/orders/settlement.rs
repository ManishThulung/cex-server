//! Moves money for matched orders. Works with the `balances`, `balance_ledger`
//! and `trades` tables. Every function takes a `&mut PgConnection`, so the
//! caller decides the transaction boundary:
//!
//!   let mut tx = state.db.begin().await?;
//!   settle_trades(&mut *tx, &market, &taker, &place_result.trades).await?;
//!   tx.commit().await?;
//!
//! ASSUMPTIONS to check against your code:
//!  - `Trade.maker_user_id` / `taker_user_id` are `Uuid` (in the earlier engine
//!    code they were `String`; change them or parse here).
//!  - sqlx has the `rust_decimal`, `uuid` and `chrono` features enabled.
//!  - A "market" is a (base asset, quote asset) pair, e.g. SOL/USD.
//!    BUY locks quote (price * volume); SELL locks base (volume).

use crate::modules::orders::dto::OrderSide;
use crate::modules::orders::types::{OrderStatus, PlaceResult, Trade};
use rust_decimal::Decimal;
use sqlx::PgConnection;
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Debug, Clone, Copy)]
pub struct Market {
  pub base_asset_id: i16,
  pub quote_asset_id: i16,
}

/// The incoming order as the user submitted it.
#[derive(Debug, Clone, Copy)]
pub struct TakerOrder {
  pub user_id: Uuid,
  pub order_id: Uuid,
  pub side: OrderSide,
  /// The limit price the user asked for (NOT the price they trade at).
  pub limit_price: Decimal,
}

/// Which asset, and how much of it, an order must reserve.
/// Use the same function for lock, cancel-unlock and leftover-unlock so the
/// amounts always match exactly.
pub fn lock_requirement(
  market: &Market,
  side: OrderSide,
  price: Decimal,
  volume: Decimal,
) -> (i16, Decimal) {
  match side {
    OrderSide::Buy => (market.quote_asset_id, price * volume),
    OrderSide::Sell => (market.base_asset_id, volume),
  }
}

// ---------------------------------------------------------------------------
// Lock / unlock (before and around the engine call)
// ---------------------------------------------------------------------------

/// Atomically move `amount` from available to locked.
/// Returns false if the user doesn't have enough (nothing is changed).
/// This single UPDATE replaces the racy "read balance, then compare" check.
pub async fn lock_funds(
  conn: &mut PgConnection,
  user_id: Uuid,
  asset_id: i16,
  amount: Decimal,
  order_id: Uuid,
) -> Result<bool, sqlx::Error> {
  let after: Option<(Decimal, Decimal)> = sqlx::query_as(
    "UPDATE balances
          SET available = available - $3, locked = locked + $3, updated_at = now()
          WHERE user_id = $1 AND asset_id = $2 AND available >= $3
          RETURNING available, locked",
  )
  .bind(user_id)
  .bind(asset_id)
  .bind(amount)
  .fetch_optional(&mut *conn)
  .await?;

  match after {
    None => Ok(false),
    Some(after) => {
      println!("After locking funds: {:?}", after);
      // write_ledger(
      //   conn,
      //   user_id,
      //   asset_id,
      //   "order_lock",
      //   -amount,
      //   amount,
      //   after,
      //   "order",
      //   order_id,
      // )
      // .await?;
      write_ledger(conn, user_id, asset_id, amount, -amount).await?;
      Ok(true)
    }
  }
}

/// Move `amount` from locked back to available (order rejected, cancelled,
/// or its unfilled remainder dropped).
pub async fn unlock_funds(
  conn: &mut PgConnection,
  user_id: Uuid,
  asset_id: i16,
  amount: Decimal,
  order_id: Uuid,
) -> Result<(), sqlx::Error> {
  // RowNotFound here means locked < amount: the lock accounting is broken.
  // Failing loudly (and rolling back) is right.
  let after: (Decimal, Decimal) = sqlx::query_as(
    "UPDATE balances
        SET available = available + $3, locked = locked - $3, updated_at = now()
      WHERE user_id = $1 AND asset_id = $2 AND locked >= $3
  RETURNING available, locked",
  )
  .bind(user_id)
  .bind(asset_id)
  .bind(amount)
  .fetch_one(&mut *conn)
  .await?;

  // write_ledger(
  //   conn,
  //   user_id,
  //   asset_id,
  //   "order_unlock",
  //   amount,
  //   -amount,
  //   after,
  //   "order",
  //   order_id,
  // )
  // .await

  write_ledger(conn, user_id, asset_id, amount, -amount).await
}

/// After matching: if the order was stopped by self-trade prevention, its
/// unfilled remainder is dropped (not rested), so its reservation goes back.
pub async fn release_unfilled_lock(
  conn: &mut PgConnection,
  market: &Market,
  taker: &TakerOrder,
  result: &PlaceResult,
) -> Result<(), sqlx::Error> {
  if result.status != OrderStatus::SelfTradePrevented || result.remaining.is_zero() {
    return Ok(());
  }
  let (asset_id, amount) =
    lock_requirement(market, taker.side, taker.limit_price, result.remaining);
  unlock_funds(conn, taker.user_id, asset_id, amount, taker.order_id).await
}

// ---------------------------------------------------------------------------
// Settlement (after the engine returns trades)
// ---------------------------------------------------------------------------

/// Settle ALL trades of one incoming order. Call it inside one transaction, so
/// the whole order settles or none of it does.
///
/// Per trade (qty = volume, p = maker's price):
///   buyer : quote locked  -= buyer_limit * qty
///           quote available += (buyer_limit - p) * qty    (price improvement refund)
///           base  available += qty
///   seller: base  locked  -= qty
///           quote available += p * qty
pub async fn settle_trades(
  conn: &mut PgConnection,
  market: &Market,
  taker: &TakerOrder,
  trades: &[Trade],
) -> Result<(), sqlx::Error> {
  if trades.is_empty() {
    return Ok(());
  }

  // 1. Lock every affected balance row in one fixed order (BTreeSet = sorted).
  //    Two settlements touching the same users then can't deadlock each other.
  let mut keys: BTreeSet<(Uuid, i16)> = BTreeSet::new();
  for t in trades {
    for user in [t.taker_user_id, t.maker_user_id] {
      keys.insert((user, market.base_asset_id));
      keys.insert((user, market.quote_asset_id));
    }
  }
  for (user_id, asset_id) in &keys {
    sqlx::query("SELECT 1 FROM balances WHERE user_id = $1 AND asset_id = $2 FOR UPDATE")
      .bind(user_id)
      .bind(asset_id)
      .fetch_optional(&mut *conn)
      .await?;
  }

  // 2. Apply each trade.
  for t in trades {
    // Idempotency: a replayed trade is skipped, never applied twice.
    let inserted = sqlx::query(
      "INSERT INTO trades
         (id, seq, base_asset_id, quote_asset_id, taker_order_id, maker_order_id,
          taker_user_id, maker_user_id, taker_side, price, quantity, executed_at)
       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
       ON CONFLICT (id) DO NOTHING",
    )
    .bind(t.trade_id)
    .bind(t.seq as i64)
    .bind(market.base_asset_id)
    .bind(market.quote_asset_id)
    .bind(t.taker_order_id)
    .bind(t.maker_order_id)
    .bind(t.taker_user_id)
    .bind(t.maker_user_id)
    .bind(match t.taker_side {
      OrderSide::Buy => "buy",
      OrderSide::Sell => "sell",
    })
    .bind(t.price)
    .bind(t.volume)
    .bind(t.executed_at)
    .execute(&mut *conn)
    .await?
    .rows_affected();

    if inserted == 0 {
      continue;
    }

    // A resting (maker) buyer locked at exactly the trade price. A taker buyer
    // locked at its own limit price, which may be higher than the trade price.
    let (buyer, seller, buyer_limit) = match taker.side {
      OrderSide::Buy => (t.taker_user_id, t.maker_user_id, taker.limit_price),
      OrderSide::Sell => (t.maker_user_id, t.taker_user_id, t.price),
    };

    let cost = t.price * t.volume;
    let locked_cost = buyer_limit * t.volume;
    let refund = locked_cost - cost;
    let (base, quote) = (market.base_asset_id, market.quote_asset_id);

    apply_delta(
      conn,
      buyer,
      quote,
      refund,
      -locked_cost,
      "trade",
      "trade",
      t.trade_id,
    )
    .await?;
    apply_delta(
      conn,
      buyer,
      base,
      t.volume,
      Decimal::ZERO,
      "trade",
      "trade",
      t.trade_id,
    )
    .await?;
    apply_delta(
      conn,
      seller,
      base,
      Decimal::ZERO,
      -t.volume,
      "trade",
      "trade",
      t.trade_id,
    )
    .await?;
    apply_delta(
      conn,
      seller,
      quote,
      cost,
      Decimal::ZERO,
      "trade",
      "trade",
      t.trade_id,
    )
    .await?;
  }

  Ok(())
}

/// Upsert a balance change and record it in the ledger. The CHECK (>= 0)
/// constraints on `balances` make the database reject any change that would
/// overdraw, which aborts the whole transaction.
#[allow(clippy::too_many_arguments)]
async fn apply_delta(
  conn: &mut PgConnection,
  user_id: Uuid,
  asset_id: i16,
  d_available: Decimal,
  d_locked: Decimal,
  change_type: &str,
  ref_type: &str,
  ref_id: Uuid,
) -> Result<(), sqlx::Error> {
  let after: (Decimal, Decimal) = sqlx::query_as(
    "INSERT INTO balances (user_id, asset_id, available, locked)
          VALUES ($1, $2, $3, $4)
     ON CONFLICT (user_id, asset_id) DO UPDATE
             SET available = balances.available + EXCLUDED.available,
                 locked    = balances.locked    + EXCLUDED.locked,
                 updated_at = now()
       RETURNING available, locked",
  )
  .bind(user_id)
  .bind(asset_id)
  .bind(d_available)
  .bind(d_locked)
  .fetch_one(&mut *conn)
  .await?;

  // write_ledger(
  //   conn,
  //   user_id,
  //   asset_id,
  //   change_type,
  //   d_available,
  //   d_locked,
  //   after,
  //   ref_type,
  //   ref_id,
  // )
  // .await

  write_ledger(conn, user_id, asset_id, d_available, d_locked).await
}

#[allow(clippy::too_many_arguments)]
async fn write_ledger(
  conn: &mut PgConnection,
  user_id: Uuid,
  asset_id: i16,
  available: Decimal,
  locked: Decimal,
) -> Result<(), sqlx::Error> {
  sqlx::query(
    "INSERT INTO balance_ledger
       (user_id, asset_id, available, locked)
     VALUES ($1, $2, $3, $4)",
  )
  .bind(user_id)
  .bind(asset_id)
  .bind(available)
  .bind(locked)
  .execute(&mut *conn)
  .await?;
  Ok(())
}

// #[allow(clippy::too_many_arguments)]
// async fn write_ledger(
//   conn: &mut PgConnection,
//   user_id: Uuid,
//   asset_id: i16,
//   change_type: &str,
//   d_available: Decimal,
//   d_locked: Decimal,
//   after: (Decimal, Decimal),
//   ref_type: &str,
//   ref_id: Uuid,
// ) -> Result<(), sqlx::Error> {
//   sqlx::query(
//     "INSERT INTO balance_ledger
//        (user_id, asset_id, change_type, available_delta, locked_delta,
//         available_after, locked_after, ref_type, ref_id)
//      VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
//   )
//   .bind(user_id)
//   .bind(asset_id)
//   .bind(change_type)
//   .bind(d_available)
//   .bind(d_locked)
//   .bind(after.0)
//   .bind(after.1)
//   .bind(ref_type)
//   .bind(ref_id.to_string())
//   .execute(&mut *conn)
//   .await?;
//   Ok(())
// }
