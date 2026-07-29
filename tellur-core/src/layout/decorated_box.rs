//! [`DecoratedBox`]: background / border decoration behind a child.

use crate::clip::rect_path_commands;
use crate::geometry::{Constraints, Rect, Transform, Vec2};
use crate::layer::union_rect;
use crate::vector::{
    ClipGroup, Fill, Group, Node, Paint, Path, Stroke, VectorComponent, VectorGraphic,
};
use crate::Keyable;

/// Paints a background fill and/or stroke behind a child, sized to the
/// child's layout size. Combine with [`Padding`](super::Padding) for the
/// typical CSS-style "padded box with a background".
///
/// The decoration defines a box, and the box doubles as a **clip rectangle**:
/// anything the child paints outside it is cut away. The box's own border is
/// stroked on the outline, so half the border width falls outside the box and
/// is reported in [`paint_bounds`](VectorComponent::paint_bounds) — the clip
/// applies to the child, not to the decoration.
#[crate::component(vector)]
#[derive(Clone, Keyable)]
pub struct DecoratedBox {
    #[builder(into)]
    pub child: Box<dyn VectorComponent>,
    #[builder(into)]
    pub background: Option<Paint>,
    #[builder(into)]
    pub border: Option<Stroke>,
}

impl DecoratedBox {
    fn own_box(size: Vec2) -> Rect {
        Rect {
            origin: Vec2::ZERO,
            size,
        }
    }

    /// `true` iff the child paints outside the box and therefore has to be
    /// cut. Skipping the clip when nothing overflows keeps the emitted node
    /// tree — and the rasterized pixels — exactly as they were.
    fn child_overflows(&self, size: Vec2) -> bool {
        let own = Self::own_box(size);
        union_rect(own, self.child.paint_bounds(size)) != own
    }
}

impl VectorComponent for DecoratedBox {
    fn layout(&self, constraints: Constraints) -> Vec2 {
        self.child.layout(constraints)
    }

    fn paint_bounds(&self, size: Vec2) -> Rect {
        // The child is clipped to the box, so its overflow never widens these
        // bounds — that is what makes a `DecoratedBox` a clip rectangle. The
        // border is a different matter: it strokes the box outline, so half
        // its width paints outside the box and belongs in the bounds.
        let own = Self::own_box(size);
        match &self.border {
            Some(border) if border.is_visible() => {
                let outset = border.conservative_outset();
                Rect {
                    origin: Vec2(-outset, -outset),
                    size: Vec2(size.0 + 2.0 * outset, size.1 + 2.0 * outset),
                }
            }
            _ => own,
        }
    }

