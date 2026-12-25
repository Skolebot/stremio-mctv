#version 150
// A part of a picture made small: each pixel is the mean of sixteen spots in its own piece.
in vec2 at;
out vec4 color;
uniform sampler2D picture;
uniform vec4 part; // from, size
uniform vec2 cell; // one pixel of the small one, in the big one
uniform float mixed; // how much of it goes over what was there
void main() {
    vec3 sum = vec3(0.0);
    for (int y = 0; y < 4; y++) {
        for (int x = 0; x < 4; x++) {
            sum += textureLod(picture, part.xy + at * part.zw + (vec2(x, y) - 1.5) * 0.25 * cell, 0.0).rgb;
        }
    }
    color = vec4(sum / 16.0, mixed);
}
