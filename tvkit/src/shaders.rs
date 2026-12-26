//! Everything the graphics chip does. One corner per point of the screen, 1920 × 1080 points.

pub const CORNER: &str = r#"#version 300 es
in vec2 a; uniform vec4 box; uniform vec2 tilt; uniform float grow; out vec2 uv; out vec2 px;
void main() {
    vec2 o = a * (box.zw + grow);
    px = box.xy + o; uv = (o / max(box.zw, vec2(.001))) * .5 + .5;
    float w = 1. + (o.x * tilt.x + o.y * tilt.y) * .0011;
    vec2 p = box.xy + o / w;
    vec2 n = p / vec2(1920., 1080.) * 2. - 1.;
    gl_Position = vec4(n.x * w, -n.y * w, 0., w);
}"#;

const HEAD: &str = "#version 300 es\nprecision highp float; in vec2 uv; in vec2 px; out vec4 o;\n";

pub fn with_head(body: &str) -> String {
    format!("{HEAD}{body}")
}

/// Apple's corners: they start sooner than quarter circles and turn softly.
const SHAPE: &str = r#"
float sd(vec2 p, vec2 half_, float r) {
    float most = min(half_.x, half_.y);
    if (r > .97 * most) { vec2 q = abs(p) - half_ + most; return length(max(q, 0.)) + min(max(q.x, q.y), 0.) - most; }
    float e = min(r * 1.35, most); vec2 q = abs(p) - half_ + e;
    if (min(q.x, q.y) <= 0.) return max(q.x, q.y) - e;
    vec2 v = q / e; float f = pow(pow(v.x, 2.9) + pow(v.y, 2.9), 1. / 2.9);
    return (f - 1.) * e;
}
"#;

pub fn picture() -> String {
    with_head(&format!(
        r#"{SHAPE}
uniform sampler2D tex; uniform vec4 box, tint, part; uniform float r, shine, dim, blur; uniform vec2 gleam;
void main() {{
    vec2 p = (uv - .5) * 2. * box.zw;
    float d = sd(p, box.zw, r);
    float a = clamp(.5 - d / max(fwidth(d), .0001), 0., 1.);
    if (a <= 0.) discard;
    vec2 at = part.xy + uv * part.zw; vec4 t;
    if (blur > 0.) {{
        // Far out of focus: a tiny copy, looked at four times so that its points don't show.
        vec2 e = .5 * exp2(blur) / vec2(textureSize(tex, 0));
        t = .25 * (textureLod(tex, at + e, blur) + textureLod(tex, at - e, blur) + textureLod(tex, at + vec2(e.x, -e.y), blur) + textureLod(tex, at + vec2(-e.x, e.y), blur));
    }} else t = texture(tex, at);
    vec3 c = t.rgb * tint.rgb;
    c *= 1. - dim * smoothstep(.35, 1., uv.y);
    // Light from above that wanders with the tilt, and a bright edge.
    c += shine * .26 * pow(max(0., 1. - length((uv - gleam) * vec2(1.2, 1.))), 2.) * t.a;
    c += shine * .42 * smoothstep(-2.6, -.2, d) * (.45 + .55 * (1. - uv.y)) * t.a;
    o = vec4(c, t.a) * a * tint.a;
}}"#
    ))
}

/// Flat colours, running from one to the other.
pub fn plain() -> String {
    with_head(&format!(
        r#"{SHAPE}
uniform vec4 box, tint, tint2; uniform float r; uniform vec2 way;
void main() {{
    vec2 p = (uv - .5) * 2. * box.zw;
    float d = sd(p, box.zw, r);
    float a = r > 0. ? clamp(.5 - d / max(fwidth(d), .0001), 0., 1.) : 1.;
    float t = clamp(dot(uv, abs(way)), 0., 1.);
    if (way.x + way.y < 0.) t = 1. - t;
    t = t * t * (3. - 2. * t);
    vec4 c = mix(tint, tint2, t);
    float grain = (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715)))) - .5) / 255.;
    o = vec4(c.rgb * c.a + grain * step(.004, c.a), c.a) * a;
}}"#
    ))
}

pub fn shadow() -> String {
    with_head(&format!(
        r#"{SHAPE}
uniform vec4 box; uniform float r, wide, strong;
void main() {{
    vec2 p = px - box.xy; float d = sd(p, box.zw, r);
    float f = clamp(1. - (d + wide * .35) / (wide * 1.35), 0., 1.);
    o = vec4(0., 0., 0., strong * f * f * (3. - 2. * f));
}}"#
    ))
}

/// Words and signs: only how much there is of them, in any colour.
pub fn words() -> String {
    with_head("uniform sampler2D tex; uniform vec4 tint; void main() { vec4 t = texture(tex, uv); o = vec4(t.rgb * tint.rgb, t.a) * tint.a; }")
}

