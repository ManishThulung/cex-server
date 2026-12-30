use sqlx::PgPool;

use crate::infrastructure::redis::cache::RedisService;
use crate::modules::assets::service::AssetService;
use crate::modules::auth::service::AuthService;
use crate::modules::balances::service::BalanceService;
use crate::modules::keypair::service::KeyPairService;
use crate::modules::orders::engine::MatchingEngine;
use crate::modules::orders::markets::{MarketEntry, MarketRegistry};
// use crate::modules::orders::model::Orderbook;
use crate::modules::users::service::UserService;
use crate::{config::AppConfig, modules::markets::spots::service::SpotService};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct AppState {
  pub config: AppConfig,
  pub db: PgPool,
  pub users: UserService,
  pub auth: AuthService,
  pub spots: SpotService,
  pub orderbook: Arc<Mutex<MatchingEngine>>, // todo: remove it
  pub keypair: KeyPairService,
  pub assets: AssetService,
  pub balances: BalanceService,
  pub markets: Arc<MarketRegistry>,
  pub redis: RedisService,
}
