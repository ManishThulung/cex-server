use crate::{
  errors::AppError,
  helpers::{extractor::get_user_id, response::ApiResponse},
  modules::orders::{
    dto::{CreateOrderRequest, OrderParams},
    settlement::{TakerOrder, lock_funds, lock_requirement, settle_trades, unlock_funds},
    types::OrderStatus,
  },
  state::AppState,
};
use actix_web::{HttpRequest, HttpResponse, web};
use serde_json::json;
use uuid::Uuid;

pub async fn create_order(
  req: HttpRequest,
  state: web::Data<AppState>,
  body: web::Json<CreateOrderRequest>,
) -> Result<HttpResponse, AppError> {
  let user_id = get_user_id(&req)?;

  let order_id = Uuid::new_v4();
  let payload = body.into_inner();
  let spot = state.spots.find_by_symbol(payload.symbol).await?;
  let (lock_asset_id, lock_amount) = lock_requirement(
    payload.side,
    payload.price,
    payload.volume,
    spot.base_asset.id,
    spot.quote_asset.id,
  );

  let mut tx = state.db.begin().await?;
  let locked = lock_funds(&mut tx, user_id, lock_asset_id, lock_amount).await?;
  if !locked {
    // `tx` is dropped here -> rollback; there is nothing to undo.
    return Ok(HttpResponse::BadRequest().json(ApiResponse::<()> {
      success: false,
      message: String::from("insufficient balance"),
      data: None,
    }));
  }
  tx.commit().await?;

  let result = {
    let mut orderbook = state.orderbook.lock().unwrap();
    orderbook.place_order(
      payload.side,
      payload.price,
      payload.volume,
      user_id,
      order_id,
    )
  };

  let place_result = match result {
    Ok(r) => r,
    Err(error) => {
      let mut tx = state.db.begin().await?;
      unlock_funds(&mut tx, user_id, lock_asset_id, lock_amount).await?;
      tx.commit().await?;
      return Ok(HttpResponse::BadRequest().json(ApiResponse::<()> {
        success: false,
        message: format!("Failed to create order: {error:?}"),
        data: None,
      }));
    }
  };

  let taker = TakerOrder {
    user_id,
    order_id,
    side: payload.side,
    limit_price: payload.price,
  };

  let release_self_prevented_leftover =
    place_result.status == OrderStatus::SelfTradePrevented && !place_result.remaining.is_zero();

  let mut tx = state.db.begin().await?;
  settle_trades(
    &mut tx,
    spot.base_asset.id,
    spot.quote_asset.id,
    &taker,
    &place_result.trades,
  )
  .await?;
  if release_self_prevented_leftover {
    let (release_asset_id, release_amount) = lock_requirement(
      payload.side,
      payload.price,
      payload.volume,
      spot.base_asset.id,
      spot.quote_asset.id,
    );
    unlock_funds(&mut tx, user_id, release_asset_id, release_amount).await?;
  }
  tx.commit().await?;

  Ok(HttpResponse::Created().json(ApiResponse {
    success: true,
    message: String::from("order created successfully"),
    data: Some(json!({
      "order_id": order_id,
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
  path: web::Path<OrderParams>,
) -> Result<HttpResponse, AppError> {
  let user_id = get_user_id(&req)?;

  // todo: release fund
  let result = {
    let mut orderbook = state.orderbook.lock().unwrap();
    orderbook.cancel_order(path.order_id, user_id)
  };

  match result {
    Ok(_) => Ok(HttpResponse::Ok().json(ApiResponse::<()> {
      success: true,
      message: String::from("order deleted successfully"),
      data: None,
    })),
    Err(_) => Ok(HttpResponse::NotFound().json(ApiResponse::<()> {
      success: false,
      message: String::from("order not found"),
      data: None,
    })),
  }
}

pub async fn get_orders(state: web::Data<AppState>) -> Result<HttpResponse, AppError> {
  let orderbook = state.orderbook.lock().unwrap();
  Ok(HttpResponse::Ok().json(orderbook.depth()))
}
