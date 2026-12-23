use gpui::App;
use image_view::ImageView;

mod decode;
mod image_info;
mod image_item;
mod image_view;

pub use crate::image_info::ImageInfo;

pub fn init(cx: &mut App) {
    workspace::register_project_item::<ImageView>(cx);
    workspace::register_serializable_item::<ImageView>(cx);
}
