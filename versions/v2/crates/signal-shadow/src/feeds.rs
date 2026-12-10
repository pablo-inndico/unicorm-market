//! Public market-data feeds: the depth stream into the canonical local book
//! and the aggregated-trade stream into the sweep detector.
use v2_entry_signals::{BestQuote, Direction, MinuteBars};
use v2_market_data_binance::{AdapterConfig, BinancePublicAdapter};
use v2_runtime_core::{
    AggressorSide, BookDepth, BookValidity, LocalOrderBook, MarketEvent, MarketStateSnapshot,
    UnixMicros,
};
use v2_signal_shadow::{SignalBoard, StallWatch};

const SYMBOL: &str = "BTCUSDT";
const MAX_EVENTS_PER_TURN: usize = 4_096;
const RESTART_AFTER_US: u64 = 10_000_000;

/// One adapter that is restarted after a terminal failure, or after going
/// silent for too long, instead of ending the run: a feed outage is a data
/// gap, not a crash.
struct Feed {
    name: &'static str,
    config: fn() -> AdapterConfig,
    adapter: Option<BinancePublicAdapter>,
    retry_at_us: UnixMicros,
    restarts: u64,
    /// Set for a feed that is never legitimately quiet.
    watch: Option<StallWatch>,
}

impl Feed {
    fn start(name: &'static str, config: fn() -> AdapterConfig) -> Result<Self, String> {
        Ok(Self {
            name,
            config,
            adapter: Some(BinancePublicAdapter::start(config())?),
            retry_at_us: 0,
            restarts: 0,
            watch: None,
        })
    }
    /// Next event, if any. A failed adapter is dropped and restarted later.
    fn poll(&mut self, now_us: UnixMicros) -> Option<MarketEvent> {
        if self.adapter.is_none() && now_us >= self.retry_at_us {
            self.retry_at_us = now_us + RESTART_AFTER_US;
            match BinancePublicAdapter::start((self.config)()) {
                Ok(adapter) => {
                    println!("[feed] {} restarted", self.name);
                    self.restarts += 1;
                    if let Some(watch) = self.watch.as_mut() {
                        watch.heard(now_us);
                    }
                    self.adapter = Some(adapter);
                }
                Err(error) => println!("[feed] {} restart failed: {error}", self.name),
            }
        }
        if self.watch.is_some_and(|watch| watch.stalled(now_us)) {
            if let Some(adapter) = self.adapter.take() {
                println!("[feed] {} silent: restarting", self.name);
                adapter.stop();
                self.retry_at_us = now_us;
                return None;
            }
        }
        match self.adapter.as_mut()?.poll() {
            Ok(event) => {
                if let (Some(watch), Some(_)) = (self.watch.as_mut(), &event) {
                    watch.heard(now_us);
                }
                event
            }
            Err(error) => {
                println!("[feed] {} stopped: {error}", self.name);
                if let Some(adapter) = self.adapter.take() {
                    adapter.stop();
                }
                self.retry_at_us = now_us + RESTART_AFTER_US;
                None
            }
        }
    }
    fn stop(&self) {
        if let Some(adapter) = &self.adapter {
            adapter.stop();
        }
    }
}

fn best_quote(snapshot: &MarketStateSnapshot) -> Option<BestQuote> {
    if snapshot.validity != BookValidity::Valid {
        return None;
    }
    let (bid, ask) = (snapshot.bids.first()?, snapshot.asks.first()?);
    (ask.price > bid.price).then_some(BestQuote {
        bid_price: bid.price,
        bid_quantity: bid.quantity,
        ask_price: ask.price,
        ask_quantity: ask.quantity,
    })
}

/// Both feeds and the canonical book.
pub struct Feeds {
    depth: Feed,
    trades: Feed,
    pub book: LocalOrderBook,
    continuous: bool,
    pub trade_events: u64,
}

impl Feeds {
    /// `stall_us`: silence of the depth feed after which it is restarted.
    pub fn start(now_us: UnixMicros, stall_us: u64) -> Result<Self, String> {
        let mut depth = Feed::start("depth", AdapterConfig::btcusdt)?;
        depth.watch = Some(StallWatch::new(stall_us, now_us));
        Ok(Self {
            depth,
            trades: Feed::start("trades", AdapterConfig::btcusdt_market)?,
            book: LocalOrderBook::new(SYMBOL, BookDepth::L50),
            continuous: false,
            trade_events: 0,
        })
    }
    /// Applies pending events and feeds the signals. Never waits.
    pub fn drain(&mut self, now_us: UnixMicros, board: &mut SignalBoard, bars: &mut MinuteBars) {
        for _ in 0..MAX_EVENTS_PER_TURN {
            match self.depth.poll(now_us) {
                Some(MarketEvent::DepthSnapshot(snapshot)) => {
                    let _ = self.book.apply_snapshot_event(&snapshot);
                    // A new snapshot is a new book history.
                    self.continuous = false;
                }
                Some(MarketEvent::Depth(delta)) => {
                    let _ = self.book.apply_delta(&delta);
                }
                Some(_) => continue,
                None => break,
            }
            match best_quote(&self.book.snapshot()) {
                Some(quote) => {
                    if !std::mem::replace(&mut self.continuous, true) {
                        board.reset();
                    }
                    board.on_quote(now_us, quote);
                }
                None => self.continuous = false,
            }
        }
        if self.depth.adapter.is_none() {
            self.continuous = false;
        }
        for _ in 0..MAX_EVENTS_PER_TURN {
            match self.trades.poll(now_us) {
                Some(MarketEvent::AggressorTrade(trade)) => {
                    let aggressor = match trade.side {
                        AggressorSide::Buy => Direction::Up,
                        AggressorSide::Sell => Direction::Down,
                    };
                    self.trade_events += 1;
                    board.on_trade(now_us, aggressor, trade.price, trade.quantity);
                    bars.push_trade(now_us, trade.price, trade.quantity);
                }
                Some(_) => {}
                None => break,
            }
        }
    }
    /// `depth events / reconnects / restarts` and the same for trades.
    pub fn status(&self) -> String {
        let of = |feed: &Feed| match &feed.adapter {
            Some(adapter) => {
                let status = adapter.status();
                format!(
                    "{} events {} reconnects {} restarts {}",
                    feed.name, status.received_events, status.reconnects, feed.restarts
                )
            }
            None => format!("{} down restarts {}", feed.name, feed.restarts),
        };
        format!("{}; {}", of(&self.depth), of(&self.trades))
    }
    pub fn stop(&self) {
        self.depth.stop();
        self.trades.stop();
    }
}
