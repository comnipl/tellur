//! Paint-bounds contract for every container, in both worlds.
//!
//! Each container comes in a vector and a raster variant with the same name
//! and the same semantics, so both must report the same paint bounds for the
//! same tree. A container that lays out children reports its layout box grown
//! by whatever its children paint outside it; otherwise the overflow is lost
//! when the tree is rasterized. `Rasterize` only checks that a vector's
//! `view_box` equals its own `paint_bounds`, so a container that silently
//! drops child overflow satisfies that check while losing ink — this file is
//! the check that catches it.
//!
//! Every container appears here exactly once: either as a container that keeps
//! child overflow, or, in `clipping_containers_pin_their_own_region`, as one
//! that deliberately cuts its child at a region and so reports only what
//! survives the cut. A new container that is not listed leaves the contract
//! unchecked on its side.
//!
//! Leaves and layout-transparent wrappers (`SizedBox`, `Positioned`,
//! `Transformed`, `Flexible`, the shapes) are covered by their own module
//! tests.

use tellur_core::clip::{Clip, ClipRegion};
use tellur_core::fragment::{raster as fragment_raster, Fragment};
use tellur_core::geometry::{Axis, Constraints, EdgeInsets, Rect, Vec2};
use tellur_core::layer::{Layer, VectorLayer};
use tellur_core::layout::{
    raster as layout_raster, CrossAlign, DecoratedBox, Flex, Frame, MainAlign, Padding, SizeMode,
    SizedBox, Stack,
};
use tellur_core::raster::{RasterComponent, RasterImage, RasterResidency, Resolution};
use tellur_core::render_context::RenderContext;
use tellur_core::vector::{Node, VectorComponent, VectorGraphic};

/// Layout size of the spilling child, and of the containers built around it.
const BOX: Vec2 = Vec2(100.0, 60.0);
/// How far the spilling child paints outside its layout box on every side.
const SPILL: f32 = 5.0;

/// `(0,0)..size` grown by [`SPILL`] on every side — what a child that paints
/// outside its layout box (an outset stroke, a drop shadow) reports.
fn spilled(size: Vec2) -> Rect {
    Rect {
        origin: Vec2(-SPILL, -SPILL),
        size: Vec2(size.0 + 2.0 * SPILL, size.1 + 2.0 * SPILL),
    }
}

/// A child whose paint bounds spill outside its layout box on every side.
#[derive(Clone, PartialEq, Eq, Hash)]
struct SpillingVector;

impl VectorComponent for SpillingVector {
    fn layout(&self, constraints: Constraints) -> Vec2 {
        constraints.constrain(BOX)
    }

    fn paint_bounds(&self, size: Vec2) -> Rect {
        spilled(size)
    }

    fn render(&self, size: Vec2) -> VectorGraphic {
        VectorGraphic {
            view_box: spilled(size),
            root: Node::empty(),
        }
    }
}

/// Raster mirror of [`SpillingVector`].
#[derive(Clone, PartialEq, Eq, Hash)]
struct SpillingRaster;

impl RasterComponent for SpillingRaster {
    fn layout(&self, constraints: Constraints) -> Vec2 {
        constraints.constrain(BOX)
    }

    fn paint_bounds(&self, size: Vec2) -> Rect {
        spilled(size)
    }

    fn render(
        &self,
        _size: Vec2,
        _target: Resolution,
        _residency: RasterResidency,
        _ctx: &mut dyn RenderContext,
    ) -> RasterImage {
        panic!("the paint-bounds contract never rasterizes")
    }
}

/// Asserts the vector container reports `expected` and keeps its view box in
/// step, as `Rasterize` requires.
fn check_vector(container: &dyn VectorComponent, size: Vec2, expected: Rect) {
    assert_eq!(
        container.paint_bounds(size),
        expected,
        "vector paint_bounds"
    );
    assert_eq!(
        container.render(size).view_box,
        expected,
        "vector view_box must match paint_bounds"
    );
}

/// Asserts the raster twin agrees with its vector counterpart.
fn check_raster(container: &dyn RasterComponent, size: Vec2, expected: Rect) {
    assert_eq!(
        container.paint_bounds(size),
        expected,
        "raster paint_bounds"
    );
}

#[test]
fn layer_keeps_child_overflow() {
    check_vector(
        &VectorLayer {
            size: BOX,
            children: vec![SpillingVector.boxed()],
        },
        BOX,
        spilled(BOX),
    );
    check_raster(
        &Layer {
            size: BOX,
            children: vec![SpillingRaster.boxed()],
        },
        BOX,
        spilled(BOX),
    );
}

