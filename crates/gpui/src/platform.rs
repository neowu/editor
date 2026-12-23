use std::fmt;
use std::fmt::Debug;
use std::hash::Hash;
use std::hash::Hasher;
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use exception::Exception;
use exception::exception;
use futures::channel::oneshot;
use raw_window_handle::HasDisplayHandle;
use raw_window_handle::HasWindowHandle;
use serde::Deserialize;
use serde::Serialize;

use crate::action::Action;
use crate::atlas::PlatformAtlas;
use crate::executor::BackgroundExecutor;
use crate::executor::ForegroundExecutor;
use crate::geometry::Bounds;
use crate::geometry::Pixels;
use crate::geometry::Point;
use crate::geometry::Size;
use crate::geometry::point;
use crate::geometry::px;
use crate::geometry::size;
use crate::interactive::PlatformInput;
use crate::keymap::Keymap;
use crate::keystroke::Capslock;
use crate::keystroke::Modifiers;
use crate::scene::Scene;
use crate::shared_string::SharedString;
use crate::text_system::PlatformTextSystem;
// lint: expect(module_cycle)
use crate::window::AnyWindowHandle;
// lint: expect(module_cycle)
use crate::window::PlatformInputHandler;

mod app_menu;

pub use app_menu::Menu;
pub use app_menu::MenuItem;
pub use app_menu::OsAction;
pub use app_menu::OsMenu;
pub use app_menu::SystemMenuType;

pub const DEFAULT_WINDOW_SIZE: Size<Pixels> = size(px(1536.), px(1095.));

/// Whether frames are presented (`NSWindow.occlusionState`), not shown/hidden state: fully covered,
/// minimized, on another Space or a sleeping display is `Hidden`; partly covered is `Visible`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowVisibility {
    /// At least part of the window is being presented; frames drawn for it
    /// will be shown.
    Visible,
    /// No part of the window is being presented. The platform will not
    /// request frames for it until it becomes visible again.
    Hidden,
}

/// Converts a refresh rate in hertz to the time between refreshes, rejecting
/// the zero, negative, and non-finite rates platforms use to mean "unknown".
pub fn refresh_interval_from_hz(hertz: f64) -> Option<Duration> {
    (hertz.is_finite() && hertz > 0.0).then(|| Duration::from_secs_f64(1.0 / hertz))
}

/// Whether the application participates in the system's foreground UI.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ActivationPolicy {
    /// Participate in foreground application UI, such as the Dock and menu bar on macOS.
    #[default]
    Regular,
    /// Run without foreground application UI while retaining the ability to open windows.
    Accessory,
}

