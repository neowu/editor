use std::time::Duration;

use crate::app::App;
use crate::element::Element;
use crate::element::IntoElement;
use crate::elements::div::InteractiveElement;
use crate::elements::div::Interactivity;
use crate::geometry::Bounds;
use crate::geometry::Pixels;
use crate::scene::SpriteAnimation;
use crate::scene::Transformation;
use crate::shared_string::SharedString;
use crate::style::StyleRefinement;
use crate::styled::Styled;
use crate::taffy::LayoutId;
use crate::window::GlobalElementId;
use crate::window::Hitbox;
use crate::window::Window;

/// An SVG element.
pub struct Svg {
    interactivity: Interactivity,
    transformation: Option<Transformation>,
    rotation_period: Option<Duration>,
    /// The SVG compiled into the binary, and the path that names it in the sprite cache.
    embedded: Option<(&'static str, &'static [u8])>,
}

/// Create a new SVG element.
pub fn svg() -> Svg {
    Svg { interactivity: Interactivity::default(), transformation: None, rotation_period: None, embedded: None }
}

impl Svg {
    /// Render an SVG compiled into the binary; `path` names it in the sprite cache.
    pub const fn embedded(mut self, path: &'static str, data: &'static [u8]) -> Self {
        self.embedded = Some((path, data));
        self
    }

    /// Transform the SVG element with the given transformation.
    /// Note that this won't effect the hitbox or layout of the element, only the rendering.
    pub const fn with_transformation(mut self, transformation: Transformation) -> Self {
        self.transformation = Some(transformation);
        self
    }

    /// Phase-locked to the shared animation clock; painted once and turned by the window in its existing scene, so
    /// no view re-renders to advance it.
    pub const fn with_rotation_period(mut self, period: Duration) -> Self {
        self.rotation_period = Some(period);
        self
    }
}

impl Element for Svg {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<crate::ElementId> {
        self.interactivity.element_id.clone()
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let layout_id = self
            .interactivity
            .request_layout(global_id, window, cx, |style, window, cx| window.request_layout(&style, None, cx));
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Hitbox> {
        self.interactivity.prepaint(global_id, bounds, bounds.size, window, cx, |_, _, hitbox, _, _| hitbox)
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        hitbox: &mut Option<Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) where
        Self: Sized,
    {
        self.interactivity.paint(global_id, bounds, hitbox.as_ref(), window, cx, |style, window, cx| {
            let (Some((path, bytes)), Some(color)) = (self.embedded, style.text.color) else {
                return;
            };
            let center = bounds.center();
            let scale_factor = window.scale_factor();
            let base = self.transformation.unwrap_or_default();
            let transformation = base.into_matrix(center, scale_factor);
            let animation = self
                .rotation_period
                .filter(|period| !period.is_zero())
                .map(|period| SpriteAnimation::new(base, period, center, scale_factor));

            if let Err(error) = window.paint_svg_sprite(
                bounds,
                SharedString::new_static(path),
                bytes,
                transformation,
                animation,
                color,
                cx,
            ) {
                log::error!("{error:#}");
            }
        });
    }
}

impl IntoElement for Svg {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Styled for Svg {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.interactivity.base_style
    }
}

impl InteractiveElement for Svg {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}
