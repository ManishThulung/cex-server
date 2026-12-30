use crate::{
  errors::AppError,
  helpers::{extractor::get_user_id, response::ApiResponse},
  modules::orders::{
    dto::CreateOrderRequest,
    markets::MarketStatus,
    settlement::{TakerOrder, lock_funds, lock_requirement, settle_trades, unlock_funds},
    types::OrderStatus,
  },
  state::AppState,
};
use actix_web::{HttpRequest, HttpResponse, web};
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;
// Handlers for the per-market registry (markets.rs), written against YOUR
// signatures: place_order / cancel_order on the engine, and
// lock_requirement / lock_funds / unlock_funds / settle_trades as in your
// pasted create_order. NOT compiled here (needs actix, sqlx and your AppState).
//
// Assumptions to check:
//  - lock_funds returns Result<bool, _> (false = insufficient funds). If yours
//    returns Result<()> and errors on insufficient funds, delete the `if !locked` block.
//  - `tracing` is your logger; swap in `log::` if that is what you use.
//  - AppState has `markets: MarketRegistry` instead of `orderbook: Mutex<MatchingEngine>`.
//
// Routes:
//   POST   /orders                              (symbol stays in the body)
//   DELETE /markets/{symbol}/orders/{order_id}  (cancel must know the market)
//   GET    /markets/{symbol}/depth

pub async fn create_order(
  req: HttpRequest,
  state: web::Data<AppState>,
  body: web::Json<CreateOrderRequest>,
) -> Result<HttpResponse, AppError> {
  let user_id = get_user_id(&req)?;
  let payload = body.into_inner();

  // Validate before any money moves. The engine no longer checks this, and a
  // negative amount would "lock" in the wrong direction.
  if payload.price <= Decimal::ZERO || payload.volume <= Decimal::ZERO {
    return Ok(HttpResponse::BadRequest().json(ApiResponse::<()> {
      success: false,
      message: String::from("price and volume must be greater than zero"),
      data: None,
    }));
  }

  let spot = state.spots.find_by_symbol(payload.symbol).await?;
  let market = state.markets.get(spot.id).ok_or(AppError::NotFound)?;
  if !market.status().allows_new_orders() {
    return Ok(HttpResponse::ServiceUnavailable().json(ApiResponse::<()> {
      success: false,
      message: String::from("market is not accepting new orders"),
      data: None,
    }));
  }

  let order_id = Uuid::new_v4();
  let (base, quote) = (spot.base_asset.id, spot.quote_asset.id);
  let (lock_asset, lock_amount) =
    lock_requirement(payload.side, payload.price, payload.volume, base, quote);

  // 1. Reserve funds: short transaction, committed BEFORE the order can match.
  let mut tx = state.db.begin().await?;
  let locked = lock_funds(&mut tx, user_id, lock_asset, lock_amount).await?;
  if !locked {
    // `tx` is dropped here -> rollback; nothing to undo.
    return Ok(HttpResponse::BadRequest().json(ApiResponse::<()> {
      success: false,
      message: String::from("insufficient balance"),
      data: None,
    }));
  }
  tx.commit().await?;

  // 2. Match, in memory only. The closure is synchronous, so the market's lock
  //    is released before the next .await. Two ways this can fail, and both
  //    must give the reservation back because it is already committed:
  //      Ok(Err(_)) -> the engine rejected the order (e.g. duplicate id)
  //      Err(_)     -> the market's engine is broken and has been halted
  let outcome = match market.with_engine(|engine| {
    engine.place_order(
      payload.side,
      payload.price,
      payload.volume,
      user_id,
      order_id,
    )
  }) {
    Ok(Ok(placed)) => Ok(placed),
    Ok(Err(e)) => Err((HttpResponse::BadRequest(), e.to_string())),
    Err(e) => Err((HttpResponse::ServiceUnavailable(), e.to_string())),
  };

  let place_result = match outcome {
    Ok(placed) => placed,
    Err((mut response, message)) => {
      let mut tx = state.db.begin().await?;
      unlock_funds(&mut tx, user_id, lock_asset, lock_amount).await?;
      tx.commit().await?;
      return Ok(response.json(ApiResponse::<()> {
        success: false,
        message: format!("Failed to create order: {message}"),
        data: None,
      }));
    }
  };

  // 3. Settle everything this order produced in ONE short transaction.
  //    settle_trades is idempotent per trade id, so a retry is safe.
  //    The book has already changed here. Ideally write `place_result.trades`
  //    to a durable outbox (e.g. a Redis stream) before this step so a worker
  //    can replay them if the process dies right now.
  let taker = TakerOrder {
    user_id,
    order_id,
    side: payload.side,
    limit_price: payload.price,
  };

  // A self-trade-prevented order drops its unfilled remainder (it does not
  // rest), so that part of the reservation has to be released too.
  let release_leftover =
    place_result.status == OrderStatus::SelfTradePrevented && !place_result.remaining.is_zero();

  if !place_result.trades.is_empty() || release_leftover {
    let mut attempt: u32 = 0;
    loop {
      attempt += 1;

      let outcome = async {
        let mut tx = state.db.begin().await?;
        settle_trades(&mut tx, base, quote, &taker, &place_result.trades).await?;
        if release_leftover {
          let (asset, amount) = lock_requirement(
            payload.side,
            payload.price,
            place_result.remaining,
            base,
            quote,
          );
          unlock_funds(&mut tx, user_id, asset, amount).await?;
        }
        tx.commit().await?;
        Ok::<(), AppError>(())
      }
      .await;

      match outcome {
        Ok(()) => break,
        Err(e) if attempt < 3 => {
          // tracing::warn!("settlement attempt {attempt} for order {order_id} failed: {e}");
          tokio::time::sleep(std::time::Duration::from_millis(50 * u64::from(attempt))).await;
        }
        Err(e) => {
          // The book and the database now disagree about this order. Alert
          // loudly and halt THIS market until it is reconciled.
          // tracing::error!("settlement FAILED for order {order_id}: {e}");
          market.set_status(MarketStatus::Halted);
          return Err(e);
        }
      }
    }
  }

  Ok(HttpResponse::Created().json(ApiResponse {
    success: true,
    message: String::from("order created successfully"),
    data: Some(json!({
      "order_id": order_id,
      "market_id": spot.id,
      "status": place_result.status,
      "filled": place_result.filled,
      "remaining": place_result.remaining,
      "trades": place_result.trades,
    })),
  }))
}

