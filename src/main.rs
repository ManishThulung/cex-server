use actix_cors::Cors;
use actix_web::{App, HttpResponse, HttpServer, http, middleware::Logger, web};
use server::{
  config::AppConfig,
  db::create_pool,
  infrastructure::redis::{cache::RedisService, conn::create_redis_pool},
  modules::{
    assets::{
      repository::AssetRepository, routes::configure as configure_asset_routes,
      service::AssetService,
    },
    auth::{
      repository::AuthRepository, routes::configure as configure_auth_routes, service::AuthService,
    },
    balances::{
      repository::BalanceRepository, routes::configure as configure_balance_routes,
      service::BalanceService,
    },
    keypair::{repository::KeyPairRepository, service::KeyPairService},
    markets::spots::{
      repository::SpotRepository, routes::configure as configure_spot_routes, service::SpotService,
    },
    orders::{
      engine::MatchingEngine,
      markets::{MarketRegistry, MarketStatus},
      routes::configure as configure_order_routes,
    },
    users::{
      repository::UserRepository, routes::configure as configure_user_routes, service::UserService,
    },
  },
  state::AppState,
};
use std::sync::{Arc, Mutex};

#[actix_web::main]
async fn main() -> std::io::Result<()> {
  dotenvy::dotenv().ok();

  env_logger::init();

  let config = AppConfig::from_env().expect("Invalid application configuration");

  let db_pool = create_pool(&config)
    .await
    .expect("Failed to connect to PostgreSQL");

  let redis_pool = create_redis_pool(&config.redis_url, config.redis_pool_max_size)
    .expect("Failed to create Redis pool");

  // run_migrations(&pool)
  //   .await
  //   .expect("Failed to run database migrations");

  let users = UserService::new(UserRepository::new(db_pool.clone()));
  let auth = AuthService::new(AuthRepository::new(db_pool.clone()));
  let spots = SpotService::new(SpotRepository::new(db_pool.clone()));
  let keypair = KeyPairService::new(KeyPairRepository::new(db_pool.clone()));
  let assets = AssetService::new(AssetRepository::new(db_pool.clone()));
  let balances = BalanceService::new(BalanceRepository::new(db_pool.clone()));
  let orderbook = Arc::new(Mutex::new(MatchingEngine::new()));
  let markets = Arc::new(MarketRegistry::new());

  let redis = RedisService::new(redis_pool);

  for spot in spots
    .find_all()
    .await
    .map_err(|e| std::io::Error::other(format!("failed to load markets: {e}")))?
  {
    markets.register(spot.id, MarketStatus::Active);
  }

  let state = web::Data::new(AppState {
    config: config.clone(),
    db: db_pool.clone(),
    users,
    auth,
    spots,
    orderbook,
    keypair,
    assets,
    balances,
    markets,

    redis,
  });

  let host = config.host.clone();
  let port = config.port;

  log::info!("Starting server on {host}:{port}");

  HttpServer::new(move || {
    let cors = Cors::default()
      .allowed_origin(&config.frontend_url)
      .allowed_methods(vec!["GET", "POST", "PUT", "PATCH", "DELETE"])
      .allowed_headers(vec![
        http::header::CONTENT_TYPE,
        http::header::AUTHORIZATION,
      ])
      .supports_credentials()
      .max_age(3600);
    App::new()
      .app_data(state.clone())
      .wrap(Logger::default())
      .wrap(cors)
      .route(
        "/health",
        web::get().to(|| async {
          HttpResponse::Ok().json(serde_json::json!({
              "status": "ok"
          }))
        }),
      )
      .service(
        web::scope("/api/v1")
          .configure(configure_user_routes)
          .configure(configure_order_routes)
          .configure(configure_auth_routes)
          .configure(configure_asset_routes)
          .configure(configure_spot_routes)
          .configure(configure_balance_routes),
      )
  })
  .bind((host, port))?
  .run()
  .await
}
