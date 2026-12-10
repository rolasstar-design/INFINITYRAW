// Cuadrilátero a pantalla completa del rectángulo de la imagen (sin buffers).
out vec2 v_uv;

const vec2 P[4] = vec2[4](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0), vec2(1.0, 1.0));

void main() {
    vec2 p = P[gl_VertexID];
    v_uv = vec2(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5); // fila 0 de la textura = arriba
    gl_Position = vec4(p, 0.0, 1.0);
}
