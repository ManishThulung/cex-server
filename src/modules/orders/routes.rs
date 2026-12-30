use crate::middlewares::auth::auth_middleware;
use crate::modules::orders::handler::{create_order, delete_order, get_depth};
use crate::modules::orders::ws::order_ws;
use actix_web::middleware::from_fn;
use actix_web::web;

pub fn configure(cfg: &mut web::ServiceConfig) {
  cfg.service(
    web::scope("/orders")
      .route("/ws", web::get().to(order_ws))
      .route("/{symbol}", web::get().to(get_depth))
      .service(
        web::scope("")
          .wrap(from_fn(auth_middleware))
          .route("", web::post().to(create_order))
          .route("/{order_id}", web::delete().to(delete_order)),
      ),
  );
}