pub trait Platform: 'static {
    fn background_executor(&self) -> BackgroundExecutor;
    fn foreground_executor(&self) -> ForegroundExecutor;
    fn text_system(&self) -> Arc<dyn PlatformTextSystem>;

    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>);
    fn quit(&self);
    fn activate(&self, ignoring_other_apps: bool);
    fn hide(&self);
    fn hide_other_apps(&self);
    fn unhide_other_apps(&self);

    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>>;
    /// The display the user is working on, where new windows open: on macOS
    /// the screen under the mouse cursor, else `NSScreen.mainScreen`.
    fn main_display(&self) -> Option<Rc<dyn PlatformDisplay>>;
    /// Calls may be spurious: GPUI rereads [`Self::displays`] to find what changed. Runs on the
    /// main thread outside any window update.
    fn on_displays_changed(&self, callback: Box<dyn FnMut()>);
    // lint: expect(module_cycle)
    fn active_window(&self) -> Option<AnyWindowHandle>;
    // lint: expect(module_cycle)
    fn window_stack(&self) -> Option<Vec<AnyWindowHandle>> {
        None
    }

    // lint: expect(module_cycle)
    fn open_window(&self, handle: AnyWindowHandle, options: WindowParams)
    -> Result<Box<dyn PlatformWindow>, Exception>;

    /// Returns the appearance of the application's windows.
    fn window_appearance(&self) -> WindowAppearance;

    fn open_url(&self, url: &str);
    fn on_open_urls(&self, callback: Box<dyn FnMut(Vec<String>)>);

    fn prompt_for_paths(
        &self,
        options: PathPromptOptions,
    ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>, Exception>>;
    fn prompt_for_new_path(
        &self,
        directory: &Path,
        suggested_name: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>, Exception>>;
    fn reveal_path(&self, path: &Path);
    fn open_with_system(&self, path: &Path);

    fn on_quit(&self, callback: Box<dyn FnMut() -> bool>);
    fn on_reopen(&self, callback: Box<dyn FnMut()>);
    /// Posts to the system's notification center, replacing the notification with the same `id`.
    /// Where the system refuses (no app bundle, or the user declined) it asks some other way.
    fn show_notification(&self, id: &str, title: &str, body: &str);
    fn dismiss_notification(&self, id: &str);
    /// Registers the callback invoked with a notification's id when the user clicks it.
    fn on_notification_clicked(&self, callback: Box<dyn FnMut(String)>);

    fn set_menus(&self, menus: Vec<Menu>, keymap: &Keymap);
    fn set_dock_menu(&self, menu: Vec<MenuItem>, keymap: &Keymap);
    fn on_app_menu_action(&self, callback: Box<dyn FnMut(&dyn Action)>);
    fn on_validate_app_menu_command(&self, callback: Box<dyn FnMut(&dyn Action) -> bool>);

    fn set_cursor_style(&self, style: CursorStyle);

    /// Hides the mouse cursor until the user moves the mouse over one of
    /// this application's windows.
    fn hide_cursor_until_mouse_moves(&self);

    /// Clears the hidden state set by [`Self::hide_cursor_until_mouse_moves`].
    fn mark_cursor_visible(&self);

    /// Returns whether the mouse cursor is currently visible.
    fn is_cursor_visible(&self) -> bool;

    fn should_auto_hide_scrollbars(&self) -> bool;

    fn read_from_clipboard(&self) -> Option<ClipboardItem>;
    fn write_to_clipboard(&self, item: ClipboardItem);

    fn read_from_find_pasteboard(&self) -> Option<ClipboardItem>;

    fn write_to_find_pasteboard(&self, item: ClipboardItem);
}

/// A handle to a platform's display, e.g. a monitor or laptop screen.
pub trait PlatformDisplay: Debug {
    /// Get the ID for this display.
    fn id(&self) -> DisplayId;

    /// Get the bounds for this display.
    fn bounds(&self) -> Bounds<Pixels>;

    /// Variable refresh rate displays report their maximum rate. May query the OS; GPUI caches it
    /// per display in [`Window::refresh_interval`](crate::Window::refresh_interval).
    fn refresh_interval(&self) -> Option<Duration>;

    /// The display bounds excluding taskbar/dock areas.
    fn visible_bounds(&self) -> Bounds<Pixels> {
        self.bounds()
    }

    /// Get the default bounds for this display to place a window.
    fn default_bounds(&self) -> Bounds<Pixels> {
        let bounds = self.bounds();
        let center = bounds.center();
        let clipped_window_size = DEFAULT_WINDOW_SIZE.min(&bounds.size);

        let offset = clipped_window_size / 2.0;
        let origin = point(center.x - offset.width, center.y - offset.height);
        Bounds::new(origin, clipped_window_size)
    }
}

/// An opaque identifier for a hardware display.
#[derive(PartialEq, Eq, Hash, Copy, Clone)]
pub struct DisplayId(u64);

impl DisplayId {
    /// Create a new `DisplayId` from a raw platform display identifier.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
}

impl From<u64> for DisplayId {
    fn from(id: u64) -> Self {
        Self(id)
    }
}

impl From<DisplayId> for u64 {
    fn from(id: DisplayId) -> Self {
        id.0
    }
}

impl Debug for DisplayId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DisplayId({})", self.0)
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Default)]
pub struct RequestFrameOptions {
    /// Whether a presentation is required.
    pub(crate) require_presentation: bool,
    /// Force refresh of all rendering states when true.
    pub(crate) force_render: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DispatchEventResult {
    pub propagate: bool,
    pub(crate) default_prevented: bool,
}

pub trait PlatformWindow: HasWindowHandle + HasDisplayHandle {
    fn bounds(&self) -> Bounds<Pixels>;
    fn window_bounds(&self) -> WindowBounds;
    fn content_size(&self) -> Size<Pixels>;
    fn resize(&mut self, size: Size<Pixels>);
    fn scale_factor(&self) -> f32;
    fn appearance(&self) -> WindowAppearance;
    fn display(&self) -> Option<Rc<dyn PlatformDisplay>>;
    fn mouse_position(&self) -> Point<Pixels>;
    fn modifiers(&self) -> Modifiers;
    fn capslock(&self) -> Capslock;
    // lint: expect(module_cycle)
    fn set_input_handler(&mut self, input_handler: PlatformInputHandler);
    // lint: expect(module_cycle)
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler>;
    fn prompt(
        &self,
        level: PromptLevel,
        msg: &str,
        detail: Option<&str>,
        answers: &[PromptButton],
    ) -> oneshot::Receiver<usize>;
    fn activate(&self);
    fn is_active(&self) -> bool;
    /// The current [`WindowVisibility`]. Read once when the window is created;
    /// afterwards changes arrive through [`Self::on_visibility_change`].
    fn visibility(&self) -> WindowVisibility;
    fn set_title(&mut self, title: &str);
    fn set_background_appearance(&self, background_appearance: WindowBackgroundAppearance);
    fn minimize(&self);
    fn zoom(&self);
    fn toggle_fullscreen(&self);
    fn is_fullscreen(&self) -> bool;
    fn frame_waker(&self) -> Option<Rc<dyn Fn()>> {
        None
    }
    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>);
    fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>);
    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>);
    /// Only transitions are reported; runs on the main thread outside any window update.
    fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>);
    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>);
    fn on_moved(&self, callback: Box<dyn FnMut()>);
    /// Calls may be spurious; runs on the main thread outside any window update.
    fn on_display_changed(&self, callback: Box<dyn FnMut()>);
    fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>);
    fn on_close(&self, callback: Box<dyn FnOnce()>);
    fn on_appearance_changed(&self, callback: Box<dyn FnMut()>);
    fn draw(&self, scene: &Scene);
    fn render_to_image(&self, _scene: &Scene) -> Result<image::RgbaImage, Exception> {
        Err(exception!("rendering a window to an image is not supported on this platform"))
    }
    fn schedule_frame(&self) {}
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas>;

    // macOS specific methods
    fn get_title(&self) -> String {
        String::new()
    }
    fn set_edited(&mut self, _edited: bool) {}
    fn set_document_path(&self, _path: Option<&Path>) {}

    fn show_character_palette(&self) {}
    fn titlebar_double_click(&self, _is_resizable: bool, _is_minimizable: bool) {}

    fn start_window_move(&self) {}
    fn update_ime_position(&self, _bounds: Bounds<Pixels>);
}

