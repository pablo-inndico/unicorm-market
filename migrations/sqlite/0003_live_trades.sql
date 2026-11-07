CREATE TABLE IF NOT EXISTS live_trades (
    live_trade_id TEXT PRIMARY KEY,
    decision_id TEXT NOT NULL,
    request_id TEXT NOT NULL,
    venue_order_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    direction TEXT NOT NULL,
    submitted_at_ms INTEGER NOT NULL,
    filled_at_ms INTEGER NOT NULL,
    average_fill_price REAL NOT NULL,
    quantity REAL NOT NULL,
    fee_quote REAL NOT NULL,
    status TEXT NOT NULL,
    FOREIGN KEY (decision_id) REFERENCES decisions(decision_id)
);

CREATE INDEX IF NOT EXISTS idx_live_trades_decision_fill
    ON live_trades(decision_id, filled_at_ms);

CREATE INDEX IF NOT EXISTS idx_live_trades_symbol_fill
    ON live_trades(symbol, filled_at_ms);
