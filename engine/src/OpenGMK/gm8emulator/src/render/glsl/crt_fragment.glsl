uniform sampler2D scene;
uniform vec2 resolution;
uniform float curvature;
uniform float scanline;
uniform float scanline_count;
uniform float mask;
uniform float aberration;
uniform float vignette;
uniform float blur;
uniform float noise;
uniform float brightness;
uniform float saturation;
uniform float glow;
uniform float corner;
uniform float gb_strength;
uniform float gb_dither;
uniform float gb_contrast;
uniform float gb_brightness;
uniform float gb_invert;
// x: filtro (0 sin filtro, 1 bilineal, 2 bilineal nítido, 3 Scale2x); y: rejilla; z: grises; w: sepia.
uniform vec4 fx;
uniform float gba;
// x: inversión; y: niveles de posterizado; z: tamaño del mosaico; w: contraste.
uniform vec4 fx3;
// x: giro de tono; y: temperatura; z: contorno; w: enfoque.
uniform vec4 fx4;
// x: fuerza del monocromo; yzw: su color.
uniform vec4 fx5;
// x: tramado; y: temblor; z: fotograma.
uniform vec4 fx6;
// x: duotono; yzw: color oscuro.
uniform vec4 fx7;
// xyz: color claro del duotono; w: semitono.
uniform vec4 fx8;
// x: relieve; y: entrelazado; z: color corrido; w: glitch.
uniform vec4 fx9;
// x: ondas; y: solarizado; z: gamma; w: cambio de canales.
uniform vec4 fx10;
// x: térmico; y: maqueta; z: cinta VHS.
uniform vec4 fx11;

in vec2 frag_uv;
out vec4 out_colour;

float noise_at(vec2 p) {
    return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}

float bayer4(vec2 p) {
    vec2 q = mod(floor(p), 4.0);
    float value = 0.0;
    if (q.y < 1.0) {
        if (q.x < 1.0) value = 0.0;
        else if (q.x < 2.0) value = 8.0;
        else if (q.x < 3.0) value = 2.0;
        else value = 10.0;
    } else if (q.y < 2.0) {
        if (q.x < 1.0) value = 12.0;
        else if (q.x < 2.0) value = 4.0;
        else if (q.x < 3.0) value = 14.0;
        else value = 6.0;
    } else if (q.y < 3.0) {
        if (q.x < 1.0) value = 3.0;
        else if (q.x < 2.0) value = 11.0;
        else if (q.x < 3.0) value = 1.0;
        else value = 9.0;
    } else {
        if (q.x < 1.0) value = 15.0;
        else if (q.x < 2.0) value = 7.0;
        else if (q.x < 3.0) value = 13.0;
        else value = 5.0;
    }
    return value / 16.0;
}

vec3 gb_palette(float level) {
    if (level < 0.25) return vec3(0.10, 0.11, 0.08);
    if (level < 0.50) return vec3(0.32, 0.33, 0.24);
    if (level < 0.75) return vec3(0.65, 0.64, 0.50);
    return vec3(0.90, 0.88, 0.74);
}

vec3 fetch_px(ivec2 p, ivec2 size) {
    return texelFetch(scene, clamp(p, ivec2(0), size - ivec2(1)), 0).rgb;
}

vec3 bilinear_at(vec2 texel_pos, ivec2 size) {
    vec2 t = texel_pos - 0.5;
    ivec2 i = ivec2(floor(t));
    vec2 f = fract(t);
    vec3 a = mix(fetch_px(i, size), fetch_px(i + ivec2(1, 0), size), f.x);
    vec3 b = mix(fetch_px(i + ivec2(0, 1), size), fetch_px(i + ivec2(1, 1), size), f.x);
    return mix(a, b, f.y);
}

int floor_div(int a, int n) {
    return int(floor(float(a) / float(n)));
}

// EPX de un píxel de la fuente: dir elige el cuarto (esquina) del píxel que se calcula.
vec3 epx_src(ivec2 p, ivec2 dir, ivec2 size) {
    vec3 c = fetch_px(p, size);
    vec3 h = fetch_px(p + ivec2(dir.x, 0), size);
    vec3 v = fetch_px(p + ivec2(0, dir.y), size);
    vec3 h_opposite = fetch_px(p - ivec2(dir.x, 0), size);
    vec3 v_opposite = fetch_px(p - ivec2(0, dir.y), size);
    if (h == v && h != v_opposite && v != h_opposite) {
        return v;
    }
    return c;
}

