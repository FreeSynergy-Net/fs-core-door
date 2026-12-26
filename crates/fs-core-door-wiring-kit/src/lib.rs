//! Test support of the door wiring: in-memory seat records and a fixed image measurement.
//!
//! NEVER a dependency of the door socket's tree: it would let a wiring mistake ship an allow-list from code. The wiring crate names
//! it only under `[dev-dependencies]`, and an architecture row of that crate checks it.

mod images;
mod records;
mod registry;
mod rights;

pub use images::FixedImage;
pub use records::InMemoryRecords;
pub use registry::TestRegistry;
pub use rights::InMemoryRights;