/// The variables that can be configured when creating a new window.
#[derive(Debug)]
pub struct WindowOptions {
    /// Window state and bounds in screen coordinates; `None` inherits the bounds.
    pub window_bounds: Option<WindowBounds>,

    /// The titlebar configuration of the window.
    pub titlebar: Option<TitlebarOptions>,

    /// Whether the window should be focused when created.
    pub focus: bool,

    /// Whether the window should be shown when created.
    pub show: bool,

    /// The kind of window to create.
    pub kind: WindowKind,

    /// `false` sets `NSWindow.isMovable`, which also disables Window-menu tiling items;
    /// programmatic moves still work.
    pub is_movable: bool,

    /// For windows that drag themselves via [`Window::start_window_move`]: stops AppKit dragging and
    /// delaying titlebar clicks for double-click detection (macOS 27); independent of `is_movable`.
    pub app_owns_titlebar_drag: bool,

    /// Minimum frame interval while inactive; `None` disables the throttling.
    pub inactive_frame_interval: Option<Duration>,

    /// Whether the window should be resizable by the user.
    pub is_resizable: bool,

    /// Whether the window should be minimized by the user.
    pub is_minimizable: bool,

    /// The display to create the window on, if this is None,
    /// the window will be created on the main display.
    pub display_id: Option<DisplayId>,

    /// The appearance of the window background.
    pub window_background: WindowBackgroundAppearance,

    /// Window minimum size.
    pub window_min_size: Option<Size<Pixels>>,
}

/// The variables that can be configured when creating a new window.
#[derive(Debug)]
pub struct WindowParams {
    pub bounds: Bounds<Pixels>,

    /// The titlebar configuration of the window.
    pub titlebar: Option<TitlebarOptions>,

    /// The kind of window to create.
    pub kind: WindowKind,

    /// Whether the window should be movable by the user.
    pub is_movable: bool,

    /// Whether the application owns dragging of the (custom) titlebar (macOS only).
    pub app_owns_titlebar_drag: bool,

    /// Whether the window should be resizable by the user.
    pub is_resizable: bool,

    /// Whether the window should be minimized by the user.
    pub is_minimizable: bool,

    pub focus: bool,

    pub show: bool,

    pub display_id: Option<DisplayId>,

    pub window_min_size: Option<Size<Pixels>>,
}