#ifdef SCALE4X
// Imagen ampliada x2 con EPX, leída en la coordenada entera q de la imagen grande.
vec3 level2(ivec2 q, ivec2 size) {
    ivec2 p = ivec2(floor_div(q.x, 2), floor_div(q.y, 2));
    ivec2 s = q - p * 2;
    ivec2 dir = ivec2(s.x == 0 ? -1 : 1, s.y == 0 ? -1 : 1);
    return epx_src(p, dir, size);
}

// Scale4x: Scale2x aplicado dos veces. La segunda pasada lee la imagen x2 que da la primera.
vec3 scale4x_at(vec2 texel_pos, ivec2 size) {
    vec2 big = texel_pos * 2.0;
    ivec2 q = ivec2(floor(big));
    vec2 sub = fract(big);
    ivec2 dir = ivec2(sub.x < 0.5 ? -1 : 1, sub.y < 0.5 ? -1 : 1);
    vec3 c = level2(q, size);
    vec3 h = level2(q + ivec2(dir.x, 0), size);
    vec3 v = level2(q + ivec2(0, dir.y), size);
    vec3 h_opposite = level2(q - ivec2(dir.x, 0), size);
    vec3 v_opposite = level2(q - ivec2(0, dir.y), size);
    if (h == v && h != v_opposite && v != h_opposite) {
        return v;
    }
    return c;
}

#endif

// Lee la escena aplicando el filtro de escalado. `px` son los píxeles del juego que caben en un
// píxel de la ventana (el derivado de la posición en texels): de ahí sale cuánto se amplía.
vec3 sample_src(vec2 uv, vec2 px) {
    int mode = int(fx.x + 0.5);
    if (mode == 0) {
        return texture(scene, uv).rgb;
    }
    ivec2 size = textureSize(scene, 0);
    vec2 texel_pos = uv * vec2(size);
    if (mode == 1) {
        return bilinear_at(texel_pos, size);
    }
    if (mode == 2) {
        // Bilineal nítido: el centro de cada píxel se queda plano y solo el borde se mezcla.
        vec2 up = max(1.0 / max(px, vec2(1e-4)), vec2(1.0));
        vec2 region = 0.5 - 0.5 / up;
        vec2 centre = fract(texel_pos) - 0.5;
        vec2 snapped = (centre - clamp(centre, -region, region)) * up + 0.5;
        return bilinear_at(floor(texel_pos) + snapped, size);
    }
#ifdef SCALE4X
    if (mode == 4) {
        return scale4x_at(texel_pos, size);
    }
#endif
    // Scale2x (EPX): cada píxel se parte en cuatro y un cuarto toma el color del vecino vertical
    // si este coincide con el vecino horizontal de su lado y ninguno coincide con el opuesto.
    ivec2 p = ivec2(floor(texel_pos));
    vec2 sub = fract(texel_pos);
    ivec2 dir = ivec2(sub.x < 0.5 ? -1 : 1, sub.y < 0.5 ? -1 : 1);
    vec3 centre_px = fetch_px(p, size);
    vec3 h = fetch_px(p + ivec2(dir.x, 0), size);
    vec3 v = fetch_px(p + ivec2(0, dir.y), size);
    vec3 h_opposite = fetch_px(p - ivec2(dir.x, 0), size);
    vec3 v_opposite = fetch_px(p - ivec2(0, dir.y), size);
    if (h == v && h != v_opposite && v != h_opposite) {
        return v;
    }
    return centre_px;
}

// Gira el tono alrededor del eje gris. turns va de 0 a 1.
vec3 hue_rotate(vec3 c, float turns) {
    float angle = turns * 6.28318530;
    float cs = cos(angle);
    float sn = sin(angle);
    vec3 k = vec3(0.57735027);
    return c * cs + cross(k, c) * sn + k * dot(k, c) * (1.0 - cs);
}

// Colores de cámara térmica: azul oscuro, azul, verde, amarillo y rojo.
vec3 heat_map(float t) {
    float x = clamp(t, 0.0, 1.0) * 4.0;
    if (x < 1.0) return mix(vec3(0.0, 0.0, 0.25), vec3(0.0, 0.45, 1.0), x);
    if (x < 2.0) return mix(vec3(0.0, 0.45, 1.0), vec3(0.15, 1.0, 0.25), x - 1.0);
    if (x < 3.0) return mix(vec3(0.15, 1.0, 0.25), vec3(1.0, 0.95, 0.0), x - 2.0);
    return mix(vec3(1.0, 0.95, 0.0), vec3(1.0, 0.15, 0.1), x - 3.0);
}

