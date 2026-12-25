#version 150
in vec2 at;
out vec4 color;
uniform sampler2D picture;
uniform vec2 along; // one pixel, in the direction it's softened in
void main() {
    vec3 sum = vec3(0.0);
    float all = 0.0;
    for (int k = -9; k <= 9; k++) {
        float w = exp(-float(k * k) / 32.0);
        sum += textureLod(picture, at + along * float(k), 0.0).rgb * w;
        all += w;
    }
    color = vec4(sum / all, 1.0);
}
