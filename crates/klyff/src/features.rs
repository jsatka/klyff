use crate::types::{Color, Glow, Gradient, Outline, Shadow, TextStyle};

bitflags::bitflags! {
    /// Text renderer feature flags.
    ///
    /// # Remarks
    /// This struct determines what features to enable during pipeline creation. Unneeded features
    /// are disabled at the shader level to avoid unnecessary rendering cost.
    ///
    /// All styles specified in [`super::TextStyle`] that are not enabled in the feature flags is
    /// ignored.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Features: u32 {
        const COLOR = 1 << 0;
        const GRADIENT = 1 << 1;
        const STROKE_OUT = 1 << 2;
        const STROKE_OUT_GRADIENT = 1 << 3;
        const STROKE_IN = 1 << 4;
        const STROKE_IN_GRADIENT = 1 << 5;
        const GLOW_OUT = 1 << 6;
        const GLOW_IN = 1 << 7;
        const SHADOW = 1 << 8;
    }
}

impl Features {
    /// Whether any gradient feature is enabled.
    pub fn gradient_enabled(&self) -> bool {
        self.intersects(
            Features::GRADIENT | Features::STROKE_IN_GRADIENT | Features::STROKE_OUT_GRADIENT,
        )
    }

    /// Whether the enabled features require a storage buffer.
    pub(crate) fn needs_storage(&self) -> bool {
        !self.is_empty()
    }

    /// Whether any outer-effect feature is enabled (stroke_out, glow_out, or shadow).
    pub fn has_outer_effects(&self) -> bool {
        self.intersects(Features::STROKE_OUT | Features::GLOW_OUT | Features::SHADOW)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TextStyleKey {
    pub(crate) color: Option<Color>,
    pub(crate) gradient: Option<Gradient>,
    pub(crate) stroke_out: Option<Outline>,
    pub(crate) stroke_in: Option<Outline>,
    pub(crate) glow_out: Option<Glow>,
    pub(crate) glow_in: Option<Glow>,
    pub(crate) shadow: Option<Shadow>,
}

pub(crate) fn to_style_key(
    style: &TextStyle,
    enb: Features,
    max_outer_radius: f32,
) -> TextStyleKey {
    fn feat<T>(feature: Features, if_contain: Features, then_val: T) -> Option<T> {
        feature.contains(if_contain).then_some(then_val)
    }
    let cap = |v: f32| v.clamp(-max_outer_radius, max_outer_radius);
    TextStyleKey {
        color: feat(enb, Features::COLOR, style.color),
        gradient: feat(enb, Features::GRADIENT, style.gradient),
        stroke_out: feat(
            enb,
            Features::STROKE_OUT,
            Outline {
                width: cap(style.stroke_out.width),
                gradient: feat(
                    enb,
                    Features::STROKE_OUT_GRADIENT,
                    style.stroke_out.gradient,
                )
                .unwrap_or_default(),
                ..style.stroke_out
            },
        ),
        stroke_in: feat(
            enb,
            Features::STROKE_IN,
            Outline {
                gradient: feat(enb, Features::STROKE_IN_GRADIENT, style.stroke_in.gradient)
                    .unwrap_or_default(),
                ..style.stroke_in
            },
        ),
        glow_out: feat(
            enb,
            Features::GLOW_OUT,
            Glow {
                size: cap(style.glow_out.size),
                ..style.glow_out
            },
        ),
        glow_in: feat(enb, Features::GLOW_IN, style.glow_in),
        shadow: feat(
            enb,
            Features::SHADOW,
            Shadow {
                size: cap(style.shadow.size),
                ..style.shadow
            },
        ),
    }
}

/// Write effect data to `write`, matching the WGSL `Effect` struct layout.
///
/// `max_outer_radius` caps outer-effect radii (stroke_out, glow_out, shadow) so
/// they never exceed what the atlas padding can encode.  Pass the value returned
/// by `em_size * region.padding_x / atlas.ppem()`.
pub(crate) fn write_style_to_buf(
    style: &TextStyle,
    feat: Features,
    write: &mut Vec<u8>,
    max_outer_radius: f32,
) {
    // Only fields corresponding to enabled `feat` flags are emitted. Each field is
    // written at its natural WGSL alignment (vec4f → 16, vec2f → 8, f32 → 4).
    // The struct is padded to a multiple of 16 bytes at the end so that an
    // `array<Effect>` in the storage buffer has the correct element stride.

    fn align_to(buf: &mut Vec<u8>, align: usize) {
        let rem = buf.len() % align;
        if rem != 0 {
            buf.extend(std::iter::repeat_n(0u8, align - rem));
        }
    }

    macro_rules! push_f32 {
        ($v:expr) => {{
            align_to(write, 4);
            write.extend($v.to_ne_bytes());
        }};
    }
    macro_rules! push_vec2 {
        ($v:expr) => {{
            align_to(write, 8);
            let v: glam::Vec2 = $v;
            write.extend(v.x.to_ne_bytes());
            write.extend(v.y.to_ne_bytes());
        }};
    }
    macro_rules! push_vec4 {
        ($v:expr) => {{
            align_to(write, 16);
            let v: glam::Vec4 = $v;
            write.extend(v.x.to_ne_bytes());
            write.extend(v.y.to_ne_bytes());
            write.extend(v.z.to_ne_bytes());
            write.extend(v.w.to_ne_bytes());
        }};
    }
    macro_rules! push_color {
        ($c:expr) => {
            push_vec4!(($c).0)
        };
    }

    if feat.intersects(Features::COLOR | Features::GRADIENT) {
        push_color!(style.color);
    }
    if feat.contains(Features::GRADIENT) {
        push_color!(style.gradient.second_color);
        push_vec2!(style.gradient.direction);
    }
    let cap = |v: f32| v.clamp(-max_outer_radius, max_outer_radius);

    if feat.intersects(Features::STROKE_OUT | Features::STROKE_OUT_GRADIENT) {
        push_color!(style.stroke_out.color);
        push_f32!(cap(style.stroke_out.width));
    }
    if feat.contains(Features::STROKE_OUT_GRADIENT) {
        push_color!(style.stroke_out.gradient.second_color);
        push_vec2!(style.stroke_out.gradient.direction);
    }
    if feat.intersects(Features::STROKE_IN | Features::STROKE_IN_GRADIENT) {
        push_color!(style.stroke_in.color);
        push_f32!(style.stroke_in.width);
    }
    if feat.contains(Features::STROKE_IN_GRADIENT) {
        push_color!(style.stroke_in.gradient.second_color);
        push_vec2!(style.stroke_in.gradient.direction);
    }
    if feat.contains(Features::GLOW_OUT) {
        push_color!(style.glow_out.color);
        push_f32!(cap(style.glow_out.size));
        push_f32!(style.glow_out.spread);
    }
    if feat.contains(Features::GLOW_IN) {
        push_color!(style.glow_in.color);
        push_f32!(style.glow_in.size);
        push_f32!(style.glow_in.spread);
    }
    if feat.contains(Features::SHADOW) {
        push_color!(style.shadow.color);
        push_vec2!(style.shadow.direction);
        push_f32!(cap(style.shadow.size));
        push_f32!(style.shadow.spread);
    }

    let align = std::mem::size_of::<glam::Vec4>();
    let rem = write.len() % align;
    if rem != 0 {
        write.extend(std::iter::repeat_n(0u8, align - rem));
    }
}
