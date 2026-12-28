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
    Canvas, Color, Data, ImageFilter, Paint, RRect, RuntimeEffect, TileMode, canvas::SaveLayerRec,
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
    lens: bool,
}

const DOCK: Look = Look {
    tone: [0.697, 0.0757, 1.15],
    frost: 1.75,
    bend: [10.0, 28.0],
    rim: [0.153, 0.078, 1.2, 0.11],
    hair: [0.6, 0.0],
    menu: false,
    lens: false,
};
const TILE: Look = Look {
    tone: [0.58, 0.09, 1.1],
    frost: 4.5,
    bend: [15.0, 72.0],
    rim: [0.38, 0.12, 1.31, 0.15],
    hair: [0.5, 0.0],
    menu: false,
    lens: false,
};
/// A picture under clear glass. Lengths are for one 200 across, and grow with it. What is laid over the
/// others says here where the light is: red to the right, green down, blue how strong.
const LENS: Look = Look {
    tone: [1.0, 0.0, 1.0],
    frost: 0.0,
    bend: [14.0, 11.0],
    rim: [0.0; 4],
    hair: [0.0, 0.0],
    menu: false,
    lens: true,
};
/// The knob of a slider, measured from Apple's own film of one: it's white at rest (that's what is laid over it),
/// and as it clears, what's behind comes into focus. Then there's nothing between you and the line, but at the
/// rim the line's colour runs out up and down, and all round it. Here `tone` is: how white, how dark at the top;
/// `bend`: how deep the rim is at the round ends and along the flat ones, in halves of the height.
static KNOB: Look = Look {
    tone: [0.12, 0.05, 0.0],
    frost: 5.0,
    bend: [0.52, 0.12],
    rim: [0.0; 4],
    hair: [0.0, 0.0],
    menu: false,
    lens: false,
};
const SEARCH: Look = Look { frost: 14.0, ..DOCK };
const MENU: Look = Look { frost: 8.8, hair: [0.5, 0.2], menu: true, ..DOCK };