#[test]
fn fragment_keeps_child_overflow() {
    // A fragment auto-fits its children, so its own box already *is* the spill.
    let fragment = Fragment {
        children: vec![SpillingVector.boxed()],
    };
    check_vector(
        &fragment,
        fragment.layout(Constraints::UNBOUNDED),
        spilled(BOX),
    );

    let raster = fragment_raster::Fragment {
        children: vec![SpillingRaster.boxed()],
    };
    check_raster(&raster, raster.layout(Constraints::UNBOUNDED), spilled(BOX));
}

#[test]
fn frame_keeps_child_overflow() {
    check_vector(
        &Frame {
            width: SizeMode::Fixed(BOX.0),
            height: SizeMode::Fixed(BOX.1),
            child: SpillingVector.boxed(),
        },
        BOX,
        spilled(BOX),
    );
    check_raster(
        &layout_raster::Frame {
            width: SizeMode::Fixed(BOX.0),
            height: SizeMode::Fixed(BOX.1),
            child: SpillingRaster.boxed(),
        },
        BOX,
        spilled(BOX),
    );
}

#[test]
fn flex_keeps_child_overflow() {
    // A lone child sits at the flex origin, so its spill pokes out on all sides.
    let flex = Flex {
        children: vec![SpillingVector.boxed()],
        axis: Axis::Horizontal,
        spacing: 0.0,
        main_align: MainAlign::Start,
        cross_align: CrossAlign::Start,
    };
    check_vector(&flex, flex.layout(Constraints::loose(BOX)), spilled(BOX));

    let raster = layout_raster::Flex {
        children: vec![SpillingRaster.boxed()],
        axis: Axis::Horizontal,
        spacing: 0.0,
        main_align: MainAlign::Start,
        cross_align: CrossAlign::Start,
    };
    check_raster(
        &raster,
        raster.layout(Constraints::loose(BOX)),
        spilled(BOX),
    );
}

#[test]
fn padding_keeps_child_overflow() {
    // Insets narrower than the spill leave it poking out, and the child's
    // bounds must be translated by the inset before the union.
    let insets = EdgeInsets::all(2.0);
    let size = Vec2(BOX.0 + 4.0, BOX.1 + 4.0);
    let expected = Rect {
        origin: Vec2(-3.0, -3.0),
        size: Vec2(BOX.0 + 10.0, BOX.1 + 10.0),
    };

    let padding = Padding {
        insets,
        child: SpillingVector.boxed(),
    };
    assert_eq!(padding.layout(Constraints::UNBOUNDED), size);
    check_vector(&padding, size, expected);
    check_raster(
        &layout_raster::Padding {
            insets,
            child: SpillingRaster.boxed(),
        },
        size,
        expected,
    );
}

#[test]
fn stack_keeps_overlay_overflow() {
    // Only `base` sizes the stack; an overlay's spill still counts.
    check_vector(
        &Stack {
            unders: Vec::new(),
            overs: vec![SpillingVector.boxed()],
            base: SizedBox { size: BOX }.boxed(),
        },
        BOX,
        spilled(BOX),
    );
    check_raster(
        &layout_raster::Stack {
            unders: Vec::new(),
            overs: vec![SpillingRaster.boxed()],
            base: layout_raster::SizedBox { size: BOX }.boxed(),
        },
        BOX,
        spilled(BOX),
    );
}

#[test]
fn clipping_containers_pin_their_own_region() {
    let own_box = Rect {
        origin: Vec2::ZERO,
        size: BOX,
    };

    // `DecoratedBox` cuts its child at its own box in both worlds, so an
    // undecorated one reports exactly that box. (A border is the box's own
    // paint and does widen the bounds — see the `decorated_box` unit tests.)
    check_vector(
        &DecoratedBox {
            child: SpillingVector.boxed(),
            background: None,
            border: None,
        },
        BOX,
        own_box,
    );
    check_raster(
        &layout_raster::DecoratedBox {
            child: SpillingRaster.boxed(),
            background: None,
        },
        BOX,
        own_box,
    );

    // `Clip` cuts geometrically: its bounds are the region ∩ the child's paint.
    check_vector(
        &Clip {
            region: ClipRegion::rect(own_box),
            child: SpillingVector.boxed(),
        },
        BOX,
        own_box,
    );
}