/// Out of focus: nine looks along one line. `under` is the film below everything, when there is one.
pub fn blur() -> String {
    with_head(
        r#"uniform sampler2D tex, film; uniform vec2 along; uniform float has;
vec4 see(vec2 p) { vec4 c = texture(tex, p); if (has > .5) c.rgb += (1. - c.a) * texture(film, vec2(p.x, 1. - p.y)).rgb; return vec4(c.rgb, 1.); }
void main() {
    vec2 at = vec2(uv.x, 1. - uv.y);
    vec4 c = see(at) * .1974;
    c += (see(at + along) + see(at - along)) * .1747;
    c += (see(at + along * 2.) + see(at - along * 2.)) * .1210;
    c += (see(at + along * 3.) + see(at - along * 3.)) * .0656;
    c += (see(at + along * 4.) + see(at - along * 4.)) * .0279;
    o = c;
}"#,
    )
}

pub fn copy() -> String {
    with_head("uniform sampler2D tex; void main() { o = texture(tex, vec2(uv.x, 1. - uv.y)); }")
}

/// Liquid Glass, measured on macOS: the same as in the PC app and the dock.
pub fn glass() -> String {
    with_head(
        r#"uniform sampler2D near_, far_; uniform vec4 box, cover; uniform float r, menu, s, alpha, res, clear;
vec3 outline(vec2 off) {
    vec2 reach = box.zw; float most = min(reach.x, reach.y), e = max(min(r * 1.5287, most), .001);
    vec2 q = abs(off) - reach + e, way = vec2(off.x >= 0. ? 1. : -1., off.y >= 0. ? 1. : -1.);
    if (min(q.x, q.y) <= 0.) { if (q.y > q.x) return vec3(q.y - e, 0., way.y); return vec3(q.x - e, way.x, 0.); }
    if (r > .97 * most) { float f = length(q); return vec3(f - e, q / f * way); }
    float n = -1. / log2(1. - .29156 * min(r / e, 1.)); vec2 v = q / e;
    float f = pow(pow(v.x, n) + pow(v.y, n), 1. / n); vec2 g = pow(v / f, vec2(n - 1.)); float st = length(g);
    return vec3(e * (f - 1.) / st, g / st * way);
}
float bright(vec3 c) { return dot(c, vec3(.2126, .7152, .0722)); }
vec3 at(sampler2D t, vec2 p) { return texture(t, vec2(p.x / 1920., 1. - p.y / 1080.)).rgb; }
float part(float x, float w) { return x < w ? x - x * x / (2. * w) : .5 * w; }
void main() {
    vec3 sh = outline(px - box.xy); float cov = clamp(.5 - sh.x * res, 0., 1.);
    if (cov <= 0.) {
        float d = max(sh.x, 0.);
        o = vec4(0., 0., 0., (.26 * exp(-d / 2.) * abs(sh.y) * step(d, 3.) + .20 * exp(-d * d / 620.)) * alpha); return;
    }
    float deep = max(-sh.x, 0.) / s, up = abs(sh.z); vec3 c;
    if (menu > .5) {
        vec3 n = at(far_, px - sh.yz * 28. * (1. - smoothstep(1., 5.5, deep)) * s), f = vec3(0.);
        for (int i = 0; i < 4; i++) { float a = float(i) * 1.5708 + .6; f += at(far_, clamp(px + 80. * s * vec2(cos(a), sin(a)), box.xy - box.zw, box.xy + box.zw)); }
        f *= .25;
        float held = .125 + .36 * (1. - exp(-bright(n) * 1.99));
        c = max(vec3(held) + (n - bright(n)) * .62 + (f - bright(f)) * .40, vec3(0.));
        c = mix(c, vec3(1.), clamp(1. - deep / 1.3, 0., 1.) * (.22 + .10 * smoothstep(0., 1., -sh.z)));
    } else {
        float edge = clamp(1. - deep / 17., 0., 1.), far = min(72. * s, .8 * min(box.z, box.w));
        vec3 seen = at(near_, px - sh.yz * far * (1. - sqrt(max(1. - edge * edge, 0.))));
        float l = bright(seen); c = vec3(mix(.70, .86, clear) * l + mix(.075, .035, clear)) + (seen - l) * 1.18;
        float round_ = step(abs(box.z - box.w), .5) * step(.97 * min(box.z, box.w), r);
        float level = smoothstep(.95, .998, up) * (1. - round_), h = .5 / (s * res);
        float line = (part(deep + h, 1.31) - part(max(deep - h, 0.), 1.31)) / (2. * h), ar = 1. - pow(1. - up, 3.);
        c += mix(.13 * ar * (1. + 1.4 * round_), .38, level) * line + mix(.27 * up, 1., level) * .15 * exp(-deep / 2.);
    }
    c = mix(c, cover.rgb, cover.a);
    c += (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715)))) - .5) / 255.;
    o = vec4(clamp(c, 0., 1.), 1.) * cov * alpha;
}"#,
    )
}

