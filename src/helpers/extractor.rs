use actix_web::{HttpMessage, HttpRequest};

use uuid::Uuid;

use crate::errors::AppError;
use crate::helpers::jwt::Claims;

pub fn get_user_id(req: &HttpRequest) -> Result<Uuid, AppError> {
  let claims = req
    .extensions()
    .get::<Claims>()
    .cloned()
    .ok_or(AppError::Unauthorized)?;

  let user_id = Uuid::parse_str(&claims.sub).map_err(|_| AppError::Unauthorized)?;

  Ok(user_id)
}
