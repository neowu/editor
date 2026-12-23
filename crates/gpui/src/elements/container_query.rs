use refineable::Refineable as _;

use crate::app::App;
use crate::element::AnyElement;
use crate::element::Element;
use crate::element::GlobalElementId;
use crate::element::IntoElement;
use crate::geometry::Bounds;
use crate::geometry::Pixels;
use crate::geometry::Size;
use crate::geometry::relative;
use crate::style::Style;
use crate::style::StyleRefinement;
use crate::styled::Styled;
use crate::taffy::AvailableSpace;
use crate::taffy::LayoutId;
use crate::window::ElementId;
use crate::window::Window;

/// Renders its contents in prepaint from its laid-out size, like a CSS container query; fills its parent by
/// default, and its contents can't affect its own size.
pub fn container_query<E: IntoElement>(
    render: impl 'static + FnOnce(Size<Pixels>, &mut Window, &mut App) -> E,
) -> ContainerQuery {
    let mut style = StyleRefinement::default();
    style.size.width = Some(relative(1.).into());
    style.size.height = Some(relative(1.).into());
    ContainerQuery { render: Some(Box::new(|size, window, cx| render(size, window, cx).into_any_element())), style }
}

/// See [`container_query`].
pub struct ContainerQuery {
    render: Option<Box<dyn FnOnce(Size<Pixels>, &mut Window, &mut App) -> AnyElement>>,
    style: StyleRefinement,
}

impl IntoElement for ContainerQuery {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for ContainerQuery {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(&style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let mut child = self.render.take()?(bounds.size, window, cx);
        child.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
        Some(child)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = prepaint {
            child.paint(window, cx);
        }
    }
}

impl Styled for ContainerQuery {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