const SHADER: &str = r#"
uniform shader behind;
uniform float4 box;     // middle, half of the size
uniform float4 form;    // corner radius, pixels to a point, is it a menu (2: a knob), is it a circle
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
    if (form.z > 1.5) {
        float2 at = off / box.zw;
        // Clear in the middle; the last points before the rim look in towards the middle, ever farther.
        // (Most where the line comes in, less where it goes out, hardly along the flat edges. All of it grows with the knob.)
        float small = min(box.z, box.w);
        float zone = small * mix(bend.y, bend.x, smoothstep(0.0, 0.75, abs(shape.y)) * (shape.y > 0.0 ? 0.5 : 1.0));
        float edge = clamp(1.0 - deep * s / zone, 0.0, 1.0);
        float turn = edge * edge;
        float2 from = p - shape.yz * small * 1.05 * turn;
        // (Red bends least and blue most, but only right at the rim.)
        float2 apart = shape.yz * 0.9 * s * turn;
        c = float3(look(from + apart).r, look(from).g, look(from - apart).b);
        // White over it, less at the top, where it's in its own shade.
        c += (1.0 - c) * tone.x * smoothstep(-1.0, 0.1, at.y);
        c *= 1.0 - tone.y * (1.0 - smoothstep(-1.0, -0.2, at.y));
        // The rim has the colour of the line in it: deep above, bright at the sides, white below.
        float3 dye = look(box.xy - float2(0.45 * box.z, 0.0));
        float3 sea = float3(dye.r, max(dye.g, 0.86 * dye.b), dye.b);
        float below = smoothstep(0.35, 0.95, shape.z);
        float above = smoothstep(0.5, 0.98, -shape.z);
        float3 hue = mix(mix(sea, dye * 0.86, above), float3(1.0), below);
        float half_px = 0.5 / s;
        float line = (part(deep + half_px, 1.5) - part(max(deep - half_px, 0.0), 1.5)) / (2.0 * half_px);
        c = mix(c, hue, clamp(line * 1.15, 0.0, 1.0) * mix(0.88, 1.0, below));
        c += hue * 0.16 * exp(-deep / 1.8) * (1.0 - above);
        c = mix(c, cover.rgb, cover.a);
    } else if (form.z > 0.5) {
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
pub fn draw(canvas: &Canvas, shape: &RRect, brush: &Brush, scale: f32, alpha: f32) -> bool {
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
    if kind.color.to_argb_u8().red == ROOM {
        let mut colors = [[0f32; 4]; 4];
        for (color, stop) in colors.iter_mut().zip(stops) {
            let argb = stop.color.to_argb_u8();
            *color = [argb.red, argb.green, argb.blue, argb.alpha].map(|part| f32::from(part) / 255.);
        }
        let when = cover.color.to_argb_u8();
        return room(canvas, shape, colors, [when.red, when.green, when.blue].map(f32::from), alpha);
    }
    if [MELT, BUBBLE, FIELD].contains(&kind.color.to_argb_u8().red) {
        let (first, second) = (cover.color.to_argb_u8(), kind.color.to_argb_u8());
        let part = |value: u8| f32::from(value) / 255.;
        let far = (f32::from(first.red) * 256. + f32::from(first.green)) / 65535.;
        match second.red {
            MELT => {
                let place = (far * 2. - 1.) * shape.rect().width();
                let say = [place, part(first.blue), f32::from(u8::from(second.green > 0)), part(second.blue)];
                over(canvas, shape, MELT_EFFECT.with(Clone::clone), say, 26. * scale, scale, alpha);
            }
            BUBBLE => over(canvas, shape, BUBBLE_EFFECT.with(Clone::clone), [part(first.red), 0., 0., 0.], 1., scale, alpha),
            _ => {
                let mut teams = [[0f32; 4]; 2];
                for (team, stop) in teams.iter_mut().zip(stops) {
                    let argb = stop.color.to_argb_u8();
                    *team = [argb.red, argb.green, argb.blue, 255].map(part);
                }
                field(canvas, shape, [far, part(first.blue) * 2. - 1., part(second.green), part(second.blue)], teams, scale, alpha);
            }
        }
        return true;
    }
    if kind.color.to_argb_u8().red == DROPS {
        let mut said = [[0f32; 3]; 3];
        for (said, stop) in said.iter_mut().zip([cover, kind].into_iter().chain(stops)) {
            let argb = stop.color.to_argb_u8();
            *said = [argb.red, argb.green, argb.blue].map(f32::from);
        }
        return drops(canvas, shape, said, scale, alpha);
    }
    if kind.color.to_argb_u8().red == SHADOW {
        let (colour, how) = (cover.color.to_argb_u8(), kind.color.to_argb_u8());
        let blur = (f32::from(how.green) + f32::from(how.blue) / 256.) / 255.;
        return shadow(canvas, shape, [colour.red, colour.green, colour.blue, colour.alpha].map(|part| f32::from(part) / 255.), blur, alpha);
    }
    let cover = cover.color.to_argb_u8();
    let cover = [cover.red, cover.green, cover.blue, cover.alpha].map(|part| f32::from(part) / 255.);
    let look = match kind.color.to_argb_u8().red {
        2 => &TILE,
        3 => &SEARCH,
        4 => &MENU,
        5 => &LENS,
        9 => &KNOB,
        _ => &DOCK,
    };

    // (Its bend is in the picture already, `profile_card.rs`: only the light is painted, and nothing behind is read.)
    if look.lens {
        return lens_light(canvas, shape, cover, alpha);
    }
    canvas.save();
    if let Some(filter) = filter(shape, look, cover, scale) {
        // One pixel more all round, for the hair.
        let bounds = shape.rect().with_outset((1. + scale, 1. + scale));
        canvas.clip_rect(bounds, None, false);
        let mut faded = Paint::default();
        faded.set_alpha_f(alpha);
        canvas.save_layer(&SaveLayerRec::default().bounds(&bounds).backdrop(&filter).paint(&faded));
        canvas.restore();
    } else {
        // No such effect on this machine: a plain, readable surface.
        canvas.clip_rrect(*shape, None, true);
        canvas.draw_color(Color::from_argb((235. * alpha) as u8, 44, 44, 46), None);
    }
    canvas.restore();
    true
}

fn filter(shape: &RRect, look: &Look, cover: [f32; 4], scale: f32) -> Option<ImageFilter> {
    let bounds = shape.rect();
    let half = (bounds.width() / 2., bounds.height() / 2.);
    let corner = shape.simple_radii().x.min(half.0).min(half.1);
    let knob = std::ptr::eq(look, &KNOB);
    let blur = look.frost * scale * if knob { cover[3] } else { 1. };
    // (In focus: what is there itself.)
    let blurred = if blur > 0.05 { Some(image_filters::blur((blur, blur), TileMode::Mirror, None, None)?) } else { None };
    EFFECT.with(|effect| {
        let mut shader = RuntimeShaderBuilder::new(effect.clone()?);
        let mut fits = true;
        let mut set = |name: &str, value: &[f32]| fits &= shader.set_uniform_float(name, value).is_ok();
        set("box", &[bounds.center_x(), bounds.center_y(), half.0, half.1]);
        let circle = (half.0 - half.1).abs() < scale && corner > 0.97 * half.0.min(half.1);
        set("form", &[corner, scale, if knob { 2. } else { f32::from(u8::from(look.menu)) }, f32::from(u8::from(circle))]);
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

/// The second colour's red for a room full of slow light: the third to the sixth colour flow into each other
/// over a dark ground. The first says when (red and green, once round in 65536) and where it is brightest (blue).
const ROOM: u8 = 6;

/// A picture that melts: near a line from top to bottom (what's on now, in the guide), or towards its lower end (a card).
/// There it goes soft, its rim looks far in, and it shines in its own colours, a little beyond its edge too.
/// The first colour says where the line is (red and green, from half the width before to half behind) and how much of it
/// there is (blue); the second's green is 1 for a card, its blue how much it's pointed at.
const MELT: u8 = 10;
/// The bubble of a switch while it's held or on its way: clear, and what it's over is larger in it and bent at its rim.
/// The first colour's red is how far it has come out of its bar.
const BUBBLE: u8 = 11;
/// Two teams' colours that press against each other. The first colour says when (red, green) and where they meet (blue),
/// the second how bright (green) and how wild (blue), the third and fourth are the teams'.
const FIELD: u8 = 12;

const OUTLINE: &str = r#"
uniform float4 box;     // middle, half of the size
uniform float4 form;    // corner radius, pixels to a point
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
"#;

const MELT_SHADER: &str = r#"
uniform shader behind;
uniform float4 say;     // where the line is (in pixels, from the middle), how much, is it a card, pointed at

float3 look(float2 at) { return float3(behind.eval(at).rgb); }
// Nothing from outside itself.
float2 inside(float2 at) { return clamp(at, box.xy - box.zw + 1.5, box.xy + box.zw - 1.5); }
float3 soft(float2 p, float wide) {
    if (wide < 0.3) { return look(inside(p)); }
    float3 c = look(inside(p)) * 1.4;
    for (int i = 0; i < 9; i++) {
        float t = float(i) * 2.39996;
        float far = wide * sqrt((float(i) + 0.6) / 9.0);
        c += look(inside(p + far * float2(cos(t), sin(t))));
    }
    return c / 10.4;
}
// Its own colour as light: what is around here, bright.
float3 shine(float2 p) {
    float3 c = float3(0.0);
    float2 at = float2(p.x, mix(p.y, box.y, say.z > 0.5 ? 0.25 : 1.0));
    for (int i = 0; i < 8; i++) {
        float t = float(i) * 2.39996 + 0.7;
        c += look(inside(at + float2(cos(t), sin(t)) * float2(26.0, 20.0) * form.y * sqrt((float(i) + 0.5) / 8.0)));
    }
    c /= 8.0;
    float most = max(max(c.r, c.g), max(c.b, 0.06));
    c = mix(float3(dot(c, float3(0.3333))), c, 1.35) / most;
    return clamp(c, 0.0, 1.0) * (0.55 + 0.45 * most);
}

half4 main(float2 p) {
    float s = form.y;
    float2 off = p - box.xy;
    float3 shape = outline(off);
    float d = shape.x / s;
    float a = clamp(0.5 - shape.x, 0.0, 1.0);
    bool card = say.z > 0.5;
    float near = abs(off.x - say.x) / s;
    float at = (off.y / box.w + 1.0) * 0.5;
    float g = say.y * (card ? smoothstep(0.42, 0.80, at) : 1.0 - smoothstep(12.0, 88.0, near));
    float3 c = float3(0.0);
    if (a > 0.0) {
        float deep = mix(5.0, 15.0, g);
        float e = clamp(1.0 + d / deep, 0.0, 1.0);
        float into = (1.0 - sqrt(max(1.0 - e * e, 0.0))) * mix(3.0, 28.0, g) * s;
        // (A wave of less than a point: poured, not cut.)
        float2 wave = float2(0.0, (sin(off.x / s * 0.125) * 0.9 + sin(off.x / s * 0.236 + 1.3) * 0.5) * g * s);
        float2 from = p + wave - shape.yz * into;
        c = soft(from, (card ? 5.5 : 4.0) * g * s);
        if (into > 0.4) {
            float2 apart = shape.yz * into * 0.06;
            c.r = mix(c.r, look(inside(from + apart)).r, 0.35);
            c.b = mix(c.b, look(inside(from - apart)).b, 0.35);
        }
        // Darker under the words.
        c *= card ? 1.0 - 0.36 * smoothstep(0.40, 0.74, at) * (1.0 - 0.30 * smoothstep(0.88, 1.0, at)) : 1.0 - 0.30 * say.y * (1.0 - smoothstep(30.0, 170.0, near));
        float rim = pow(clamp(1.0 + d / 20.0, 0.0, 1.0), 2.2);
        c += (1.0 - c) * shine(p) * g * ((card ? 0.05 : 0.10) + (card ? 0.42 : 0.62) * rim);
        float line = clamp(1.0 + d / 1.4, 0.0, 1.0);
        c += (1.0 - c) * line * (0.12 + 0.30 * g + 0.22 * say.w);
        c *= 1.0 + 0.06 * say.w;
    }
    float3 glow = float3(0.0);
    float dark = 0.0;
    if (a < 1.0) {
        float far = max(d, 0.0);
        dark = 0.34 * exp(-far / 7.0) * (1.0 - a);
        float much = card ? (0.16 + 0.34 * say.w) * (0.35 + 0.65 * smoothstep(0.1, 1.0, at)) * exp(-far / 9.0) : 0.50 * g * exp(-far / 6.5) + 0.20 * say.w * exp(-far / 8.0);
        glow = shine(p) * much * (1.0 - a);
    }
    float noise = (fract(52.9829189 * fract(dot(p, float2(0.06711056, 0.00583715)))) - 0.5) / 255.0;
    float3 all = clamp(c * a + glow + noise * a, 0.0, 1.0);
    return half4(half3(all), half(clamp(a + max(dark, dot(glow, float3(0.3333))), max(all.r, max(all.g, all.b)), 1.0)));
}
"#;

const BUBBLE_SHADER: &str = r#"
uniform shader behind;
uniform float4 say;     // how far out of its bar

half4 main(float2 p) {
    float s = form.y, l = say.x;
    float2 off = p - box.xy;
    float3 shape = outline(off);
    float a = clamp(0.5 - shape.x, 0.0, 1.0);
    if (a <= 0.0) { return half4(0.0); }
    float d = shape.x / s, small = box.w / s;
    float e = clamp(1.0 + d / (small * 0.72), 0.0, 1.0);
    float into = (1.0 - sqrt(max(1.0 - e * e, 0.0))) * small * 0.95 * l * s;
    float2 from = box.xy + off / (1.0 + 0.11 * l) - shape.yz * into * float2(1.0, 0.55);
    float2 apart = shape.yz * into * 0.03;
    float3 c = float3(behind.eval(from + apart).r, behind.eval(from).g, behind.eval(from - apart).b);
    float y = off.y / box.w;
    float white = 0.10 + 0.12 * smoothstep(0.1, 1.0, y) + 0.05 * smoothstep(0.4, 1.0, -y);
    float line = smoothstep(1.5, 0.2, abs(d + 0.7));
    white += line * (0.13 + 0.26 * max(-shape.z, 0.0) + 0.16 * max(shape.z, 0.0));
    c = mix(c, float3(1.0), clamp(white, 0.0, 1.0));
    return half4(half3(clamp(c, 0.0, 1.0) * a), half(a)) * half(clamp(l * 4.0, 0.0, 1.0));
}
"#;

const FIELD_SHADER: &str = r#"
uniform float4 say;     // when (once round), where they meet (from the middle, in halves), how bright, how wild
uniform float4 one;
uniform float4 two;

float ln(float d) { return smoothstep(1.7, 0.5, abs(d)); }
float pitch(float2 p, float2 h) {
    float m = ln(p.x) + ln(length(p) - h.y * 0.52);
    float2 q = float2(abs(p.x) - h.x, p.y);
    m += ln(max(abs(q.x + 58.0) - 58.0, abs(q.y) - h.y * 0.62));
    return min(m, 1.0);
}
half4 main(float2 pixel) {
    float s = form.y;
    float2 off = pixel - box.xy;
    float3 shape = outline(off);
    float d = shape.x / s;
    if (d > 60.0) { return half4(0.0); }
    float a = clamp(0.5 - shape.x, 0.0, 1.0);
    float2 v = off / s, h = box.zw / s;
    float t = say.x * 6.2831853, wild = 1.0 + 2.6 * say.w;
    // (Whole times round, so that nothing jumps when it begins anew.)
    float x = say.y * h.x + sin(v.y * 0.026 + t * 9.0) * 10.0 * wild + sin(v.y * 0.061 - t * 13.0) * 4.5 * wild + sin(v.y * 0.013 - t * 5.0) * 7.0;
    float u = v.x - x, g = exp(-u * u / 5200.0);
    float e = clamp(1.0 + d / 16.0, 0.0, 1.0);
    float into = (1.0 - sqrt(max(1.0 - e * e, 0.0))) * 22.0 * a;
    float2 q = v - shape.yz * into;
    q.x -= u * 0.30 * g;
    q.y += sin(v.x * 0.05 + t * 10.0) * 2.0 * g;
    float3 c = mix(one.rgb, two.rgb, smoothstep(-30.0, 30.0, u - shape.y * into * 0.6));
    float light = 0.80 + 0.14 * sin(q.x * 0.006 + q.y * 0.011 + t * 4.0) + 0.10 * sin(q.x * 0.013 - q.y * 0.017 - t * 5.0);
    c *= light * (1.0 - 0.24 * smoothstep(0.0, h.y, q.y));
    c += (1.0 - c) * pitch(q, h) * 0.17 * (1.0 - 0.55 * g);
    float3 lit = mix(one.rgb, two.rgb, smoothstep(-60.0, 60.0, u));
    lit /= max(max(lit.r, lit.g), max(lit.b, 0.1));
    c += (1.0 - c) * lit * g * (0.20 + 0.42 * e * e) * (1.0 + 1.4 * say.z);
    c += (1.0 - c) * (smoothstep(2.6, 0.3, abs(u)) * 0.30 + exp(-abs(u + 3.0) / 3.0) * 0.16);
    c += (1.0 - c) * clamp(1.0 + d / 1.4, 0.0, 1.0) * (0.20 - 0.22 * shape.z);
    c += say.z * 0.20 * (1.0 - c);
    float far = max(d, 0.0);
    float3 glow = mix(one.rgb, two.rgb, smoothstep(-90.0, 90.0, u)) * exp(-far / 11.0) * (0.34 + 0.55 * say.z) * (1.0 - a);
    float dark = 0.35 * exp(-far / 9.0) * (1.0 - a);
    float noise = (fract(52.9829189 * fract(dot(pixel, float2(0.06711056, 0.00583715)))) - 0.5) / 200.0;
    float3 all = clamp(c * a + glow + noise * a, 0.0, 1.0);
    return half4(half3(all), half(clamp(a + max(dark, dot(glow, float3(0.3333))), max(all.r, max(all.g, all.b)), 1.0)));
}
"#;

fn made(shader: &str) -> Option<RuntimeEffect> {
    // (The uniforms and the outline first; a child has to be named before what uses it, which is any place.)
    RuntimeEffect::make_for_shader(format!("{OUTLINE}{shader}"), None).map_err(|error| eprintln!("a glass shader could not be made: {error}")).ok()
}

thread_local! {
    static MELT_EFFECT: Option<RuntimeEffect> = made(MELT_SHADER);
    static BUBBLE_EFFECT: Option<RuntimeEffect> = made(BUBBLE_SHADER);
    static FIELD_EFFECT: Option<RuntimeEffect> = made(FIELD_SHADER);
}

/// One of the two that change what is behind them.
fn over(canvas: &Canvas, shape: &RRect, effect: Option<RuntimeEffect>, say: [f32; 4], around: f32, scale: f32, alpha: f32) {
    let bounds = shape.rect();
    let half = (bounds.width() / 2., bounds.height() / 2.);
    let filter = effect.and_then(|effect| {
        let mut shader = RuntimeShaderBuilder::new(effect);
        let mut fits = true;
        let mut set = |name: &str, value: &[f32]| fits &= shader.set_uniform_float(name, value).is_ok();
        set("box", &[bounds.center_x(), bounds.center_y(), half.0, half.1]);
        set("form", &[shape.simple_radii().x.min(half.0).min(half.1), scale, 0., 0.]);
        set("say", &say);
        if fits { image_filters::runtime_shader(&shader, "behind", None) } else { None }
    });
    // (Without it, what is behind stays as it is: a picture, or the switch's words.)
    let Some(filter) = filter else { return };
    let bounds = bounds.with_outset((around, around));
    canvas.save();
    canvas.clip_rect(bounds, None, false);
    let mut faded = Paint::default();
    faded.set_alpha_f(alpha);
    canvas.save_layer(&SaveLayerRec::default().bounds(&bounds).backdrop(&filter).paint(&faded));
    canvas.restore();
    canvas.restore();
}

fn field(canvas: &Canvas, shape: &RRect, say: [f32; 4], teams: [[f32; 4]; 2], scale: f32, alpha: f32) {
    let bounds = shape.rect();
    let half = (bounds.width() / 2., bounds.height() / 2.);
    let values = [
        [bounds.center_x(), bounds.center_y(), half.0, half.1],
        [shape.simple_radii().x.min(half.0).min(half.1), scale, 0., 0.],
        say,
        teams[0],
        teams[1],
    ];
    let bytes: Vec<u8> = values.iter().flatten().flat_map(|value| value.to_ne_bytes()).collect();
    FIELD_EFFECT.with(|effect| {
        let mut paint = Paint::default();
        paint.set_alpha_f(alpha);
        if let Some(shader) = effect.as_ref().and_then(|effect| effect.make_shader(Data::new_copy(&bytes), &[], None)) {
            paint.set_shader(shader);
            canvas.draw_rect(bounds.with_outset((36. * scale, 36. * scale)), &paint);
        } else {
            let [red, green, blue, _] = teams[0].map(|part| (part * 200.) as u8);
            paint.set_color(Color::from_argb((255. * alpha) as u8, red, green, blue));
            paint.set_anti_alias(true);
            canvas.draw_rrect(shape, &paint);
        }
    });
}

const ROOM_SHADER: &str = r#"
uniform float4 box;     // left, top, width, height
uniform float4 when;    // how far round, where the light is
uniform float4 a;
uniform float4 b;
uniform float4 c;
uniform float4 d;

float near(float2 p, float2 q, float r) { float2 v = p - q; return exp(-dot(v, v) / (r * r)); }

half4 main(float2 p) {
    float2 wide = float2(box.z / box.w, 1.0);
    float2 at = (p - box.xy) / box.zw;
    float2 q = at * wide;
    float t = when.x * 6.2831853;
    // Bent by slow waves, so that nothing in it is round.
    q += 0.13 * float2(sin(q.y * 2.6 + t * 2.0) + 0.5 * sin(q.y * 5.1 - t * 3.0 + q.x * 1.3), cos(q.x * 2.2 - t * 2.0) + 0.5 * cos(q.x * 4.3 + t + q.y));
    // Seven lights of four colours, each on a way of its own. The same colour is never beside itself.
    float3 sum = float3(0.0);
    float share = 0.0001;
    float all = 0.0;
    float w = near(q, wide * float2(0.20 + 0.10 * sin(t), 0.26 + 0.14 * cos(t * 2.0)), 0.52);
    all += w; w = pow(w, 1.5); share += w; sum += a.rgb * w;
    w = near(q, wide * float2(0.98, 0.50 + 0.20 * sin(t + 1.0)), 0.40);
    all += w; w = pow(w, 1.5); share += w; sum += a.rgb * w;
    w = near(q, wide * float2(0.80 + 0.08 * cos(t * 2.0), 0.22 + 0.12 * sin(t)), 0.46);
    all += w; w = pow(w, 1.5); share += w; sum += b.rgb * w;
    w = near(q, wide * float2(0.02, 0.55 + 0.20 * cos(t)), 0.36);
    all += w; w = pow(w, 1.5); share += w; sum += b.rgb * w;
    w = near(q, wide * float2(0.74 + 0.12 * sin(t * 2.0 + 1.0), 0.78 + 0.10 * cos(t)), 0.56);
    all += w; w = pow(w, 1.5); share += w; sum += c.rgb * w;
    w = near(q, wide * float2(0.50 + 0.16 * cos(t), 0.52 + 0.14 * sin(t * 2.0)), 0.42);
    all += w; w = pow(w, 1.5); share += w; sum += c.rgb * w;
    w = near(q, wide * float2(0.24 + 0.10 * cos(t + 2.0), 0.84 + 0.08 * sin(t * 2.0)), 0.46);
    all += w; w = pow(w, 1.5); share += w; sum += d.rgb * w;
    // A little brighter behind whoever is chosen, and darker towards the edges, so that white words can be read.
    float2 away = (at - float2(mix(0.5, when.y, 0.6), 0.50)) * wide;
    float light = 0.38 + 0.22 * exp(-dot(away, away) * 2.0);
    float2 rest = at - 0.5;
    light *= clamp(0.55 + all * 0.4, 0.5, 1.05) * (1.0 - 0.8 * dot(rest, rest));
    float3 seen = float3(0.050, 0.050, 0.056) + sum / share * light;
    // Noise finer than a step of brightness: without it there would be rings.
    seen += (fract(52.9829189 * fract(dot(p, float2(0.06711056, 0.00583715)))) - 0.5) / 160.0;
    return half4(half3(clamp(seen, 0.0, 1.0)), 1.0);
}
"#;

thread_local! {
    static ROOM_EFFECT: Option<RuntimeEffect> = RuntimeEffect::make_for_shader(ROOM_SHADER, None)
        .map_err(|error| eprintln!("the room's shader could not be made: {error}"))
        .ok();
}

/// Returns whether it could be painted.
fn room(canvas: &Canvas, shape: &RRect, colors: [[f32; 4]; 4], when: [f32; 3], alpha: f32) -> bool {
    let bounds = shape.rect();
    let mut values = vec![
        bounds.left,
        bounds.top,
        bounds.width(),
        bounds.height(),
        (when[0] * 256. + when[1]) / 65536.,
        when[2] / 255.,
        0.,
        0.,
    ];
    values.extend(colors.iter().flatten());
    let bytes: Vec<u8> = values.iter().flat_map(|value| value.to_ne_bytes()).collect();
    ROOM_EFFECT.with(|effect| {
        let Some(shader) = effect.as_ref().and_then(|effect| effect.make_shader(Data::new_copy(&bytes), &[], None)) else {
            return false;
        };
        let mut paint = Paint::default();
        paint.set_shader(shader);
        paint.set_alpha_f(alpha);
        canvas.draw_rect(bounds, &paint);
        true
    })
}

/// The second colour's red for the field a PIN is typed in: a capsule that runs down into the ten keys of a phone,
/// all of it one liquid. What the three colours say is written down in stremio_profiles.slint, at `PinField`.
const DROPS: u8 = 7;

const DROPS_SHADER: &str = r#"
uniform shader behind;
uniform float4 box;     // left, top, width, pixels to a point (it's 300 x 336 points)
uniform float4 a;       // how far open, a gulp, how wrong, pressed
uniform float4 b;       // where the pointer is, how much it's felt, -
uniform float4 c;       // -, -, -, the screen's scale
// The very glass the play button has (TILE).
uniform float3 tone;
uniform float2 bend;
uniform float4 rim;
float bright(float3 x) { return dot(x, float3(0.2126, 0.7152, 0.0722)); }
float part(float x, float wide) { return x < wide ? x - x * x / (2.0 * wide) : 0.5 * wide; }

float melt(float x, float y, float k) {
    float h = max(k - abs(x - y), 0.0) / k;
    return min(x, y) - h * h * k * 0.25;
}
float feels(float2 p) { float2 d = (p - b.xy) / 36.0; return b.z * exp(-dot(d, d)); }

// Which column and row a key is in. The last one is the 0, below the 8.
float2 cell(float i) { return i > 8.5 ? float2(1.0, 3.0) : float2(mod(i, 3.0), floor(i / 3.0)); }

// How far outside the liquid a place is, in points.
float liquid(float2 p) {
    float o = a.x;
    float2 q = abs(p - float2(150.0, 20.0)) - float2(64.0 + 5.0 * a.y, 0.0);
    float d = length(max(q, 0.0)) - (20.0 + 2.2 * a.y);
    // Thick while it runs down, and thin again once the keys have found their places.
    float held = clamp(o, 0.0, 1.0);
    float k = 3.0 + 130.0 * held * (1.0 - held);
    float apart = smoothstep(0.10, 0.96, o) * max(o, 1.0);
    for (int i = 0; i < 10; i++) {
        float2 at = cell(float(i)) - float2(1.0, 0.0);
        // (The middle runs ahead.)
        float fall = clamp(o * (1.0 + (0.16 - 0.14 * abs(at.x)) * (1.0 - held)), 0.0, 1.3);
        float2 place = float2(150.0 + at.x * 71.0 * apart, 20.0 + (72.0 + 69.0 * at.y) * fall);
        float size = 28.0 * clamp(0.32 + 0.68 * o, 0.0, 1.03) + feels(place) * (3.0 - 5.0 * a.w);
        d = melt(d, length(p - place) - size, k);
    }
    return d;
}

half4 main(float2 pixel) {
    float s = box.w;
    float2 p = (pixel - box.xy) / s;
    float d = liquid(p);
    float covered = clamp(0.5 - d * s, 0.0, 1.0);
    float2 way = float2(liquid(p + float2(0.6, 0.0)) - liquid(p - float2(0.6, 0.0)), liquid(p + float2(0.0, 0.6)) - liquid(p - float2(0.0, 0.6)));
    way /= max(length(way), 0.001);
    float dark = 0.5 * abs(way.x) * clamp(min(d * s + 0.5, 0.5 * c.w) - max(d * s - 0.5, 0.0), 0.0, 1.0);
    if (covered <= 0.0) { return half4(0.0, 0.0, 0.0, half(dark)); }
    float key = smoothstep(44.0, 56.0, p.y);
    float deep = max(-d, 0.0) * s / c.w;
    float up = abs(way.y);
    float edge = clamp(1.0 - deep / bend.x, 0.0, 1.0);
    float far = min(bend.y * c.w, 0.8 * mix(20.0, 28.0, key) * s);
    float3 seen = float3(behind.eval(pixel - way * far * (1.0 - sqrt(max(1.0 - edge * edge, 0.0)))).rgb);
    float light = bright(seen);
    float3 col = float3(tone.x * light + tone.y) + (seen - light) * tone.z;
    // As dark as the play button's, and as light as that is under the pointer.
    float near = key * feels(p);
    col = mix(col, float3(0.0), 0.05 * (1.0 - near));
    col = mix(col, float3(1.0), near * (0.15 + 0.12 * a.w) + 0.10 * a.y * (1.0 - key));
    col = mix(col, float3(1.0, 0.36, 0.33), 0.30 * a.z * (1.0 - key));
    float half_px = 0.5 / c.w;
    float line = (part(deep + half_px, rim.z) - part(max(deep - half_px, 0.0), rim.z)) / (2.0 * half_px);
    float around = 1.0 - (1.0 - up) * (1.0 - up) * (1.0 - up);
    col += rim.y * around * 2.4 * line + 0.27 * up * rim.w * exp(-deep / 2.0);
    col = clamp(col, 0.0, 1.0);
    return half4(half3(col * covered), half(covered + dark * (1.0 - covered)));
}
"#;

thread_local! {
    static DROPS_EFFECT: Option<RuntimeEffect> = RuntimeEffect::make_for_shader(DROPS_SHADER, None)
        .map_err(|error| eprintln!("the drops' shader could not be made: {error}"))
        .ok();
}

/// Returns whether it was painted.
fn drops(canvas: &Canvas, shape: &RRect, said: [[f32; 3]; 3], screen: f32, alpha: f32) -> bool {
    let bounds = *shape.rect();
    let scale = bounds.width() / 300.;
    let filter = DROPS_EFFECT.with(|effect| {
        let mut shader = RuntimeShaderBuilder::new(effect.clone()?);
        let part = |value: f32| value / 255.;
        let open = (said[0][0] * 256. + said[0][1]) / 65535. * 1.5 - 0.25;
        let mut fits = true;
        let mut set = |name: &str, value: &[f32]| fits &= shader.set_uniform_float(name, value).is_ok();
        set("box", &[bounds.left, bounds.top, bounds.width(), scale]);
        set("a", &[open, part(said[0][2]), part(said[1][1]), part(said[1][2])]);
        set("b", &[part(said[2][0]) * 300., part(said[2][1]) * 336., part(said[2][2]), 0.]);
        set("c", &[0., 0., 0., screen]);
        set("tone", &TILE.tone);
        set("bend", &TILE.bend);
        set("rim", &TILE.rim);
        let blur = TILE.frost * screen;
        let blurred = image_filters::blur((blur, blur), TileMode::Mirror, None, None)?;
        if fits { image_filters::runtime_shader(&shader, "behind", blurred) } else { None }
    });
    let mut faded = Paint::default();
    faded.set_alpha_f(alpha);
    if let Some(filter) = filter {
        let around = bounds.with_outset((14. * scale, 14. * scale));
        canvas.save();
        canvas.clip_rect(around, None, false);
        canvas.save_layer(&SaveLayerRec::default().bounds(&around).backdrop(&filter).paint(&faded));
        canvas.restore();
        canvas.restore();
    } else {
        // No such effect on this machine: the capsule at least.
        faded.set_color(Color::from_argb((60. * alpha) as u8, 255, 255, 255));
        faded.set_anti_alias(true);
        let middle = bounds.center_x();
        let place = skia_safe::Rect::from_ltrb(middle - 84. * scale, bounds.top, middle + 84. * scale, bounds.top + 40. * scale);
        canvas.draw_round_rect(place, 20. * scale, 20. * scale, &faded);
    }
    true
}

/// The light and the shade of [`LENS`], as something to lay over a picture.
const LENS_SHADER: &str = r#"
uniform float4 box;     // middle, half of the size
uniform float4 form;    // corner radius
uniform float4 cover;   // where the light is, how strong, how much of the picture is seen
uniform float4 bend;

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

half4 main(float2 p) {
    float s = min(box.z, box.w) / 100.0;
    float2 off = p - box.xy;
    float3 shape = outline(off);
    float covered = clamp(0.5 - shape.x, 0.0, 1.0);
    if (covered <= 0.0) { return half4(0.0); }
    float deep = max(-shape.x, 0.0) / s;
    float edge = clamp(1.0 - deep / bend.x, 0.0, 1.0);
    float2 light = cover.rg * 2.0 - 1.0;
    float faces = dot(shape.yz, light / max(length(light), 0.001));
    float lit = pow(max(faces, 0.0), 2.0) + 0.55 * pow(max(-faces, 0.0), 3.0);
    float line = smoothstep(0.0, 0.5, deep) * (1.0 - smoothstep(1.0, 2.6, deep));
    float dark = 0.08 * edge * edge * (1.0 - lit);
    float2 at = off / box.zw - light * 0.75;
    float white = 0.72 * ((0.07 + 0.42 * lit * cover.b) * line + 0.16 * lit * cover.b * exp(-deep / 5.0)) + 0.09 * cover.b * exp(-dot(at, at) * 1.6);
    white = clamp(white, 0.0, 1.0);
    return half4(half3(white), half(1.0 - (1.0 - dark) * cover.a * (1.0 - white))) * half(covered);
}
"#;

thread_local! {
    static LENS_EFFECT: Option<RuntimeEffect> = RuntimeEffect::make_for_shader(LENS_SHADER, None)
        .map_err(|error| eprintln!("the lens' light could not be made: {error}"))
        .ok();
}

/// Returns whether it was painted.
fn lens_light(canvas: &Canvas, shape: &RRect, cover: [f32; 4], alpha: f32) -> bool {
    let bounds = shape.rect();
    let values = [
        [bounds.center_x(), bounds.center_y(), bounds.width() / 2., bounds.height() / 2.],
        [shape.simple_radii().x, 0., 0., 0.],
        cover,
        [LENS.bend[0], LENS.bend[1], 0., 0.],
    ];
    let bytes: Vec<u8> = values.iter().flatten().flat_map(|value| value.to_ne_bytes()).collect();
    LENS_EFFECT.with(|effect| {
        if let Some(shader) = effect.as_ref().and_then(|effect| effect.make_shader(Data::new_copy(&bytes), &[], None)) {
            let mut paint = Paint::default();
            paint.set_shader(shader);
            paint.set_alpha_f(alpha);
            canvas.draw_rect(bounds, &paint);
        }
    });
    true
}

/// The second colour's red for a soft shadow, or a glow: the first colour, as Slint's own `drop-shadow` would be around
/// the same rectangle, but worked out point by point. (Slint paints each into a picture of its own first, anew whenever
/// its size changes: with six of them growing and shrinking that was most of the work of a frame.) The second colour's
/// green and blue say how wide it fades, in parts of the rectangle's width.
const SHADOW: u8 = 8;

const SHADOW_SHADER: &str = r#"
uniform float4 box;     // middle, half of the size
uniform float4 form;    // corner radius, how wide it fades (sigma)
uniform float4 tone;

float2 erf2(float2 x) {
    float2 s = sign(x), a = abs(x);
    float2 r = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    r *= r;
    return s - s / (r * r);
}
float across(float x, float y) {
    float d = min(box.w - form.x - abs(y), 0.0);
    float half_ = box.z - form.x + sqrt(max(0.0, form.x * form.x - d * d));
    float2 sum = 0.5 + 0.5 * erf2((x + float2(-half_, half_)) * (0.70710678 / form.y));
    return sum.y - sum.x;
}
half4 main(float2 p) {
    float2 off = p - box.xy;
    float from = clamp(-3.0 * form.y, off.y - box.w, off.y + box.w);
    float to = clamp(3.0 * form.y, off.y - box.w, off.y + box.w);
    float step_ = (to - from) / 8.0;
    float y = from + step_ * 0.5;
    float sum = 0.0;
    for (int i = 0; i < 8; i++) {
        sum += across(off.x, off.y - y) * exp(-(y * y) / (2.0 * form.y * form.y)) / (2.50662827 * form.y) * step_;
        y += step_;
    }
    float noise = (fract(52.9829189 * fract(dot(p, float2(0.06711056, 0.00583715)))) - 0.5) / 255.0;
    float a = clamp(sum * tone.a + noise * step(0.002, sum), 0.0, 1.0);
    return half4(half3(tone.rgb * a), half(a));
}
"#;

thread_local! {
    static SHADOW_EFFECT: Option<RuntimeEffect> = RuntimeEffect::make_for_shader(SHADOW_SHADER, None)
        .map_err(|error| eprintln!("the soft shadow could not be made: {error}"))
        .ok();
}

/// Returns whether it was painted.
fn shadow(canvas: &Canvas, shape: &RRect, tone: [f32; 4], blur: f32, alpha: f32) -> bool {
    let bounds = shape.rect();
    let blur = (blur * bounds.width()).max(0.5);
    let values = [
        [bounds.center_x(), bounds.center_y(), bounds.width() / 2., bounds.height() / 2.],
        [shape.simple_radii().x.min(bounds.width() / 2.), blur / 2., 0., 0.],
        tone,
    ];
    let bytes: Vec<u8> = values.iter().flatten().flat_map(|value| value.to_ne_bytes()).collect();
    SHADOW_EFFECT.with(|effect| {
        if let Some(shader) = effect.as_ref().and_then(|effect| effect.make_shader(Data::new_copy(&bytes), &[], None)) {
            let mut paint = Paint::default();
            paint.set_shader(shader);
            paint.set_alpha_f(alpha);
            canvas.draw_rect(bounds.with_outset((1.5 * blur, 1.5 * blur)), &paint);
        }
    });
    true
}
