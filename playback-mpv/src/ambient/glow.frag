#version 150
// The light beside the film: its nearest colours, strongest at its edge and going out towards the screen's.
in vec2 at;
out vec4 color;
uniform sampler2D picture;
uniform vec4 film;    // where the film is: from, size (0 to 1)
uniform float light;  // how strong
void main() {
    vec2 inside = (at - film.xy) / film.zw;
    vec2 off = max(vec2(0.0), max(film.xy - at, at - film.xy - film.zw));
    vec2 room = max(vec2(1e-4), mix(film.xy, 1.0 - film.xy - film.zw, step(film.xy + film.zw * 0.5, at)));
    float far = clamp(max(off.x / room.x, off.y / room.y), 0.0, 1.0);
    vec3 c = textureLod(picture, clamp(inside, vec2(0.004), vec2(0.996)), 0.0).rgb;
    float grey = dot(c, vec3(0.2126, 0.7152, 0.0722));
    c = max(vec3(0.0), mix(vec3(grey), c, 1.25));
    c *= light * mix(1.0, 0.3, far * far * (3.0 - 2.0 * far));
    // (Fine grain, or slow dark gradients come out in steps.)
    float grain = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5;
    color = vec4(clamp(c + grain / 255.0, 0.0, 1.0), 1.0);
}
