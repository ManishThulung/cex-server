use crate::{
  errors::AppError,
  helpers::{extractor::get_user_id, response::ApiResponse},
  modules::balances::dto::CreditBalanceRequest,
  state::AppState,
};
use actix_web::{HttpRequest, HttpResponse, web};
use serde_json::json;
use validator::Validate;

pub async fn get_balances(
  req: HttpRequest,
  state: web::Data<AppState>,
) -> Result<HttpResponse, AppError> {
  let user_id = get_user_id(&req)?;

  match state.balances.get_user_balances(user_id).await {
    Ok(balances) => Ok(HttpResponse::Ok().json(ApiResponse {
      success: true,
      message: "Balances fetched successfully".to_string(),
      data: Some(balances),
    })),
    Err(error) => {
      log::error!("Failed to fetch balances: {error}");

      Ok(HttpResponse::InternalServerError().json(ApiResponse::<()> {
        success: false,
        message: "Failed to fetch balances".to_string(),
        data: None,
      }))
    }
  }
}

pub async fn get_balance(
  req: HttpRequest,
  state: web::Data<AppState>,
  path: web::Path<i16>,
) -> Result<HttpResponse, AppError> {
  let user_id = get_user_id(&req)?;
  let asset_id = path.into_inner();

  match state.balances.get_balance(user_id, asset_id).await {
    Ok(balance) => Ok(HttpResponse::Ok().json(ApiResponse {
      success: true,
      message: "Balance fetched successfully".to_string(),
      data: Some(balance),
    })),
    Err(AppError::NotFound) => Ok(HttpResponse::NotFound().json(ApiResponse::<()> {
      success: false,
      message: "Balance not found".to_string(),
      data: None,
    })),
    Err(error) => {
      log::error!("Failed to fetch balance: {error}");

      Ok(HttpResponse::InternalServerError().json(ApiResponse::<()> {
        success: false,
        message: "Failed to fetch balance".to_string(),
        data: None,
      }))
    }
  }
}

/// Creates a zero balance for the authenticated user.
/// Does not credit any funds.
pub async fn create_balance(
  req: HttpRequest,
  state: web::Data<AppState>,
  path: web::Path<i16>,
) -> Result<HttpResponse, AppError> {
  let user_id = get_user_id(&req)?;
  let asset_id = path.into_inner();

  match state.balances.create_balance(user_id, asset_id).await {
    Ok(balance) => Ok(HttpResponse::Created().json(ApiResponse {
      success: true,
      message: "Balance account created successfully".to_string(),
      data: Some(balance),
    })),
    Err(AppError::NotFound) => Ok(HttpResponse::NotFound().json(ApiResponse::<()> {
      success: false,
      message: "Asset not found or inactive".to_string(),
      data: None,
    })),
    Err(error) => {
      log::error!("Failed to create balance: {error}");

      Ok(HttpResponse::InternalServerError().json(ApiResponse::<()> {
        success: false,
        message: "Failed to create balance".to_string(),
        data: None,
      }))
    }
  }
}

/// Only expose this through an admin-protected route or call it from
/// a verified deposit-processing workflow.
pub async fn credit_balance(
  req: HttpRequest,
  state: web::Data<AppState>,
  body: web::Json<CreditBalanceRequest>,
) -> Result<HttpResponse, AppError> {
  let user_id = get_user_id(&req)?;

  let payload = body.into_inner();

  if let Err(errors) = payload.validate() {
    return Ok(HttpResponse::BadRequest().json(ApiResponse::<()> {
      success: false,
      message: format!("Invalid request: {errors}"),
      data: None,
    }));
  }

  match state
    .balances
    .credit_balance(user_id, payload.asset_id, payload.amount)
    .await
  {
    Ok(balance) => Ok(HttpResponse::Ok().json(ApiResponse {
      success: true,
      message: "Balance credited successfully".to_string(),
      data: Some(json!({
          "balance": balance
      })),
    })),
    // Err(AppError::) => Ok(HttpResponse::BadRequest().json(ApiResponse::<()> {
    //   success: false,
    //   message: "Amount must be greater than zero".to_string(),
    //   data: None,
    // })),
    Err(AppError::NotFound) => Ok(HttpResponse::NotFound().json(ApiResponse::<()> {
      success: false,
      message: "Asset not found or inactive".to_string(),
      data: None,
    })),
    Err(error) => {
      log::error!("Failed to credit balance: {error}");

      Ok(HttpResponse::InternalServerError().json(ApiResponse::<()> {
        success: false,
        message: "Failed to credit balance".to_string(),
        data: None,
      }))
    }
  }
}
