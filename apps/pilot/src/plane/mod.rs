//! An aircraft with wings: its airfoils, its weight and balance, what it needs to fly, and how it behaves.

pub mod balance;
pub mod doc;
pub mod foil;
pub mod lattice;
pub mod section;
pub mod solid;
pub mod study;

pub use doc::{Plane, changes};
pub use study::{Check, Foils, Grade, Study};
