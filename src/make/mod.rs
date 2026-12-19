//! Making worlds: the authored world map (`atlas`), stampable structures
//! (`blueprint`), atlas to 1 m world (`worldgen`), and generated languages
//! and names (`lang`), and the Tokamak's file formats (`library`), with the
//! parts snapped together (`assembly`) and the sets of them a generator picks
//! from (`templates`).

pub mod assembly;
pub mod atlas;
pub mod blueprint;
pub mod hydro;
pub mod lang;
pub mod library;
pub mod templates;
pub mod worldgen;