/// Landscapes drawn from nothing: 0 mountains, 1 the sea, 2 a city, 3 dunes.
pub fn scene() -> String {
    with_head(
        r#"uniform vec3 sky, hor, near; uniform vec2 sun; uniform float seed, t; uniform int kind;
float h1(float n) { return fract(sin(n * 127.1 + seed * 3.7) * 43758.5453); }
float h2(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7)) + seed) * 43758.5453); }
float n1(float x) { float i = floor(x), f = fract(x); return mix(h1(i), h1(i + 1.), f * f * (3. - 2. * f)); }
float fb(float x) { return n1(x) * .5 + n1(x * 2.1 + 7.) * .25 + n1(x * 4.3 + 3.) * .125 + n1(x * 8.7) * .0625 + n1(x * 17.) * .03; }
vec3 air(vec2 q) {
    float y = clamp(q.y / .68, 0., 1.); vec3 c = mix(sky, hor, pow(y, 1.7)); vec2 d = (q - sun) * vec2(1.778, 1.);
    float r = length(d); c += hor * .75 * exp(-r * 4.2); c = mix(c, vec3(1., .96, .88), smoothstep(.0785, .0765, r));
    vec2 g = q * vec2(178., 100.); float s = h2(floor(g)); c += step(.988, s) * smoothstep(.35, .0, length(fract(g) - .5)) * (1. - y) * .8; return c;
}
void main() {
    vec2 q = clamp(uv, 0., 1.); vec3 c;
    if (kind == 1) {
        float z = .60; if (q.y < z) c = air(q); else {
            float k = (q.y - z) / (1. - z);
            float w = sin(q.x * 40. / (k + .12) * .5 + t * 1.1) * .5 + sin(q.y * 260. / (k * 3. + .6) + t * 1.9 + n1(q.x * 22. + t * .3) * 6.) * .5;
            c = air(vec2(q.x + w * .012 * (k + .25), z - (q.y - z) * .82 - w * .012)) * mix(.86, .34, k);
            c += vec3(1., .9, .75) * smoothstep(.13 * (k + .35), 0., abs(q.x - sun.x + w * .03 * (k + .2))) * smoothstep(.1, .9, w * .5 + .5) * .55 * (1. - k * .6);
        }
        for (int i = 0; i < 2; i++) { float f = float(i), y = .60 - .10 * pow(fb(q.x * (2.6 + f * 1.5) + f * 19. + t * .004), 1.6) * (1. - f * .25) * smoothstep(.62, .2 + f * .1, q.x); if (q.y > y && q.y < z) c = mix(hor, near, .45 + f * .4); }
    } else {
        c = air(q);
        if (kind == 0) for (int i = 0; i < 6; i++) {
            float f = float(i), x = q.x * (1.7 + f * .75) + f * 13. + t * (.004 + f * .0035), y = .50 + f * .088 - fb(x) * (.30 - f * .022);
            float tr = f > 3. ? abs(fract(x * (26. - f * 2.)) - .5) * .055 * (.4 + n1(floor(x * (26. - f * 2.)))) : 0.; y += tr - .02;
            if (q.y > y) c = mix(mix(hor, near, (f + .8) / 6.), hor, .22 * smoothstep(.0, .25, q.y - y) * (1. - f / 6.));
        }
        if (kind == 3) for (int i = 0; i < 5; i++) {
            float f = float(i), x = q.x * (.9 + f * .42) + f * 7.3 + t * .003 * (f + 1.), y = .56 + f * .095 - (n1(x * 1.3) * .8 + n1(x * 2.9 + 4.) * .2) * (.20 - f * .012);
            float side = n1(x * 1.3 + .06) - n1(x * 1.3);
            if (q.y > y) c = mix(hor, near, (f + .3) / 5.4) * (1. - .22 * smoothstep(-.02, .05, side) * smoothstep(.16, .0, q.y - y));
        }
        if (kind == 2) for (int i = 0; i < 4; i++) {
            float f = float(i), n = 30. - f * 6., x = q.x * n + f * 31. + t * (.05 + f * .05), b = floor(x), l = fract(x);
            float y = .60 + f * .075 - h1(b + f * 9.) * (.30 - f * .035) - (h1(b * 3. + f) > .7 && abs(l - .5) < .06 ? .045 : 0.);
            if (q.y > y && l < .95) {
                c = mix(hor, near, (f + 1.2) / 4.4); vec2 g = vec2(l * 7., (q.y - y) * (88. - f * 14.)), e = fract(g); float on = h2(floor(g) + b * 7. + f * 3.);
                if (l > .1 && l < .87 && e.x > .22 && e.x < .78 && e.y > .28 && e.y < .76 && on > .56) c = mix(c, mix(vec3(1., .74, .40), vec3(.72, .88, 1.), step(.93, on)), .35 + .16 * f);
            }
        }
    }
    c += (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715)))) - .5) / 255.;
    o = vec4(c, 1.);
}"#,
    )
}
