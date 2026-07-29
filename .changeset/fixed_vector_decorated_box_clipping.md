---
default: major
---

# Fixed vector `DecoratedBox` not clipping its child

The vector `DecoratedBox` only reported its own box as its paint bounds, which clips a child that paints outside it while the box is the rasterization root — but not once the box sits inside another vector container, because a vector parent keeps its children's nodes and drops their view boxes. It now cuts the child at its box geometrically, so it acts as a clip rectangle wherever it appears, matching the raster variant.

Its `border` is the box's own paint rather than the child's, so the outer half of the border's stroke width is now included in the paint bounds instead of being cut off.

Existing projects that decorate a box with an overflowing child or a border may produce different video pixels after upgrading, so regenerate and review reference renders or snapshots.
