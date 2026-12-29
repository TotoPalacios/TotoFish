pub mod installer;
pub mod uci;

pub use installer::{detect_stockfish, install_stockfish, verify_stockfish};
pub use uci::{split_engine_cmd, BatchJob, StockfishService};
