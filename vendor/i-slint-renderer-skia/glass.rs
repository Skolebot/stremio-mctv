// SPDX-License-Identifier: GPL-3.0-only
// Added for Stremio TV; not part of Slint. See PATCHES.md.

//! Liquid Glass, as the "glass-lab" dock draws it: the same measured looks of
//! macOS 27 in the dark, the same bend, rim, hair and corners (its `gate.rs`),
//! here as a filter over what is already painted behind a rectangle.
//!
//! Slint has no backdrop effect, so glass is asked for with a gradient whose
//! angle is [`GLASS_ANGLE`]. Its first colour is laid over the glass by its
//! alpha (hover, say). The second's red is the kind of glass, see [`Look`].

use i_slint_core::Brush;
use skia_safe::{
    Canvas, Color, ImageFilter, RRect, RuntimeEffect, TileMode, canvas::SaveLayerRec,
    image_filters, runtime_effect::RuntimeShaderBuilder,
};

pub const GLASS_ANGLE: f32 = 1234.;

/// How a kind of glass looks. Brightness is as you see it, lengths are points.
struct Look {
    /// How much brightness comes through, what's added, how colourful it stays.
    tone: [f32; 3],
    /// How far out of focus what's behind is.
    frost: f32,
    /// How far in the bend starts, and how far in the outermost pixels look.
    bend: [f32; 2],
    /// Light above and below: along flat edges, round corners, its width, its glow.
    rim: [f32; 4],
    /// The dark hair right outside, at the sides and above and below.
    hair: [f32; 2],
    menu: bool,
}

const DOCK: Look = Look {
    tone: [0.697, 0.0757, 1.15],
    frost: 1.75,
    bend: [10.0, 28.0],
    rim: [0.153, 0.078, 1.2, 0.11],
    hair: [0.6, 0.0],
    menu: false,
};
const TILE: Look = Look {
    tone: [0.58, 0.09, 1.1],
    frost: 4.5,
    bend: [15.0, 72.0],
    rim: [0.38, 0.12, 1.31, 0.15],
    hair: [0.5, 0.0],
    menu: false,
};
const SEARCH: Look = Look { frost: 14.0, ..DOCK };
const MENU: Look = Look { frost: 8.8, hair: [0.5, 0.2], menu: true, ..DOCK };

const SHADER: &str = r#"
uniform shader behind;
uniform float4 box;     // middle, half of the size
uniform float4 form;    // corner radius, pixels to a point, is it a menu, is it a circle
uniform float3 tone;
uniform float2 bend;
uniform float2 hair;
uniform float4 rim;
uniform float4 cover;   // laid over the glass

// How far outside p is, and which way is out. Apple's corners start sooner
// than quarter circles and turn softly.
float3 outline(float2 off) {
    float2 reach = box.zw;
    float most = min(reach.x, reach.y);
    float e = max(min(form.x * 1.5287, most), 0.001);
    float2 q = abs(off) - reach + e;
    float2 way = float2(off.x >= 0.0 ? 1.0 : -1.0, off.y >= 0.0 ? 1.0 : -1.0);
    if (min(q.x, q.y) <= 0.0) {
        if (q.y > q.x) { return float3(q.y - e, 0.0, way.y); }
        return float3(q.x - e, way.x, 0.0);
    }
    if (form.x > 0.97 * most) {
        float far = length(q);
        return float3(far - e, q / far * way);
    }
    float n = -1.0 / log2(1.0 - 0.29156 * min(form.x / e, 1.0));
    float2 v = q / e;
    float far = pow(pow(v.x, n) + pow(v.y, n), 1.0 / n);
    float2 g = pow(v / far, float2(n - 1.0));
    float steep = length(g);
    return float3(e * (far - 1.0) / steep, g / steep * way);
}

float bright(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }
float3 look(float2 at) { return float3(behind.eval(at).rgb); }
float part(float x, float wide) { return x < wide ? x - x * x / (2.0 * wide) : 0.5 * wide; }

