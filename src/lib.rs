pub trait Versioned: Into<Self::Latest> {
    const VERSION: usize;
    type Latest;
}

pub use versioned_serde_macros::versioned;

pub use serde::{Deserialize, Serialize};