    fn render(&self, size: Vec2) -> VectorGraphic {
        let inner = self.child.render(size);
        let mut children: Vec<Node> = Vec::new();
        if self.background.is_some() || self.border.is_some() {
            children.push(Node::Path(Path {
                commands: rect_path_commands(Self::own_box(size)),
                fill: self.background.clone().map(|paint| Fill { paint }),
                stroke: self.border.clone(),
                transform: Transform::IDENTITY,
            }));
        }
        // Cut the child at the box. The raster variant gets this for free by
        // compositing the child into a box-sized buffer; the vector variant
        // has to say it, because a vector parent keeps its children's nodes
        // and drops their view boxes, so pinning `paint_bounds` alone would
        // only clip while this box is the rasterization root.
        children.push(if self.child_overflows(size) {
            Node::ClipGroup(ClipGroup {
                commands: rect_path_commands(Self::own_box(size)),
                transform: Transform::IDENTITY,
                child: Box::new(inner.root),
            })
        } else {
            inner.root
        });
        VectorGraphic {
            view_box: self.paint_bounds(size),
            root: Node::Group(Group {
                transform: Transform::IDENTITY,
                opacity: 1.0,
                children,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;
    use crate::layer::VectorLayer;
    use crate::placement::VectorPlacement;
    use crate::shapes::Rectangle;

    const BOX: Vec2 = Vec2(10.0, 10.0);

    /// A `BOX`-sized child that paints a 2×2 chip at `at`.
    fn child_with_chip_at(at: Vec2) -> VectorLayer {
        VectorLayer {
            size: BOX,
            children: vec![Rectangle {
                size: Vec2(2.0, 2.0),
                fill: Option::<Fill>::from(Color::rgb_u8(255, 0, 0)),
                stroke: None,
            }
            .place_at(at)
            .boxed()],
        }
    }

    fn decorated(child: VectorLayer, border: Option<Stroke>) -> DecoratedBox {
        DecoratedBox {
            child: child.boxed(),
            background: Option::<Paint>::from(Color::rgb_u8(0, 0, 255)),
            border,
        }
    }

    /// The node the box wraps its child in, i.e. the last root child.
    fn child_node(graphic: &VectorGraphic) -> Node {
        let Node::Group(root) = &graphic.root else {
            panic!("a decorated box renders a root group");
        };
        root.children
            .last()
            .expect("the child is always kept")
            .clone()
    }

    #[test]
    fn child_overflow_is_cut_at_the_box() {
        let boxed = decorated(child_with_chip_at(Vec2(9.0, 9.0)), None);
        let own = Rect {
            origin: Vec2::ZERO,
            size: BOX,
        };

        // The child spills to (11, 11), yet the box stays its own size — the
        // spill is cut rather than carried into the bounds.
        assert_eq!(boxed.child.paint_bounds(BOX).size, Vec2(11.0, 11.0));
        assert_eq!(boxed.paint_bounds(BOX), own);

        let graphic = boxed.render(BOX);
        assert_eq!(graphic.view_box, own);
        assert!(
            matches!(child_node(&graphic), Node::ClipGroup(_)),
            "an overflowing child must be wrapped in a clip"
        );
    }

    #[test]
    fn a_child_within_the_box_is_not_wrapped_in_a_clip() {
        let child = child_with_chip_at(Vec2::ZERO);
        let boxed = decorated(child.clone(), None);

        assert_eq!(child.paint_bounds(BOX).size, BOX);
        assert_eq!(child_node(&boxed.render(BOX)), child.render(BOX).root);
    }

    #[test]
    fn border_outset_widens_the_paint_bounds() {
        // The border strokes the box outline, so half its width paints
        // outside the box and belongs in the bounds.
        let boxed = decorated(
            child_with_chip_at(Vec2::ZERO),
            Some(Stroke::new(Color::rgb_u8(0, 0, 0), 4.0)),
        );
        let expected = Rect {
            origin: Vec2(-2.0, -2.0),
            size: Vec2(14.0, 14.0),
        };

        assert_eq!(boxed.paint_bounds(BOX), expected);
        assert_eq!(boxed.render(BOX).view_box, expected);
    }

    #[test]
    fn an_invisible_border_leaves_the_bounds_pinned() {
        let hairline = Stroke::new(Color::rgba_u8(0, 0, 0, 0), 4.0);
        let boxed = decorated(child_with_chip_at(Vec2::ZERO), Some(hairline));

        assert_eq!(
            boxed.paint_bounds(BOX),
            Rect {
                origin: Vec2::ZERO,
                size: BOX,
            }
        );
    }
}

pub(super) mod raster {
    use crate::color::Color;
    use crate::geometry::{Constraints, Rect, Vec2};
    use crate::layer::composite_children;
    use crate::raster::{Background, RasterComponent, RasterImage, RasterResidency, Resolution};
    use crate::render_context::RenderContext;
    use crate::Keyable;

    /// Raster decoration. Only solid-color backgrounds are supported for
    /// now; stroking on raster is left to the vector path. For richer
    /// decoration, decorate on the vector side and rasterize after.
    #[crate::component(raster)]
    #[derive(Clone, Keyable)]
    pub struct DecoratedBox {
        #[builder(into)]
        pub child: Box<dyn RasterComponent>,
        #[builder(into)]
        pub background: Option<Color>,
    }

    impl RasterComponent for DecoratedBox {
        fn layout(&self, constraints: Constraints) -> Vec2 {
            self.child.layout(constraints)
        }

        // paint_bounds intentionally falls back to the default
        // `Rect { origin: 0, size }`, so a `DecoratedBox` acts as a
        // clip rectangle for children whose paint bounds spill outward
        // (e.g. drop shadows on outer children).

        fn render(
            &self,
            size: Vec2,
            target: Resolution,
            residency: RasterResidency,
            ctx: &mut dyn RenderContext,
        ) -> RasterImage {
            let paint_rect = Rect {
                origin: Vec2::ZERO,
                size,
            };
            match self.background {
                Some(color) => {
                    let bg = Background::new(color);
                    let placed: Vec<(Vec2, Vec2, &dyn RasterComponent)> = vec![
                        (Vec2::ZERO, size, &bg as &dyn RasterComponent),
                        (Vec2::ZERO, size, self.child.as_ref()),
                    ];
                    composite_children(paint_rect, target, &placed, residency, ctx)
                }
                None => composite_children(
                    paint_rect,
                    target,
                    &[(Vec2::ZERO, size, self.child.as_ref())],
                    residency,
                    ctx,
                ),
            }
        }
    }
}