pub async fn delete_order(
  req: HttpRequest,
  state: web::Data<AppState>,
  path: web::Path<(String, Uuid)>,
) -> Result<HttpResponse, AppError> {
  let user_id = get_user_id(&req)?;
  let (symbol, order_id) = path.into_inner();

  let spot = state.spots.find_by_symbol(symbol).await?;
  let market = state.markets.get(spot.id).ok_or(AppError::NotFound)?;
  if !market.status().allows_cancels() {
    return Ok(HttpResponse::ServiceUnavailable().json(ApiResponse::<()> {
      success: false,
      message: String::from("market is halted"),
      data: None,
    }));
  }

  let cancelled = match market.with_engine(|engine| engine.cancel_order(order_id, user_id)) {
    Ok(Ok(order)) => order,
    // NotFound and Forbidden answer identically, so order ids can't be probed.
    Ok(Err(_)) => {
      return Ok(HttpResponse::NotFound().json(ApiResponse::<()> {
        success: false,
        message: String::from("order not found"),
        data: None,
      }));
    }
    Err(e) => {
      return Ok(HttpResponse::ServiceUnavailable().json(ApiResponse::<()> {
        success: false,
        message: e.to_string(),
        data: None,
      }));
    }
  };

  // Release what the unfilled remainder still has reserved. If this fails the
  // order is already out of the book, so retry it or let the reconciliation
  // job (locked == sum of open orders' reservations) find and release it.
  let (asset, amount) = lock_requirement(
    cancelled.side,
    cancelled.price,
    cancelled.remaining,
    spot.base_asset.id,
    spot.quote_asset.id,
  );
  let mut tx = state.db.begin().await?;
  unlock_funds(&mut tx, user_id, asset, amount).await?;
  tx.commit().await?;

  Ok(HttpResponse::Ok().json(ApiResponse::<()> {
    success: true,
    message: String::from("order deleted successfully"),
    data: None,
  }))
}

pub async fn get_depth(
  state: web::Data<AppState>,
  path: web::Path<String>,
) -> Result<HttpResponse, AppError> {
  let spot = state.spots.find_by_symbol(path.into_inner()).await?;
  let market = state.markets.get(spot.id).ok_or(AppError::NotFound)?;

  match market.with_engine(|engine| engine.depth()) {
    Ok(depth) => Ok(HttpResponse::Ok().json(depth)),
    Err(e) => Ok(HttpResponse::ServiceUnavailable().json(ApiResponse::<()> {
      success: false,
      message: e.to_string(),
      data: None,
    })),
  }
}
