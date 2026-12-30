//! One matching engine per market.
//!
//! Each market gets its own `MatchingEngine` behind its own lock, so:
//!  - orders in different markets match in parallel (no shared lock),
//!  - a bug or panic in one market can't corrupt or block another,
//!  - each market can be halted on its own.
//!
//! Lock rules (this is what keeps it fast and deadlock-free):
//!  1. The registry's RwLock is held only long enough to clone an `Arc`.
//!  2. An engine's Mutex is only ever taken through `with_engine`, whose closure
//!     is synchronous, so the guard can never be held across an `.await`.
//!  3. Never hold one market's lock while taking another's. Cross-market work
//!     (there shouldn't be any) must lock them one after the other.

use crate::modules::orders::engine::MatchingEngine;
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use uuid::Uuid;

/// Change this alias to whatever type `spots.id` has in your database
/// (Uuid, i32, i64 ...). Anything `Copy + Eq + Hash` works.
pub type MarketId = Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketStatus {
  /// New orders and cancels allowed.
  Active,
  /// Cancels allowed, new orders rejected (users can pull their orders).
  CancelOnly,
  /// Nothing allowed. Also set automatically if the engine panicked.
  Halted,
}

impl MarketStatus {
  pub fn allows_new_orders(self) -> bool {
    self == MarketStatus::Active
  }

  pub fn allows_cancels(self) -> bool {
    self != MarketStatus::Halted
  }

  fn to_u8(self) -> u8 {
    match self {
      MarketStatus::Active => 0,
      MarketStatus::CancelOnly => 1,
      MarketStatus::Halted => 2,
    }
  }

  fn from_u8(v: u8) -> Self {
    match v {
      0 => MarketStatus::Active,
      1 => MarketStatus::CancelOnly,
      _ => MarketStatus::Halted,
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketError {
  /// The engine's lock was poisoned by a panic. The market has been halted;
  /// its book may be half-updated and must be rebuilt (from Redis) before use.
  Unavailable,
}

impl fmt::Display for MarketError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      MarketError::Unavailable => write!(f, "market is temporarily unavailable"),
    }
  }
}

impl std::error::Error for MarketError {}

/// One market: its engine plus its trading status.
pub struct MarketEntry {
  engine: Mutex<MatchingEngine>,
  status: AtomicU8,
}

impl MarketEntry {
  pub fn new(status: MarketStatus) -> Self {
    Self {
      engine: Mutex::new(MatchingEngine::new()),
      status: AtomicU8::new(status.to_u8()),
    }
  }

  pub fn status(&self) -> MarketStatus {
    MarketStatus::from_u8(self.status.load(Ordering::SeqCst))
  }

  pub fn set_status(&self, status: MarketStatus) {
    self.status.store(status.to_u8(), Ordering::SeqCst);
  }

  /// Run `f` with exclusive access to this market's engine.
  ///
  /// `f` is synchronous on purpose: the lock cannot be held across an `.await`,
  /// and it is released the moment `f` returns. Do the database work before
  /// and after this call, never inside it.
  ///
  /// If an earlier call panicked while holding the lock, the engine state is
  /// untrustworthy: the market is halted and `Unavailable` is returned.
  pub fn with_engine<R>(&self, f: impl FnOnce(&mut MatchingEngine) -> R) -> Result<R, MarketError> {
    match self.engine.lock() {
      Ok(mut engine) => Ok(f(&mut engine)),
      Err(_poisoned) => {
        self.set_status(MarketStatus::Halted);
        Err(MarketError::Unavailable)
      }
    }
  }
}

/// All markets, keyed by market id.
#[derive(Default)]
pub struct MarketRegistry {
  markets: RwLock<HashMap<MarketId, Arc<MarketEntry>>>,
}

impl MarketRegistry {
  pub fn new() -> Self {
    Self::default()
  }

  /// Look up a market. The registry lock is released before this returns; the
  /// caller then locks the market's own engine via `with_engine`.
  pub fn get(&self, id: MarketId) -> Option<Arc<MarketEntry>> {
    self.read().get(&id).cloned()
  }

  /// Create the market if it doesn't exist yet. Only call this with an id that
  /// came from your `spots` table, never from raw user input, or a typo would
  /// create a new empty market.
  pub fn get_or_create(&self, id: MarketId) -> Arc<MarketEntry> {
    if let Some(existing) = self.get(id) {
      return existing;
    }
    let mut map = self.markets.write().unwrap_or_else(PoisonError::into_inner);
    // Re-check under the write lock: another thread may have created it.
    map
      .entry(id)
      .or_insert_with(|| Arc::new(MarketEntry::new(MarketStatus::Active)))
      .clone()
  }

  /// Register a market with a specific status (e.g. at startup, from the DB).
  /// Returns false if it already existed (its status is left unchanged).
  pub fn register(&self, id: MarketId, status: MarketStatus) -> bool {
    let mut map = self.markets.write().unwrap_or_else(PoisonError::into_inner);
    if map.contains_key(&id) {
      return false;
    }
    map.insert(id, Arc::new(MarketEntry::new(status)));
    true
  }

  pub fn market_ids(&self) -> Vec<MarketId> {
    self.read().keys().copied().collect()
  }

  fn read(&self) -> std::sync::RwLockReadGuard<'_, HashMap<MarketId, Arc<MarketEntry>>> {
    // The map is only ever mutated by single insert operations, so it is always
    // consistent even if a thread panicked while holding the lock.
    self.markets.read().unwrap_or_else(PoisonError::into_inner)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::modules::orders::dto::OrderSide;
  use rust_decimal::Decimal;
  use std::panic::{AssertUnwindSafe, catch_unwind};