/// Represents the status of how a window should be opened.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum WindowBounds {
    /// Indicates that the window should open in a windowed state with the given bounds.
    Windowed(Bounds<Pixels>),
    /// Indicates that the window should open in a maximized state.
    /// The bounds provided here represent the restore size of the window.
    Maximized(Bounds<Pixels>),
    /// Indicates that the window should open in fullscreen mode.
    /// The bounds provided here represent the restore size of the window.
    Fullscreen(Bounds<Pixels>),
}

impl Default for WindowBounds {
    fn default() -> Self {
        WindowBounds::Windowed(Bounds::default())
    }
}

impl WindowBounds {
    /// Retrieve the inner bounds.
    pub(crate) const fn get_bounds(&self) -> Bounds<Pixels> {
        match self {
            WindowBounds::Windowed(bounds) | WindowBounds::Maximized(bounds) | WindowBounds::Fullscreen(bounds) => {
                *bounds
            }
        }
    }
}

impl Default for WindowOptions {
    fn default() -> Self {
        Self {
            window_bounds: None,
            titlebar: Some(TitlebarOptions {
                title: Option::default(),
                appears_transparent: Default::default(),
                traffic_light_position: Option::default(),
            }),
            focus: true,
            show: true,
            kind: WindowKind::Normal,
            is_movable: true,
            app_owns_titlebar_drag: false,
            inactive_frame_interval: Some(Duration::from_micros(33_333)),
            is_resizable: true,
            is_minimizable: true,
            display_id: None,
            window_background: WindowBackgroundAppearance::default(),
            window_min_size: None,
        }
    }
}

/// The options that can be configured for a window's titlebar.
#[derive(Debug, Default)]
pub struct TitlebarOptions {
    /// The initial title of the window.
    pub title: Option<SharedString>,

    /// Should the default system titlebar be hidden to allow for a custom-drawn titlebar?
    pub appears_transparent: bool,

    /// The position of the macOS traffic light buttons.
    pub traffic_light_position: Option<Point<Pixels>>,
}

/// The kind of window to create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowKind {
    /// A normal application window.
    Normal,

    /// A window that appears above all other windows, usually used for alerts or popups
    /// use sparingly!
    PopUp,

    /// A floating window that appears on top of its parent window.
    Floating,

    /// A window that appears on top of its parent window and blocks interaction with it
    /// until the modal window is closed.
    Dialog,
}

/// The window appearance, from named `NSAppearance` values.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum WindowAppearance {
    /// `aqua`.
    #[default]
    Light,

    /// `darkAqua`.
    Dark,
}

/// The appearance of the background of the window itself, when there is
/// no content or the content is transparent.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum WindowBackgroundAppearance {
    /// Lets the window manager skip drawing content behind; the color is system-defined, so themes
    /// should define a fully opaque background.
    #[default]
    Opaque,
    /// Plain alpha transparency.
    Transparent,
    /// Transparent with blurred contents behind; not always supported.
    Blurred,
}

/// The options that can be configured for a file dialog prompt.
#[derive(Clone, Debug)]
pub struct PathPromptOptions {
    /// Should the prompt allow files to be selected?
    pub files: bool,
    /// Should the prompt allow directories to be selected?
    pub directories: bool,
    /// Should the prompt allow multiple files to be selected?
    pub multiple: bool,
    /// The prompt to show to a user when selecting a path.
    pub prompt: Option<SharedString>,
}

/// What kind of prompt styling to show.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PromptLevel {
    /// A prompt that is shown when the user should be notified of something.
    Info,

    /// A prompt that is shown when the user needs to be warned of a potential problem.
    Warning,

    /// A prompt that is shown when a critical problem has occurred.
    Critical,
}

/// Prompt Button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptButton {
    /// Ok button.
    Ok(SharedString),
    /// Cancel button.
    Cancel(SharedString),
    /// Other button.
    Other(SharedString),
}

impl PromptButton {
    /// Returns true if this button is a cancel button.
    pub const fn is_cancel(&self) -> bool {
        matches!(self, PromptButton::Cancel(_))
    }

    /// Returns the label of the button.
    pub const fn label(&self) -> &SharedString {
        match self {
            PromptButton::Ok(label) | PromptButton::Cancel(label) | PromptButton::Other(label) => label,
        }
    }
}