half4 main(float2 p) {
    float s = form.y;
    float2 off = p - box.xy;
    float3 shape = outline(off);
    float covered = clamp(0.5 - shape.x, 0.0, 1.0);
    float dark = (hair.x * abs(shape.y) + hair.y * abs(shape.z))
        * clamp(min(shape.x + 0.5, 0.5 * s) - max(shape.x - 0.5, 0.0), 0.0, 1.0);
    if (covered <= 0.0) { return half4(0.0, 0.0, 0.0, half(dark)); }

    float deep = max(-shape.x, 0.0) / s;
    float up = abs(shape.z);
    float3 c;
    if (form.z > 0.5) {
        // A menu: a near picture, bent at the edge, and light spilling in from
        // all round it. Brightness is held in, so white text can be read.
        float sheet = form.x < 0.5 ? 0.0 : 1.0; // a sidebar: no bend, no line
        float3 near = look(p - shape.yz * sheet * 28.0 * (1.0 - smoothstep(1.0, 5.5, deep)) * s);
        float3 far = float3(0.0);
        for (int i = 0; i < 8; i++) {
            float a = float(i) * 0.785398;
            far += look(clamp(p + 60.0 * s * float2(cos(a), sin(a)), box.xy - box.zw, box.xy + box.zw));
        }
        far /= 8.0;
        float held = 0.145 + 0.404 * (1.0 - exp(-bright(near) * 1.99));
        c = max(float3(held) + (near - bright(near)) * 0.66 + (far - bright(far)) * 0.42, float3(0.0));
        float line = max(clamp(0.5 * s + shape.x + 0.5, 0.0, 1.0), 0.4 * clamp(s + shape.x + 0.5, 0.0, 1.0));
        c = mix(c, float3(1.0), sheet * line * (0.23 + 0.04 * up * up));
        c = mix(c, cover.rgb, cover.a);
    } else {
        float edge = clamp(1.0 - deep / bend.x, 0.0, 1.0);
        // (Small things: never past the middle, or it would show upside down.)
        float far = min(bend.y * s, 0.8 * min(box.z, box.w));
        float3 seen = look(p - shape.yz * far * (1.0 - sqrt(max(1.0 - edge * edge, 0.0))));
        float b = bright(seen);
        c = float3(tone.x * b + tone.y) + (seen - b) * tone.z;
        c = mix(c, cover.rgb, cover.a);
        // (A circle has no flat edge: its light turns evenly.)
        float level = smoothstep(0.95, 0.998, up) * (1.0 - form.w);
        float half_px = 0.5 / s;
        float line = (part(deep + half_px, rim.z) - part(max(deep - half_px, 0.0), rim.z)) / (2.0 * half_px);
        float around = 1.0 - (1.0 - up) * (1.0 - up) * (1.0 - up);
        c += mix(rim.y * around * (1.0 + 1.4 * form.w), rim.x, level) * line + mix(0.27 * up, 1.0, level) * rim.w * exp(-deep / 2.0);
    }
    c += (fract(52.9829189 * fract(dot(p, float2(0.06711056, 0.00583715)))) - 0.5) / 255.0;
    c = clamp(c, 0.0, 1.0);
    return half4(half3(c * covered), half(covered + dark * (1.0 - covered)));
}
"#;

thread_local! {
    static EFFECT: Option<RuntimeEffect> = RuntimeEffect::make_for_shader(SHADER, None)
        .map_err(|error| eprintln!("the glass shader could not be made: {error}"))
        .ok();
}

/// Paints the glass if `brush` asks for it. Returns whether it did.
pub fn draw(canvas: &Canvas, shape: &RRect, brush: &Brush, scale: f32) -> bool {
    let Brush::LinearGradient(gradient) = brush else {
        return false;
    };
    if (gradient.angle() - GLASS_ANGLE).abs() > 0.01 {
        return false;
    }
    let mut stops = gradient.stops();
    let (Some(cover), Some(kind)) = (stops.next(), stops.next()) else {
        return false;
    };
    let cover = cover.color.to_argb_u8();
    let cover = [cover.red, cover.green, cover.blue, cover.alpha].map(|part| f32::from(part) / 255.);
    let look = match kind.color.to_argb_u8().red {
        2 => &TILE,
        3 => &SEARCH,
        4 => &MENU,
        _ => &DOCK,
    };

    canvas.save();
    if let Some(filter) = filter(shape, look, cover, scale) {
        // One pixel more all round, for the hair.
        let bounds = shape.rect().with_outset((1. + scale, 1. + scale));
        canvas.clip_rect(bounds, None, false);
        canvas.save_layer(&SaveLayerRec::default().bounds(&bounds).backdrop(&filter));
        canvas.restore();
    } else {
        // No such effect on this machine: a plain, readable surface.
        canvas.clip_rrect(*shape, None, true);
        canvas.draw_color(Color::from_argb(235, 44, 44, 46), None);
    }
    canvas.restore();
    true
}

fn filter(shape: &RRect, look: &Look, cover: [f32; 4], scale: f32) -> Option<ImageFilter> {
    let bounds = shape.rect();
    let half = (bounds.width() / 2., bounds.height() / 2.);
    let corner = shape.simple_radii().x.min(half.0).min(half.1);
    let blur = look.frost * scale;
    let blurred = image_filters::blur((blur, blur), TileMode::Mirror, None, None)?;
    EFFECT.with(|effect| {
        let mut shader = RuntimeShaderBuilder::new(effect.clone()?);
        let mut fits = true;
        let mut set = |name: &str, value: &[f32]| fits &= shader.set_uniform_float(name, value).is_ok();
        set("box", &[bounds.center_x(), bounds.center_y(), half.0, half.1]);
        let circle = (half.0 - half.1).abs() < scale && corner > 0.97 * half.0.min(half.1);
        set("form", &[corner, scale, f32::from(u8::from(look.menu)), f32::from(u8::from(circle))]);
        set("tone", &look.tone);
        set("bend", &look.bend);
        set("hair", &look.hair);
        set("rim", &look.rim);
        set("cover", &cover);
        if !fits {
            return None;
        }
        image_filters::runtime_shader(&shader, "behind", blurred)
    })
}
