use std::time::{Duration, Instant};

use actix::{Actor, ActorContext, AsyncContext, StreamHandler};
use actix_web::{Error, HttpRequest, HttpResponse, web};
use actix_web_actors::ws;
use serde_json::json;

use crate::state::AppState;

/// How often the current orders are pushed to each client.
const PUSH_INTERVAL: Duration = Duration::from_secs(2);
/// Drop the connection if the client has been silent for this long.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(10);

pub struct OrderWs {
  state: web::Data<AppState>,
  last_seen: Instant,
}

impl OrderWs {
  fn new(state: web::Data<AppState>) -> Self {
    Self {
      state,
      last_seen: Instant::now(),
    }
  }

  /// Send the same data as `GET /orders`.
  fn push_orders(&self, ctx: &mut ws::WebsocketContext<Self>) {
    // The lock is released at the end of this statement, before serializing.
    let depth = self.state.orderbook.lock().unwrap().depth();
    ctx.text(json!({ "event": "orders", "data": depth }).to_string());
  }
}

impl Actor for OrderWs {
  type Context = ws::WebsocketContext<Self>;

  fn started(&mut self, ctx: &mut Self::Context) {
    // Send once right away so the client doesn't wait for the first tick.
    self.push_orders(ctx);

    ctx.run_interval(PUSH_INTERVAL, |actor, ctx| {
      if actor.last_seen.elapsed() > CLIENT_TIMEOUT {
        ctx.stop();
        return;
      }
      // Browsers answer pings automatically, which keeps `last_seen` fresh.
      ctx.ping(b"");
      actor.push_orders(ctx);
    });
  }
}

impl StreamHandler<Result<ws::Message, ws::ProtocolError>> for OrderWs {
  fn handle(&mut self, message: Result<ws::Message, ws::ProtocolError>, ctx: &mut Self::Context) {
    self.last_seen = Instant::now();

    match message {
      Ok(ws::Message::Ping(payload)) => ctx.pong(&payload),
      Ok(ws::Message::Close(reason)) => {
        ctx.close(reason);
        ctx.stop();
      }
      // Push-only connection: anything else from the client is ignored.
      Ok(_) => {}
      Err(_) => ctx.stop(),
    }
  }
}

/// `GET /api/v1/orders/ws`
pub async fn order_ws(
  req: HttpRequest,
  stream: web::Payload,
  state: web::Data<AppState>,
) -> Result<HttpResponse, Error> {
  ws::start(OrderWs::new(state), &req, stream)
}