impl From<&str> for PromptButton {
    fn from(value: &str) -> Self {
        match value.to_lowercase().as_str() {
            "ok" => PromptButton::Ok("OK".into()),
            "cancel" => PromptButton::Cancel("Cancel".into()),
            _ => PromptButton::Other(SharedString::from(value.to_owned())),
        }
    }
}

/// The style of the cursor (pointer).
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CursorStyle {
    /// The default cursor.
    #[default]
    Arrow,

    /// A text input cursor
    /// corresponds to the CSS cursor value `text`.
    IBeam,

    /// A crosshair cursor
    /// corresponds to the CSS cursor value `crosshair`.
    Crosshair,

    /// A closed hand cursor
    /// corresponds to the CSS cursor value `grabbing`.
    ClosedHand,

    /// An open hand cursor
    /// corresponds to the CSS cursor value `grab`.
    OpenHand,

    /// A pointing hand cursor
    /// corresponds to the CSS cursor value `pointer`.
    PointingHand,

    /// A resize left cursor
    /// corresponds to the CSS cursor value `w-resize`.
    ResizeLeft,

    /// A resize right cursor
    /// corresponds to the CSS cursor value `e-resize`.
    ResizeRight,

    /// A resize cursor to the left and right
    /// corresponds to the CSS cursor value `ew-resize`.
    ResizeLeftRight,

    /// A resize up cursor
    /// corresponds to the CSS cursor value `n-resize`.
    ResizeUp,

    /// A resize down cursor
    /// corresponds to the CSS cursor value `s-resize`.
    ResizeDown,

    /// A resize cursor directing up and down
    /// corresponds to the CSS cursor value `ns-resize`.
    ResizeUpDown,

    /// A resize cursor directing up-left and down-right
    /// corresponds to the CSS cursor value `nesw-resize`.
    ResizeUpLeftDownRight,

    /// A resize cursor directing up-right and down-left
    /// corresponds to the CSS cursor value `nwse-resize`.
    ResizeUpRightDownLeft,

    /// A cursor indicating that the item/column can be resized horizontally.
    /// corresponds to the CSS cursor value `col-resize`.
    ResizeColumn,

    /// A cursor indicating that the item/row can be resized vertically.
    /// corresponds to the CSS cursor value `row-resize`.
    ResizeRow,

    /// A text input cursor for vertical layout
    /// corresponds to the CSS cursor value `vertical-text`.
    IBeamCursorForVerticalLayout,

    /// A cursor indicating that the operation is not allowed
    /// corresponds to the CSS cursor value `not-allowed`.
    OperationNotAllowed,

    /// A cursor indicating that the operation will result in a link
    /// corresponds to the CSS cursor value `alias`.
    DragLink,

    /// A cursor indicating that the operation will result in a copy
    /// corresponds to the CSS cursor value `copy`.
    DragCopy,

    /// A cursor indicating that the operation will result in a context menu
    /// corresponds to the CSS cursor value `context-menu`.
    ContextualMenu,
}

/// A clipboard item that should be copied to the clipboard.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClipboardItem {
    /// The entries in this clipboard item.
    pub entries: Vec<ClipboardEntry>,
}

/// Either a ClipboardString or a ClipboardImage.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClipboardEntry {
    /// A string entry.
    String(ClipboardString),
    /// An image entry.
    Image(Image),
    /// A file entry.
    ExternalPaths(crate::ExternalPaths),
}

impl ClipboardItem {
    /// Create a new ClipboardItem::String with no associated metadata.
    pub fn new_string(text: String) -> Self {
        Self { entries: vec![ClipboardEntry::String(ClipboardString::new(text))] }
    }

    /// Create a new ClipboardItem::String with the given text and associated metadata.
    pub fn new_string_with_metadata(text: String, metadata: String) -> Self {
        Self { entries: vec![ClipboardEntry::String(ClipboardString { text, metadata: Some(metadata) })] }
    }

    /// Create a new ClipboardItem::String with the given text and associated metadata.
    pub fn new_string_with_json_metadata<T: Serialize>(text: String, metadata: T) -> Self {
        Self { entries: vec![ClipboardEntry::String(ClipboardString::new(text).with_json_metadata(metadata))] }
    }

    /// Concatenates together all the ClipboardString entries in the item.
    /// Returns None if there were no ClipboardString entries.
    pub fn text(&self) -> Option<String> {
        let mut answer = String::new();

        for entry in &self.entries {
            if let ClipboardEntry::String(ClipboardString { text, metadata: _ }) = entry {
                answer.push_str(text);
            }
        }

        if answer.is_empty() {
            for entry in &self.entries {
                if let ClipboardEntry::ExternalPaths(paths) = entry {
                    for path in &paths.0 {
                        util::write_str!(answer, "{}", path.display());
                    }
                }
            }
        }

        if answer.is_empty() { None } else { Some(answer) }
    }