vec3 sample_rgb(vec2 uv, vec2 offset, vec2 px) {
    if (aberration == 0.0) {
        return sample_src(uv, px);
    }
    return vec3(
        sample_src(uv + offset, px).r,
        sample_src(uv, px).g,
        sample_src(uv - offset, px).b
    );
}

void main() {
    // The game framebuffer is bottom-up in GL, while the presented quad is top-down.
    vec2 uv = vec2(frag_uv.x, 1.0 - frag_uv.y);
    // Se calcula antes de cualquier salida anticipada: las derivadas piden flujo uniforme.
    vec2 px = fwidth(uv * vec2(textureSize(scene, 0)));
    vec2 centred = uv * 2.0 - 1.0;
    vec2 curved_base = centred * (1.0 + curvature * dot(centred, centred)) * 0.5 + 0.5;

    vec2 box = (curved_base - 0.5) * 2.0;
    vec2 inner = abs(box) - (1.0 - corner);
    float edge = length(max(inner, 0.0)) + min(max(inner.x, inner.y), 0.0) - corner;
    if (curved_base.x < 0.0 || curved_base.x > 1.0 || curved_base.y < 0.0 || curved_base.y > 1.0 || edge > 0.0) {
        out_colour = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }

    vec2 scene_size = vec2(textureSize(scene, 0));
    vec2 texel = 1.0 / scene_size;
    // Temblor de cinta y mosaico mueven el punto de lectura antes de muestrear nada.
    vec2 curved = curved_base;
    if (fx6.y > 0.0) {
        float row = floor(curved.y * scene_size.y);
        float jitter = sin(row * 0.9 + fx6.z * 0.35) * 0.6 + (noise_at(vec2(row, floor(fx6.z * 0.5))) - 0.5);
        curved.x += jitter * fx6.y * texel.x * 2.0;
    }
    if (fx11.z > 0.0) {
        // Cinta VHS: cada línea tiembla un poco, la parte de abajo (cabezales) se desgarra y una
        // banda de seguimiento sube y baja por la imagen deformándola.
        float v = clamp(fx11.z, 0.0, 1.0);
        float tick = floor(fx6.z * 0.5);
        float row = floor(curved.y * scene_size.y);
        float dx = (noise_at(vec2(row, tick)) - 0.5) * 0.35;
        float bottom = smoothstep(0.93, 1.0, uv.y);
        dx += bottom * (sin(row * 1.7 + fx6.z * 0.6) * 3.0 + (noise_at(vec2(row, tick + 5.0)) - 0.5) * 6.0);
        float bar = fract(fx6.z * 0.0035);
        float near = 1.0 - smoothstep(0.0, 0.06, abs(uv.y - bar));
        dx += near * sin(row * 0.9 + fx6.z) * 2.5;
        curved.x += dx * v * texel.x;
    }
    if (fx10.x > 0.0) {
        float phase = fx6.z * 0.15;
        curved.x += sin(curved.y * scene_size.y * 0.35 + phase) * fx10.x * texel.x * 3.0;
        curved.y += sin(curved.x * scene_size.x * 0.25 + phase * 0.8) * fx10.x * texel.y * 1.5;
    }
    if (fx9.w > 0.0) {
        float tick = floor(fx6.z * 0.25);
        float band = floor(curved.y * scene_size.y / 12.0);
        float hit = noise_at(vec2(band, tick));
        if (hit > 1.0 - fx9.w * 0.35) {
            curved.x += (noise_at(vec2(band + 7.0, tick)) - 0.5) * fx9.w * texel.x * 40.0;
        }
    }
    if (fx3.z > 0.5) {
        float cell = fx3.z;
        curved = (floor(curved * scene_size / cell) + 0.5) * cell / scene_size;
    }
    vec2 shift = (curved - 0.5) * aberration;
    vec3 colour = sample_rgb(curved, shift, px);

    if (blur > 0.0) {
        vec2 step_size = texel * blur;
        vec3 soft = sample_src(curved + vec2(step_size.x, 0.0), px);
        soft += sample_src(curved - vec2(step_size.x, 0.0), px);
        soft += sample_src(curved + vec2(0.0, step_size.y), px);
        soft += sample_src(curved - vec2(0.0, step_size.y), px);
        colour = mix(colour, soft * 0.25, clamp(blur, 0.0, 1.0) * 0.35);
    }

    if (fx11.z > 0.0) {
        float v = clamp(fx11.z, 0.0, 1.0);
        float tick = floor(fx6.z * 0.5);
        float row = floor(curved.y * scene_size.y);
        vec3 weights = vec3(0.299, 0.587, 0.114);
        // La luminancia llega algo blanda en horizontal.
        vec3 soft = sample_src(curved - vec2(texel.x, 0.0), px) * 0.25 + colour * 0.5 + sample_src(curved + vec2(texel.x, 0.0), px) * 0.25;
        float luma = dot(soft, weights);
        // El color (croma) tiene mucha menos resolución que la luminancia y llega retrasado: se
        // promedia en un tramo ancho y corrido a la derecha.
        vec3 chroma = vec3(0.0);
        for (int k = 0; k < 5; k++) {
            float offset = (float(k) - 2.0) * 1.8 + 2.5;
            chroma += sample_src(curved + vec2(offset * texel.x, 0.0), px);
        }
        chroma = chroma / 5.0;
        float ci = dot(chroma, vec3(0.596, -0.274, -0.322)) * 0.82;
        float cq = dot(chroma, vec3(0.211, -0.523, 0.312)) * 0.82;
        vec3 signal = vec3(luma + 0.956 * ci + 0.621 * cq, luma - 0.272 * ci - 0.647 * cq, luma - 1.106 * ci + 1.703 * cq);
        // Cinta gastada: negros levantados y blancos apagados.
        signal = signal * 0.9 + 0.035;
        // Ruido de línea: cada fila varía un poco de brillo.
        signal += (noise_at(vec2(row, tick)) - 0.5) * 0.06;
        // Banda de seguimiento: nieve que sube y baja.
        float bar = fract(fx6.z * 0.0035);
        float in_bar = 1.0 - smoothstep(0.0, 0.05, abs(uv.y - bar));
        vec3 snow = vec3(noise_at(vec2(gl_FragCoord.x * 0.5, row + tick)));
        signal = mix(signal, snow * 0.6 + signal * 0.4, in_bar * 0.55);
        // Ruido de cabezales al pie de la imagen.
        float bottom = smoothstep(0.94, 1.0, uv.y);
        signal = mix(signal, vec3(noise_at(vec2(gl_FragCoord.x * 0.7, row + tick))), bottom * 0.5);
        // Salpicaduras blancas ocasionales.
        if (noise_at(vec2(floor(gl_FragCoord.x / 6.0), row + tick * 13.0)) > 0.9988) {
            signal = vec3(0.92);
        }
        signal += (noise_at(gl_FragCoord.xy + vec2(tick * 17.0, 0.0)) - 0.5) * 0.05;
        colour = mix(colour, signal, v);
    }
    // Color corrido en horizontal, como una señal de vídeo antigua.
    if (fx9.z > 0.0) {
        vec3 left = sample_src(curved - vec2(texel.x * 1.5, 0.0), px);
        vec3 right = sample_src(curved + vec2(texel.x * 1.5, 0.0), px);
        vec3 avg = (left + colour + right) / 3.0;
        vec3 bled = vec3(dot(colour, vec3(0.299, 0.587, 0.114))) + (avg - vec3(dot(avg, vec3(0.299, 0.587, 0.114))));
        colour = mix(colour, bled, clamp(fx9.z, 0.0, 1.0));
    }
    // Maqueta: el centro queda nítido y arriba y abajo se desenfocan.
    if (fx11.y > 0.0) {
        float amount = clamp(fx11.y, 0.0, 1.0) * smoothstep(0.12, 0.85, abs(centred.y));
        if (amount > 0.0) {
            vec2 radius = texel * (1.0 + amount * 4.0);
            vec3 soft = sample_src(curved + vec2(radius.x, 0.0), px);
            soft += sample_src(curved - vec2(radius.x, 0.0), px);
            soft += sample_src(curved + vec2(0.0, radius.y), px);
            soft += sample_src(curved - vec2(0.0, radius.y), px);
            soft += sample_src(curved + radius, px);
            soft += sample_src(curved - radius, px);
            soft += sample_src(curved + vec2(radius.x, -radius.y), px);
            soft += sample_src(curved + vec2(-radius.x, radius.y), px);
            colour = mix(colour, soft * 0.125, clamp(amount * 1.1, 0.0, 1.0));
        }
    }

    float scan = 0.5 + 0.5 * sin(uv.y * scanline_count * 3.14159265);
    colour *= 1.0 - scanline * scan;

    float grille = mod(gl_FragCoord.x, 3.0);
    vec3 aperture = vec3(1.0);
    if (grille < 1.0) {
        aperture = vec3(1.0, 0.38, 0.38);
    } else if (grille < 2.0) {
        aperture = vec3(0.38, 1.0, 0.38);
    } else {
        aperture = vec3(0.38, 0.38, 1.0);
    }
    colour *= mix(vec3(1.0), aperture, clamp(mask, 0.0, 1.0));

    float vig = smoothstep(0.95, 0.25, length(centred));
    colour *= mix(1.0, vig, clamp(vignette, 0.0, 1.0));

    float luminance = dot(colour, vec3(0.299, 0.587, 0.114));
    colour = mix(vec3(luminance), colour, saturation);
    colour *= brightness;

    if (glow > 0.0) {
        vec2 bloom_step = texel * 1.5;
        vec3 bloom = sample_src(curved + vec2(bloom_step.x, 0.0), px);
        bloom += sample_src(curved - vec2(bloom_step.x, 0.0), px);
        bloom += sample_src(curved + vec2(0.0, bloom_step.y), px);
        bloom += sample_src(curved - vec2(0.0, bloom_step.y), px);
        bloom *= 0.25;
        bloom = max(bloom - 0.45, 0.0) * 1.7;
        colour += bloom * glow;
    }

    // Rejilla LCD: oscurece el borde de cada píxel del juego.
    if (fx.y > 0.0) {
        vec2 f = fract(curved * vec2(textureSize(scene, 0)));
        vec2 d = min(f, 1.0 - f);
        float line = 1.0 - smoothstep(0.0, 0.22, min(d.x, d.y));
        colour *= 1.0 - clamp(fx.y, 0.0, 1.0) * line;
    }

    float grey = dot(colour, vec3(0.299, 0.587, 0.114));
    colour = mix(colour, vec3(grey), clamp(fx.z, 0.0, 1.0));
    if (fx.w > 0.0) {
        vec3 tinted = vec3(
            dot(colour, vec3(0.393, 0.769, 0.189)),
            dot(colour, vec3(0.349, 0.686, 0.168)),
            dot(colour, vec3(0.272, 0.534, 0.131))
        );
        colour = mix(colour, min(tinted, vec3(1.0)), clamp(fx.w, 0.0, 1.0));
    }
    if (gba > 0.0) {
        // Pantalla de la GBA: gamma alto, canales algo mezclados y menos brillo.
        vec3 lcd = pow(max(colour, 0.0), vec3(3.2));
        vec3 corrected = vec3(
            0.84 * lcd.r + 0.14 * lcd.g + 0.02 * lcd.b,
            0.10 * lcd.r + 0.76 * lcd.g + 0.14 * lcd.b,
            0.04 * lcd.r + 0.16 * lcd.g + 0.80 * lcd.b
        );
        corrected = pow(max(corrected, 0.0), vec3(1.0 / 2.2)) * 1.18;
        colour = mix(colour, corrected, clamp(gba, 0.0, 1.0));
    }

    // Enfoque y contorno miran a los vecinos del píxel.
    if (fx4.w > 0.0) {
        vec3 around = sample_src(curved + vec2(texel.x, 0.0), px);
        around += sample_src(curved - vec2(texel.x, 0.0), px);
        around += sample_src(curved + vec2(0.0, texel.y), px);
        around += sample_src(curved - vec2(0.0, texel.y), px);
        colour += (colour - around * 0.25) * fx4.w * 1.5;
    }
    if (fx4.z > 0.0) {
        vec3 gx = sample_src(curved + vec2(texel.x, 0.0), px) - sample_src(curved - vec2(texel.x, 0.0), px);
        vec3 gy = sample_src(curved + vec2(0.0, texel.y), px) - sample_src(curved - vec2(0.0, texel.y), px);
        float strength = clamp((length(gx) + length(gy)) * 2.2, 0.0, 1.0);
        colour *= 1.0 - strength * clamp(fx4.z, 0.0, 1.0);
    }
    if (fx9.x > 0.0) {
        vec3 diff = sample_src(curved + texel, px) - sample_src(curved - texel, px);
        vec3 relief = vec3(0.5 + dot(diff, vec3(0.299, 0.587, 0.114)) * 1.8);
        colour = mix(colour, colour * 0.35 + relief * 0.65, clamp(fx9.x, 0.0, 1.0));
    }
    if (fx3.w != 0.0) {
        colour = (colour - 0.5) * (1.0 + fx3.w) + 0.5;
    }
    if (fx4.x != 0.0) {
        colour = hue_rotate(colour, fx4.x);
    }
    if (fx4.y != 0.0) {
        float t = clamp(fx4.y, -1.0, 1.0);
        colour = vec3(colour.r * (1.0 + 0.28 * t), colour.g * (1.0 + 0.04 * t), colour.b * (1.0 - 0.28 * t));
    }
    if (fx5.x > 0.0) {
        float lum = dot(colour, vec3(0.299, 0.587, 0.114));
        colour = mix(colour, lum * fx5.yzw, clamp(fx5.x, 0.0, 1.0));
    }
    if (fx7.x > 0.0) {
        float lum = dot(colour, vec3(0.299, 0.587, 0.114));
        vec3 ramp = mix(fx7.yzw, fx8.xyz, clamp(lum, 0.0, 1.0));
        colour = mix(colour, ramp, clamp(fx7.x, 0.0, 1.0));
    }
    if (fx11.x > 0.0) {
        float lum = dot(colour, vec3(0.299, 0.587, 0.114));
        colour = mix(colour, heat_map(lum), clamp(fx11.x, 0.0, 1.0));
    }
    if (fx10.y > 0.0) {
        float lum = dot(colour, vec3(0.299, 0.587, 0.114));
        colour = mix(colour, vec3(1.0) - colour, smoothstep(fx10.y - 0.05, fx10.y + 0.05, lum));
    }
    if (fx10.z != 0.0) {
        float g = max(1.0 + fx10.z, 0.2);
        colour = pow(max(colour, 0.0), vec3(1.0 / g));
    }
    int swap_mode = int(fx10.w + 0.5);
    if (swap_mode == 1) colour = colour.bgr;
    else if (swap_mode == 2) colour = colour.grb;
    else if (swap_mode == 3) colour = colour.gbr;
    else if (swap_mode == 4) colour = colour.brg;
    if (fx8.w > 0.0) {
        // Semitono: puntos más grandes cuanto más oscura es la zona, como un cómic impreso.
        float lum = dot(colour, vec3(0.299, 0.587, 0.114));
        vec2 cell = fract(curved * scene_size / 3.0) - 0.5;
        float radius = (1.0 - lum) * 0.62;
        float paper = smoothstep(radius - 0.1, radius + 0.1, length(cell));
        vec3 printed = mix(colour * 0.18, min(colour * 1.12 + 0.04, vec3(1.0)), paper);
        colour = mix(colour, printed, clamp(fx8.w, 0.0, 1.0));
    }
    if (fx3.y > 1.5) {
        float levels = fx3.y - 1.0;
        vec2 source_px = floor(curved * scene_size);
        float shake = (bayer4(source_px) - 0.5) * fx6.x / levels;
        colour = floor((colour + vec3(shake)) * levels + 0.5) / levels;
    }
    if (fx3.x > 0.0) {
        colour = mix(colour, vec3(1.0) - colour, clamp(fx3.x, 0.0, 1.0));
    }
    if (fx9.y > 0.0) {
        int row = int(floor(curved.y * scene_size.y));
        if ((row + int(fx6.z)) % 2 == 0) {
            colour *= 1.0 - clamp(fx9.y, 0.0, 1.0) * 0.5;
        }
    }

    float grain = noise_at(gl_FragCoord.xy + resolution);
    colour += (grain - 0.5) * noise;

    if (gb_strength > 0.0) {
        float level = dot(colour, vec3(0.299, 0.587, 0.114));
        level = clamp((level - 0.5) * gb_contrast + 0.5, 0.0, 1.0);
        level = clamp(level * gb_brightness, 0.0, 1.0);
        vec2 source_pixel = floor(curved * scene_size);
        float dither_band = 4.0 * level * (1.0 - level);
        level += (bayer4(source_pixel) - 0.5) * gb_dither * dither_band * 0.30;
        level = clamp(level, 0.0, 0.999);
        if (gb_invert > 0.5) level = 1.0 - level;
        vec3 mapped = gb_palette(level);
        colour = mix(colour, mapped, clamp(gb_strength, 0.0, 1.0));
    }

    out_colour = vec4(clamp(colour, 0.0, 1.0), 1.0);
}
