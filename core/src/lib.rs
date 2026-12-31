//! Geometry and rasterization shared by the viewport and video exporter.
//! The application owns a ui_scenic::Document, with no parallel core document.
pub mod curve_render;
pub mod curves;
pub use craft_motion::Vec2;

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum StrokeCap { Butt, #[default] Round, Square }
