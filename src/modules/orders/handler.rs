use crate::{
  errors::AppError,
  helpers::{extractor::get_user_id, response::ApiResponse},
  modules::orders::dto::{CreateOrderRequest, OrderParams},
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

  ////// this can lead to race conditions if multiple orders are placed at the same time,
  //// so update the balance directly (apply row level locks)
  let balance = state
    .balances
    .get_balance(user_id, payload.asset_id)
    .await?;
  if balance.available < payload.volume * payload.price {
    return Ok(HttpResponse::BadRequest().json(ApiResponse::<()> {
      success: false,
      message: String::from("insufficient balance"),
      data: None,
    }));
  }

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

  match result {
    Ok(place_result) => {
      // trade happened, update balances for both maker and taker
      if !place_result.trades.is_empty() {}
      Ok(HttpResponse::Created().json(ApiResponse {
        success: true,
        message: String::from("order created successfully"),
        data: Some(json!({
          "order_id": order_id,
          "trades": place_result.trades,
          // "remaining_volume": place_result.remaining_volume,
        })),
      }))
    }
    Err(error) => Ok(HttpResponse::BadRequest().json(ApiResponse::<()> {
      success: false,
      message: format!("Failed to create order: {error:?}"),
      data: None,
    })),
  }
}

pub async fn delete_order(
  req: HttpRequest,
  state: web::Data<AppState>,
  path: web::Path<OrderParams>,
) -> Result<HttpResponse, AppError> {
  let user_id = get_user_id(&req)?;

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
