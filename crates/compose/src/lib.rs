//! The drawing side of the shell. Containers live in the system compositor, which animates
//! them on its own; what is inside them is painted with Direct2D only when it changes.
pub mod effect;
pub mod gfx;
pub mod glass;
pub mod haze;
pub mod liquid;
pub mod painter;
pub mod parts;
pub mod play;
pub mod prism;
pub mod reading;
pub mod thumbs;

pub use gfx::{Gfx, Layer};
pub use glass::{Backdrop, Glass, GlassFinish, GlassLook, GlassRecipe, GlassStyle, LiquidSource, Shape};
pub use liquid::SharpImage;
pub use painter::{Align, Bitmap, Painter, TextStyle};
pub use thumbs::Thumbs;
