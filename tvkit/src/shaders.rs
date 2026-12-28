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
    // (Less than nothing: only at the very bottom, for a line there.)
    c *= 1. - abs(dim) * smoothstep(dim < 0. ? .78 : .35, 1., uv.y);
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
uniform vec4 box; uniform float r, wide, strong; uniform vec3 ink;
void main() {{
    vec2 p = px - box.xy; float d = sd(p, box.zw, r);
    float f = clamp(1. - (d + wide * .35) / (wide * 1.35), 0., 1.);
    f = strong * f * f * (3. - 2. * f);
    float grain = (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715)))) - .5) / 255.;
    o = vec4(ink * f + grain * step(.004, f), f);
}}"#
    ))
}

/// Darker everywhere but on one card.
pub fn around() -> String {
    with_head(&format!(
        r#"{SHAPE}
uniform vec4 card; uniform float r, strong;
void main() {{
    float d = sd(px - card.xy, card.zw, r);
    o = vec4(0., 0., 0., strong * clamp(.5 + d / max(fwidth(d), .0001), 0., 1.));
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

/// A room full of slow light: four colours that flow into each other over a dark ground. (Painted small.)
pub fn room() -> String {
    with_head(
        r#"uniform vec3 a, b, c, d; uniform vec2 when;
float near(vec2 p, vec2 q, float r) { vec2 v = p - q; return exp(-dot(v, v) / (r * r)); }
void main() {
    vec2 wide = vec2(16. / 9., 1.), at = uv, q = at * wide; float t = when.x * 6.2831853;
    // Bent by slow waves, so that nothing in it is round.
    q += .13 * vec2(sin(q.y * 2.6 + t * 2.) + .5 * sin(q.y * 5.1 - t * 3. + q.x * 1.3), cos(q.x * 2.2 - t * 2.) + .5 * cos(q.x * 4.3 + t + q.y));
    // Seven lights of four colours, each on a way of its own. The same colour is never beside itself.
    vec3 sum = vec3(0.); float share = .0001, all = 0., w;
    w = near(q, wide * vec2(.20 + .10 * sin(t), .26 + .14 * cos(t * 2.)), .52); all += w; w = pow(w, 1.5); share += w; sum += a * w;
    w = near(q, wide * vec2(.98, .50 + .20 * sin(t + 1.)), .40); all += w; w = pow(w, 1.5); share += w; sum += a * w;
    w = near(q, wide * vec2(.80 + .08 * cos(t * 2.), .22 + .12 * sin(t)), .46); all += w; w = pow(w, 1.5); share += w; sum += b * w;
    w = near(q, wide * vec2(.02, .55 + .20 * cos(t)), .36); all += w; w = pow(w, 1.5); share += w; sum += b * w;
    w = near(q, wide * vec2(.74 + .12 * sin(t * 2. + 1.), .78 + .10 * cos(t)), .56); all += w; w = pow(w, 1.5); share += w; sum += c * w;
    w = near(q, wide * vec2(.50 + .16 * cos(t), .52 + .14 * sin(t * 2.)), .42); all += w; w = pow(w, 1.5); share += w; sum += c * w;
    w = near(q, wide * vec2(.24 + .10 * cos(t + 2.), .84 + .08 * sin(t * 2.)), .46); all += w; w = pow(w, 1.5); share += w; sum += d * w;
    vec2 away = (at - vec2(mix(.5, when.y, .6), .50)) * wide, rest = at - .5;
    float light = .38 + .22 * exp(-dot(away, away) * 2.);
    light *= clamp(.55 + all * .4, .5, 1.05) * (1. - .8 * dot(rest, rest));
    // (Kept brighter than it is shown: the small picture has only 256 steps.)
    o = vec4(clamp((vec3(.050, .050, .056) + sum / share * light) * 1.6, 0., 1.), 1.);
}"#,
    )
}

/// That small picture, as large as the screen, without steps to be seen.
pub fn spread() -> String {
    with_head(
        r#"uniform sampler2D tex; uniform float alpha;
void main() {
    // (Softer than the chip does it by itself, which shows the small picture's points.)
    vec2 size = vec2(textureSize(tex, 0)), p = vec2(uv.x, 1. - uv.y) * size + .5, i = floor(p), f = fract(p); f = f * f * f * (f * (f * 6. - 15.) + 10.);
    vec3 c = texture(tex, (i + f - .5) / size).rgb / 1.6;
    c += (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715)))) - .5) / 160.;
    o = vec4(c, 1.) * alpha;
}"#,
    )
}

/// The light on clear glass that lies over a picture, and the shade of what isn't looked at.
pub fn lens() -> String {
    with_head(
        r#"uniform vec4 box, light; uniform float r, alpha;
vec3 outline(vec2 off) {
    vec2 reach = box.zw; float most = min(reach.x, reach.y), e = max(min(r * 1.5287, most), .001);
    vec2 q = abs(off) - reach + e, way = vec2(off.x >= 0. ? 1. : -1., off.y >= 0. ? 1. : -1.);
    if (min(q.x, q.y) <= 0.) { if (q.y > q.x) return vec3(q.y - e, 0., way.y); return vec3(q.x - e, way.x, 0.); }
    float n = -1. / log2(1. - .29156 * min(r / e, 1.)); vec2 v = q / e;
    float f = pow(pow(v.x, n) + pow(v.y, n), 1. / n); vec2 g = pow(v / f, vec2(n - 1.)); float st = length(g);
    return vec3(e * (f - 1.) / st, g / st * way);
}
void main() {
    vec2 off = (uv - .5) * 2. * box.zw; float s = min(box.z, box.w) / 100.;
    vec3 sh = outline(off); float covered = clamp(.5 - sh.x / max(fwidth(sh.x), .0001), 0., 1.);
    if (covered <= 0.) discard;
    float deep = max(-sh.x, 0.) / s, edge = clamp(1. - deep / 14., 0., 1.);
    float faces = dot(sh.yz, light.xy / max(length(light.xy), .001));
    float lit = pow(max(faces, 0.), 2.) + .55 * pow(max(-faces, 0.), 3.);
    float line = smoothstep(0., .5, deep) * (1. - smoothstep(1., 2.6, deep));
    float dark = .08 * edge * edge * (1. - lit); vec2 at = off / box.zw - light.xy * .75;
    float white = .72 * ((.07 + .42 * lit * light.z) * line + .16 * lit * light.z * exp(-deep / 5.)) + .09 * light.z * exp(-dot(at, at) * 1.6);
    white = clamp(white, 0., 1.);
    o = vec4(vec3(white), 1. - (1. - dark) * (1. - light.w) * (1. - white)) * covered * alpha;
}"#,
    )
}

/// Where a PIN is typed: a capsule that runs down into the ten keys of a phone, all of it one liquid. The same glass as a button's.
pub fn drops() -> String {
    with_head(
        r#"uniform sampler2D near_; uniform vec4 box, a; uniform float k_, alpha, res;
float bright(vec3 c) { return dot(c, vec3(.2126, .7152, .0722)); }
vec3 at_(vec2 p) { return texture(near_, vec2(p.x / 1920., 1. - p.y / 1080.)).rgb; }
float part(float x, float w) { return x < w ? x - x * x / (2. * w) : .5 * w; }
float melt(float x, float y, float k) { float h = max(k - abs(x - y), 0.) / k; return min(x, y) - h * h * k * .25; }
float liquid(vec2 p) {
    float op = a.x; vec2 q = abs(p - vec2(150., 20.)) - vec2(64. + 5. * a.y, 0.);
    float d = length(max(q, 0.)) - (20. + 2.2 * a.y);
    // Thick while it runs down, and thin again once the keys have found their places.
    float held = clamp(op, 0., 1.), k = 3. + 130. * held * (1. - held), apart = smoothstep(.10, .96, op) * max(op, 1.);
    float size = 28. * clamp(.32 + .68 * op, 0., 1.03);
    for (int i = 0; i < 10; i++) {
        vec2 c = i > 8 ? vec2(0., 3.) : vec2(float(i - (i / 3) * 3) - 1., float(i / 3));
        float fall = clamp(op * (1. + (.16 - .14 * abs(c.x)) * (1. - held)), 0., 1.3);
        d = melt(d, length(p - vec2(150. + c.x * 71. * apart, 20. + (72. + 69. * c.y) * fall)) - size, k);
    }
    return d;
}
void main() {
    vec2 p = (px - (box.xy - box.zw)) / k_; float d = liquid(p), real = k_ * res;
    float covered = clamp(.5 - d * real, 0., 1.);
    if (covered <= 0.) { float f = max(d * k_, 0.); o = vec4(0., 0., 0., .20 * exp(-f * f / 620.) * alpha); return; }
    vec2 way = vec2(liquid(p + vec2(.6, 0.)) - liquid(p - vec2(.6, 0.)), liquid(p + vec2(0., .6)) - liquid(p - vec2(0., .6))); way /= max(length(way), .001);
    float key = smoothstep(44., 56., p.y), deep = max(-d, 0.) * k_ / 2., up = abs(way.y), edge = clamp(1. - deep / 17., 0., 1.);
    float far = min(144., .8 * mix(20., 28., key) * k_);
    vec3 seen = at_(px - way * far * (1. - sqrt(max(1. - edge * edge, 0.))));
    float l = bright(seen); vec3 c = vec3(.70 * l + .075) + (seen - l) * 1.18;
    c = mix(c, vec3(1.), .10 * a.y * (1. - key)); c = mix(c, vec3(1., .36, .33), .30 * a.z * (1. - key));
    float h = .25 / res, line = (part(deep + h, 1.31) - part(max(deep - h, 0.), 1.31)) / (2. * h), ar = 1. - pow(1. - up, 3.);
    c += .13 * ar * 2.4 * line + .27 * up * .15 * exp(-deep / 2.);
    c += (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715)))) - .5) / 255.;
    o = vec4(clamp(c, 0., 1.), 1.) * covered * alpha;
}"#,
    )
}

