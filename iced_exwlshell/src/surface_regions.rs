use std::any::Any;

use exwlshellev::{InputRectangle, RegionAction, blur::BlurRegion};
use iced_core::{
    Rectangle, Size, Vector,
    widget::{
        Id, Operation,
        operation::{Outcome, Scrollable},
    },
};

use crate::error::RegionActionCastError;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlurRegions(pub Vec<BlurRegion>);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct InputRegionActions(pub Vec<RegionAction>);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SurfaceRegionsCollector {
    pub blur: Vec<BlurRegion>,
    pub input: Vec<RegionAction>,
    current_viewport: ScrollViewport,
    announced_viewport: ScrollViewport,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum ScrollViewport {
    #[default]
    Unscrolled,
    Scrolled {
        visible: Rectangle,
        scroll_offset: Vector,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PixelEdges {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl PixelEdges {
    fn covering(rectangle: Rectangle) -> Self {
        Self {
            left: rectangle.x.floor() as i32,
            top: rectangle.y.floor() as i32,
            right: (rectangle.x + rectangle.width).ceil() as i32,
            bottom: (rectangle.y + rectangle.height).ceil() as i32,
        }
    }

    fn of_region(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        }
    }

    fn shifted_back(self, scroll_offset: Vector) -> Self {
        let horizontal = scroll_offset.x.round() as i32;
        let vertical = scroll_offset.y.round() as i32;
        Self {
            left: self.left - horizontal,
            top: self.top - vertical,
            right: self.right - horizontal,
            bottom: self.bottom - vertical,
        }
    }

    fn clipped_to(self, visible: Self) -> Option<Self> {
        let clipped = Self {
            left: self.left.max(visible.left),
            top: self.top.max(visible.top),
            right: self.right.min(visible.right),
            bottom: self.bottom.min(visible.bottom),
        };
        (clipped.left < clipped.right && clipped.top < clipped.bottom).then_some(clipped)
    }
}

impl ScrollViewport {
    fn entered(self, bounds: Rectangle, translation: Vector) -> Self {
        match self {
            Self::Unscrolled => Self::Scrolled {
                visible: bounds,
                scroll_offset: translation,
            },
            Self::Scrolled {
                visible,
                scroll_offset,
            } => {
                let shown_bounds = bounds - scroll_offset;
                Self::Scrolled {
                    visible: visible
                        .intersection(&shown_bounds)
                        .unwrap_or(Rectangle::new(shown_bounds.position(), Size::ZERO)),
                    scroll_offset: scroll_offset + translation,
                }
            }
        }
    }

    fn shown_edges(self, edges: PixelEdges) -> Option<PixelEdges> {
        match self {
            Self::Unscrolled => Some(edges),
            Self::Scrolled {
                visible,
                scroll_offset,
            } => edges
                .shifted_back(scroll_offset)
                .clipped_to(PixelEdges::covering(visible)),
        }
    }

    fn shown_blur_region(self, region: BlurRegion) -> Option<BlurRegion> {
        if region.width <= 0 || region.height <= 0 {
            return Some(region);
        }
        let edges = self.shown_edges(PixelEdges::of_region(
            region.x,
            region.y,
            region.width,
            region.height,
        ))?;
        Some(BlurRegion {
            x: edges.left,
            y: edges.top,
            width: edges.right - edges.left,
            height: edges.bottom - edges.top,
        })
    }

    fn shown_input_rectangle(self, rectangle: InputRectangle) -> Option<InputRectangle> {
        if rectangle.width <= 0 || rectangle.height <= 0 {
            return Some(rectangle);
        }
        let edges = self.shown_edges(PixelEdges::of_region(
            rectangle.x,
            rectangle.y,
            rectangle.width,
            rectangle.height,
        ))?;
        Some(InputRectangle {
            x: edges.left,
            y: edges.top,
            width: edges.right - edges.left,
            height: edges.bottom - edges.top,
        })
    }

    fn shown_region_action(self, action: RegionAction) -> Option<RegionAction> {
        match action {
            RegionAction::Add(rectangle) => {
                self.shown_input_rectangle(rectangle).map(RegionAction::Add)
            }
            RegionAction::Subtract(rectangle) => self
                .shown_input_rectangle(rectangle)
                .map(RegionAction::Subtract),
        }
    }
}

pub trait IntoRegionAction {
    fn to_add(self) -> Result<RegionAction, RegionActionCastError>;
    fn to_subtract(self) -> Result<RegionAction, RegionActionCastError>;
}

impl IntoRegionAction for Rectangle {
    fn to_add(self) -> Result<RegionAction, RegionActionCastError> {
        if self.width < 0. {
            return Err(RegionActionCastError::IllegelWidth);
        }
        if self.height < 0. {
            return Err(RegionActionCastError::IllegelHeight);
        }
        Ok(RegionAction::Add(InputRectangle {
            x: self.x as _,
            y: self.y as _,
            width: self.width.ceil() as _,
            height: self.height.ceil() as _,
        }))
    }
    fn to_subtract(self) -> Result<RegionAction, RegionActionCastError> {
        if self.width < 0. {
            return Err(RegionActionCastError::IllegelWidth);
        }
        if self.height < 0. {
            return Err(RegionActionCastError::IllegelHeight);
        }
        Ok(RegionAction::Subtract(InputRectangle {
            x: self.x as _,
            y: self.y as _,
            width: self.width.ceil() as _,
            height: self.height.ceil() as _,
        }))
    }
}

impl SurfaceRegionsCollector {
    fn within_announced_viewport(&mut self, operate: impl FnOnce(&mut Self)) {
        let outer_viewport = self.current_viewport;
        self.current_viewport = self.announced_viewport;
        operate(self);
        self.current_viewport = outer_viewport;
        self.announced_viewport = outer_viewport;
    }

    fn announce_viewport(&mut self, bounds: Rectangle, translation: Vector) {
        self.announced_viewport = self.current_viewport.entered(bounds, translation);
    }

    fn collect(&mut self, state: &mut dyn Any) {
        let viewport = self.current_viewport;
        if let Some(BlurRegions(regions)) = state.downcast_ref::<BlurRegions>() {
            self.blur.extend(
                regions
                    .iter()
                    .filter_map(|region| viewport.shown_blur_region(*region)),
            );
        }
        if let Some(InputRegionActions(actions)) = state.downcast_ref::<InputRegionActions>() {
            self.input.extend(
                actions
                    .iter()
                    .filter_map(|action| viewport.shown_region_action(*action)),
            );
        }
    }
}

impl Operation for SurfaceRegionsCollector {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        self.within_announced_viewport(|collector| operate(collector));
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        _content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.announce_viewport(bounds, translation);
    }

    fn custom(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Any) {
        self.collect(state);
    }
}

impl Operation<SurfaceRegionsCollector> for SurfaceRegionsCollector {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<SurfaceRegionsCollector>)) {
        self.within_announced_viewport(|collector| operate(collector));
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        _content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.announce_viewport(bounds, translation);
    }

    fn custom(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Any) {
        self.collect(state);
    }

    fn finish(&self) -> Outcome<SurfaceRegionsCollector> {
        Outcome::Some(self.clone())
    }
}