  fn d(n: i64) -> Decimal {
    Decimal::from(n)
  }

  fn place(
    market: &MarketEntry,
    side: OrderSide,
    price: i64,
    vol: i64,
    user: u128,
  ) -> crate::modules::orders::types::PlaceResult {
    market
      .with_engine(|e| {
        e.place_order(
          side,
          d(price),
          d(vol),
          Uuid::from_u128(user),
          Uuid::new_v4(),
        )
      })
      .unwrap()
      .unwrap()
  }

  #[test]
  fn markets_have_independent_books() {
    let reg = MarketRegistry::new();
    let sol = reg.get_or_create(Uuid::new_v4());
    let eth = reg.get_or_create(Uuid::new_v4());

    place(&sol, OrderSide::Sell, 100, 5, 1);
    // Same price, opposite side, other market: must NOT match.
    let r = place(&eth, OrderSide::Buy, 100, 5, 2);
    assert!(r.trades.is_empty());

    assert_eq!(sol.with_engine(|e| e.best_ask()).unwrap(), Some(d(100)));
    assert_eq!(sol.with_engine(|e| e.best_bid()).unwrap(), None);
    assert_eq!(eth.with_engine(|e| e.best_bid()).unwrap(), Some(d(100)));
    assert_eq!(eth.with_engine(|e| e.best_ask()).unwrap(), None);
  }

  #[test]
  fn matching_still_works_inside_one_market() {
    let reg = MarketRegistry::new();
    let m = reg.get_or_create(Uuid::new_v4());
    place(&m, OrderSide::Sell, 100, 5, 1);
    let r = place(&m, OrderSide::Buy, 100, 5, 2);
    assert_eq!(r.trades.len(), 1);
  }

  #[test]
  fn get_unknown_is_none_and_get_or_create_is_stable() {
    let reg = MarketRegistry::new();
    let id = Uuid::new_v4();
    assert!(reg.get(id).is_none());

    let a = reg.get_or_create(id);
    let b = reg.get_or_create(id);
    assert!(Arc::ptr_eq(&a, &b)); // same market, not a fresh one
    assert!(reg.get(id).is_some());
    assert_eq!(reg.market_ids(), vec![id]);
  }

  #[test]
  fn register_does_not_overwrite_existing() {
    let reg = MarketRegistry::new();
    let id = Uuid::new_v4();
    assert!(reg.register(id, MarketStatus::CancelOnly));
    assert!(!reg.register(id, MarketStatus::Active));
    assert_eq!(reg.get(id).unwrap().status(), MarketStatus::CancelOnly);
  }

  #[test]
  fn status_rules() {
    assert!(MarketStatus::Active.allows_new_orders());
    assert!(!MarketStatus::CancelOnly.allows_new_orders());
    assert!(MarketStatus::CancelOnly.allows_cancels());
    assert!(!MarketStatus::Halted.allows_cancels());

    let m = MarketEntry::new(MarketStatus::Active);
    m.set_status(MarketStatus::Halted);
    assert_eq!(m.status(), MarketStatus::Halted);
  }

  #[test]
  fn a_panic_halts_only_that_market() {
    let reg = MarketRegistry::new();
    let bad = reg.get_or_create(Uuid::new_v4());
    let good = reg.get_or_create(Uuid::new_v4());

    let crashed = catch_unwind(AssertUnwindSafe(|| {
      let _ = bad.with_engine(|_| panic!("boom"));
    }));
    assert!(crashed.is_err());

    assert_eq!(
      bad.with_engine(|e| e.best_bid()),
      Err(MarketError::Unavailable)
    );
    assert_eq!(bad.status(), MarketStatus::Halted);

    // The other market is unaffected.
    assert_eq!(good.status(), MarketStatus::Active);
    place(&good, OrderSide::Buy, 10, 1, 1);
    assert_eq!(good.with_engine(|e| e.best_bid()).unwrap(), Some(d(10)));
  }

  #[test]
  fn parallel_markets_do_not_interfere() {
    let reg = Arc::new(MarketRegistry::new());
    let ids: Vec<MarketId> = (0..8).map(|_| Uuid::new_v4()).collect();

    let handles: Vec<_> = ids
      .iter()
      .map(|&id| {
        let reg = Arc::clone(&reg);
        std::thread::spawn(move || {
          let m = reg.get_or_create(id);
          for i in 0..200 {
            place(&m, OrderSide::Sell, 100, 1, 1000 + i);
          }
          let mut trades = 0;
          for i in 0..200 {
            trades += place(&m, OrderSide::Buy, 100, 1, 2000 + i).trades.len();
          }
          trades
        })
      })
      .collect();

    for h in handles {
      // Each market matched exactly its own 200 orders.
      assert_eq!(h.join().unwrap(), 200);
    }
    assert_eq!(reg.market_ids().len(), 8);
  }

  #[test]
  fn concurrent_get_or_create_yields_one_market() {
    let reg = Arc::new(MarketRegistry::new());
    let id = Uuid::new_v4();

    let handles: Vec<_> = (0..16)
      .map(|_| {
        let reg = Arc::clone(&reg);
        std::thread::spawn(move || reg.get_or_create(id))
      })
      .collect();

    let entries: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    for e in &entries[1..] {
      assert!(Arc::ptr_eq(&entries[0], e));
    }
    assert_eq!(reg.market_ids().len(), 1);
  }
}