/// A slider's knob while it is held: clear in the middle, where nothing is drawn; the last points before the rim look in
/// towards the middle, ever farther; and the rim has the colour of the line in it: deep above, bright at the sides, white below.
pub fn knob() -> String {
    with_head(
        r#"uniform sampler2D near_; uniform vec4 box, dye; uniform float alpha, res;
vec3 at_(vec2 p) { return texture(near_, vec2(p.x / 1920., 1. - p.y / 1080.)).rgb; }
float part(float x, float w) { return x < w ? x - x * x / (2. * w) : .5 * w; }
void main() {
    vec2 off = px - box.xy; float small = min(box.z, box.w);
    vec2 q = abs(off) - box.zw + small, way = vec2(off.x >= 0. ? 1. : -1., off.y >= 0. ? 1. : -1.);
    float f = length(max(q, 0.)), d = f + min(max(q.x, q.y), 0.) - small;
    float cov = clamp(.5 - d * res, 0., 1.); if (cov <= 0.) discard;
    vec2 n = f > .001 ? max(q, 0.) / f * way : vec2(0.);
    float s = small / 16., deep = max(-d, 0.) / s;
    float zone = small * mix(.12, .52, smoothstep(0., .75, abs(n.x)) * (n.x > 0. ? .5 : 1.)) / s;
    float edge = clamp(1. - deep / zone, 0., 1.), turn = edge * edge;
    vec2 from = px - n * small * 1.05 * turn, apart = n * .9 * s * turn;
    vec3 c = vec3(at_(from + apart).r, at_(from).g, at_(from - apart).b);
    float much = smoothstep(0., .25, edge);
    vec2 in_ = off / box.zw;
    // The rim.
    vec3 sea = vec3(dye.r, max(dye.g, .86 * dye.b), dye.b);
    float below = smoothstep(.35, .95, n.y), above = smoothstep(.5, .98, -n.y);
    vec3 hue = mix(mix(sea, dye.rgb * .86, above), vec3(1.), below);
    float h = .5 / (s * res), line = clamp((part(deep + h, 1.5) - part(max(deep - h, 0.), 1.5)) / (2. * h) * 1.15, 0., 1.) * mix(.88, 1., below);
    float glow = .16 * exp(-deep / 1.8) * (1. - above);
    // White over all of it, less at the top, where it is in its own shade.
    float veil = .12 * smoothstep(-1., .1, in_.y);
    vec4 all = vec4(c * much, much);
    all = all * (1. - veil) + vec4(vec3(veil), veil);
    all = all * (1. - line) + vec4(hue * line, line);
    all.rgb += hue * glow; all.a = min(all.a + glow, 1.);
    o = clamp(all, 0., 1.) * cov * alpha;
}"#,
    )
}