#[cfg(test)]
mod scroll_viewport_tests {
    use iced_core::widget::operation::scrollable::{AbsoluteOffset, RelativeOffset};

    use super::*;

    struct StillScrollable;

    impl Scrollable for StillScrollable {
        fn snap_to(&mut self, _offset: RelativeOffset<Option<f32>>) {}
        fn scroll_to(&mut self, _offset: AbsoluteOffset<Option<f32>>) {}
        fn scroll_by(
            &mut self,
            _offset: AbsoluteOffset,
            _bounds: Rectangle,
            _content_bounds: Rectangle,
        ) {
        }
    }

    fn blur_row(x: i32, width: i32) -> BlurRegion {
        BlurRegion {
            x,
            y: 5,
            width,
            height: 1,
        }
    }

    fn collected_inside_viewport(translation: Vector, rows: Vec<BlurRegion>) -> Vec<BlurRegion> {
        let mut collector = SurfaceRegionsCollector::default();
        let viewport = Rectangle::new(iced_core::Point::new(100.0, 0.0), Size::new(200.0, 24.0));
        let mut payload = BlurRegions(rows);
        Operation::<()>::scrollable(
            &mut collector,
            None,
            viewport,
            viewport,
            translation,
            &mut StillScrollable,
        );
        Operation::<()>::traverse(&mut collector, &mut |operation| {
            operation.custom(None, viewport, &mut payload)
        });
        collector.blur
    }

    #[test]
    fn rows_straddling_the_viewport_are_clipped_and_rows_outside_dropped() {
        assert_eq!(
            collected_inside_viewport(
                Vector::ZERO,
                vec![blur_row(80, 60), blur_row(320, 40), BlurRegion::default()]
            ),
            [blur_row(100, 40), BlurRegion::default()]
        );
    }

    #[test]
    fn rows_follow_the_scroll_translation_before_clipping() {
        assert_eq!(
            collected_inside_viewport(Vector::new(150.0, 0.0), vec![blur_row(320, 40)]),
            [blur_row(170, 40)]
        );
    }

    #[test]
    fn regions_after_the_scrollable_are_collected_unclipped() {
        let mut collector = SurfaceRegionsCollector::default();
        let viewport = Rectangle::new(iced_core::Point::new(100.0, 0.0), Size::new(200.0, 24.0));
        Operation::<()>::scrollable(
            &mut collector,
            None,
            viewport,
            viewport,
            Vector::ZERO,
            &mut StillScrollable,
        );
        Operation::<()>::traverse(&mut collector, &mut |_operation| {});
        Operation::<()>::custom(
            &mut collector,
            None,
            viewport,
            &mut BlurRegions(vec![blur_row(400, 10)]),
        );
        assert_eq!(collector.blur, [blur_row(400, 10)]);
    }

    #[test]
    fn input_rectangles_are_clipped_like_blur_rows() {
        let mut collector = SurfaceRegionsCollector::default();
        let viewport = Rectangle::new(iced_core::Point::new(100.0, 0.0), Size::new(200.0, 24.0));
        let straddling = InputRectangle {
            x: 280,
            y: 0,
            width: 40,
            height: 24,
        };
        Operation::<()>::scrollable(
            &mut collector,
            None,
            viewport,
            viewport,
            Vector::ZERO,
            &mut StillScrollable,
        );
        Operation::<()>::traverse(&mut collector, &mut |operation| {
            operation.custom(
                None,
                viewport,
                &mut InputRegionActions(vec![RegionAction::Add(straddling)]),
            );
        });
        assert_eq!(
            collector.input,
            [RegionAction::Add(InputRectangle {
                width: 20,
                ..straddling
            })]
        );
    }
}