    /// If this item is one ClipboardEntry::String, returns its metadata.
    pub fn metadata(&self) -> Option<&String> {
        match self.entries().first() {
            Some(ClipboardEntry::String(clipboard_string)) if self.entries.len() == 1 => {
                clipboard_string.metadata.as_ref()
            }
            _ => None,
        }
    }

    /// Get the item's entries.
    pub fn entries(&self) -> &[ClipboardEntry] {
        &self.entries
    }
}

impl From<ClipboardString> for ClipboardEntry {
    fn from(value: ClipboardString) -> Self {
        Self::String(value)
    }
}

impl From<String> for ClipboardEntry {
    fn from(value: String) -> Self {
        Self::from(ClipboardString::from(value))
    }
}

impl From<Image> for ClipboardEntry {
    fn from(value: Image) -> Self {
        Self::Image(value)
    }
}

impl From<ClipboardEntry> for ClipboardItem {
    fn from(value: ClipboardEntry) -> Self {
        Self { entries: vec![value] }
    }
}

impl From<String> for ClipboardItem {
    fn from(value: String) -> Self {
        Self::from(ClipboardEntry::from(value))
    }
}

impl From<Image> for ClipboardItem {
    fn from(value: Image) -> Self {
        Self::from(ClipboardEntry::from(value))
    }
}

/// One of the editor's supported image formats (e.g. PNG, JPEG) - used when dealing with images in the clipboard.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ImageFormat {
    // Sorted most to least likely to be pasted, as clipboard matching iterates in this order.
    /// .png.
    Png,
    /// .jpeg or .jpg.
    Jpeg,
    /// .webp.
    Webp,
    /// .gif.
    Gif,
    /// .svg.
    Svg,
}

impl ImageFormat {
    /// Every format, most to least likely to be pasted.
    pub const ALL: [Self; 5] = [Self::Png, Self::Jpeg, Self::Webp, Self::Gif, Self::Svg];

    /// Returns the file extension for this image format (without leading dot).
    pub const fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Webp => "webp",
            ImageFormat::Gif => "gif",
            ImageFormat::Svg => "svg",
        }
    }
}

/// An image, with a format and certain bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// The image format the bytes represent (e.g. PNG).
    pub format: ImageFormat,
    /// The raw image bytes.
    pub bytes: Vec<u8>,
    /// The unique ID for the image.
    pub id: u64,
}

impl Hash for Image {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.id);
    }
}

/// A clipboard item that should be copied to the clipboard.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClipboardString {
    /// The text content.
    pub text: String,
    /// Optional metadata associated with this clipboard string.
    pub metadata: Option<String>,
}

impl ClipboardString {
    /// Create a new clipboard string with the given text.
    const fn new(text: String) -> Self {
        Self { text, metadata: None }
    }

    /// Return a new clipboard item with the metadata replaced by the given metadata,
    /// after serializing it as JSON.
    fn with_json_metadata<T: Serialize>(mut self, metadata: T) -> Self {
        self.metadata = Some(serde_json::to_string(&metadata).expect("metadata serializes to json"));
        self
    }

    /// Get the text of the clipboard string.
    pub const fn text(&self) -> &String {
        &self.text
    }

    /// Get the metadata of the clipboard string, formatted as JSON.
    pub fn metadata_json<T>(&self) -> Option<T>
    where
        T: for<'a> Deserialize<'a>,
    {
        let m = self.metadata.as_ref()?;
        serde_json::from_str(m).ok()
    }

    /// Compute a hash of the given text for clipboard change detection.
    pub fn text_hash(text: &str) -> u64 {
        let mut hasher = rustc_hash::FxHasher::default();
        text.hash(&mut hasher);
        hasher.finish()
    }
}

impl From<String> for ClipboardString {
    fn from(value: String) -> Self {
        Self { text: value, metadata: None }
    }
}

#[cfg(test)]
mod tests {
    use crate::ClipboardString;

    #[test]
    fn clipboard_text_hash_is_deterministic() {
        assert_eq!(ClipboardString::text_hash("hello"), ClipboardString::text_hash("hello"));
        assert_ne!(ClipboardString::text_hash("hello"), ClipboardString::text_hash("hellO"));
    }
}
