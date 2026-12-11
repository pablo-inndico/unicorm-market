//! Directional pieces: each one freezes a measurement and votes through the
//! same rule. A piece never weighs itself against another.
mod engine;

pub use engine::{DirectionPiece, Frozen, Measured, PieceIdentity};
