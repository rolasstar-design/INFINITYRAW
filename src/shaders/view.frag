precision highp float;

uniform sampler2D u_tex;
uniform float u_ev;     // exposición en EV (banco de pruebas de la Fase 1)
uniform int u_linear;   // 1: la textura es lineal (RAW); 0: ya está en sRGB (JPG/PNG)

in vec2 v_uv;
out vec4 frag;

vec3 srgb_eotf(vec3 c) {
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), c));
}

vec3 srgb_oetf(vec3 c) {
    c = clamp(c, 0.0, 1.0);
    return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), c));
}

void main() {
    vec3 c = texture(u_tex, v_uv).rgb;
    if (u_linear == 0) {
        c = srgb_eotf(c);
    }
    c *= exp2(u_ev);       // "Antes" => u_ev = 0 => imagen sin tocar
    frag = vec4(srgb_oetf(c), 1.0);
}
