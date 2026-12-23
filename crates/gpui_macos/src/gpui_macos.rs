//! macOS platform for GPUI: screens have y going up with the origin at the main display's bottom
//! left. Scenes render with Metal; text is shaped and rasterized with Core Text.

mod carbon;
mod dispatcher;
mod display;
mod display_link;
mod events;
mod font;
mod metal_atlas;
mod metal_renderer;
mod notification;
mod ns;
mod open_type;
mod pasteboard;
mod platform;
mod text_system;
mod window;
mod window_appearance;

pub use platform::MacPlatform;
pub use text_system::AppleTextSystem;
