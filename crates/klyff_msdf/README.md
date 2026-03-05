# klyff_msdf
MSDF generator implemented in pure rust. Used in `klyff`, the MSDF text renderer for wgpu.

The original algorithm is made by Chlumsky. See their [Master's thesis](https://github.com/Chlumsky/msdfgen/files/3050967/thesis.pdf) and see the original C++ implementation: [msdfgen](https://github.com/Chlumsky/msdfgen).

### Features
- MSDF and MTSDF generation.
- Works even with glyph with intersecting shapes, thanks to the polygon clipping preprocess step.
- No transient allocation: All intermediate vecs are reused.

### Implemenation
The implementation mostly follows Chlumsky's algorithm as described in the [Master's thesis](https://github.com/Chlumsky/msdfgen/files/3050967/thesis.pdf), with the following deviations:
- Implements polygon clipping preprocess step.
- Edges are split into quadratic bezier segments before processing.
- Each segment is flat enough to be able to be treated as a line during polygon clipping step and closest segment search.
- Uses a Bounding Volume Hierarchy to speed up calculation.

### License
All code is licensed under [MIT license](./../../LICENSE).
