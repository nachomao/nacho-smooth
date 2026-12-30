// The same optics as `refract_crop` in liquid.rs, where they are explained. A change to one belongs in the other, and a
// test compares them.
cbuffer Told : register(b0) {
    // For the passes before the last one: where to read, in pixels of `from`.
    float2 start;
    float2 way;
    float2 low;
    float2 high;
    float2 whole_from;
    int spread;
    int mask_count;
    // For the last one.
    float2 at;       // Of the glass, on what is drawn to.
    float2 half_size;
    float2 patch;
    float2 held;     // Sizes of the textures the patch and its small version are in.
    float2 held_small;
    float radius, bezel;
    float inner, pad, zoom, lip_inv;
    float3 tint;
    float tint_a;
    float sat, gain, bias, lip;
    float scale;
    int bezel_only;
    float margin;
    float unused_pad;
    // Active Nacho Smooth glass surfaces in monitor pixels: (left_safe, top_safe, right_safe, bottom_safe).
    float4 masks[24];
};
Texture2D<float4> from : register(t0);
Texture2D<float4> other : register(t1);
SamplerState even : register(s0);

float4 whole(uint id : SV_VertexID) : SV_Position {
    float2 t = float2((id << 1) & 2, id & 2);
    return float4(t * float2(2, -2) + float2(-1, 1), 0, 1);
}

// Push any sample coordinate inside Nacho Smooth's own glass surfaces out to the nearest
// unblocked desktop pixel outside the mask, preventing self-capture feedback.
float2 escape_masks(float2 p) {
    [loop] for (int pass_idx = 0; pass_idx < 2; pass_idx++) {
        bool moved = false;
        [loop] for (int i = 0; i < mask_count; i++) {
            float4 m = masks[i];
            if (p.x > m.x && p.x < m.z && p.y > m.y && p.y < m.w) {
                float dl = m.x >= low.x ? (p.x - m.x) : 1e9;
                float dr = m.z <= high.x ? (m.z - p.x) : 1e9;
                float dt = m.y >= low.y ? (p.y - m.y) : 1e9;
                float db = m.w <= high.y ? (m.w - p.y) : 1e9;
                float best = min(min(dl, dr), min(dt, db));
                if (best < 1e8) {
                    if (best == dl) p.x = m.x;
                    else if (best == dr) p.x = m.z;
                    else if (best == dt) p.y = m.y;
                    else p.y = m.w;
                    moved = true;
                }
            }
        }
        if (!moved) break;
    }
    return p;
}

float3 take(float2 p) {
    p = clamp(p, low, high);
    if (mask_count > 0) p = escape_masks(p);
    return from.SampleLevel(even, clamp(p, low, high) / whole_from, 0).rgb;
}
// Two box blurs of 2 * spread + 1 pixels, one after the other, are one with the weights of a triangle.
float4 blur(float4 pos : SV_Position) : SV_Target {
    float n = 2 * spread + 1;
    float3 sum = 0;
    [loop] for (int k = -2 * spread; k <= 2 * spread; k++) {
        sum += take(start + pos.xy + way * k) * (n - abs(k));
    }
    return float4(sum / (n * n), 1);
}
// Each of the four lies between four pixels.
float4 shrink(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy * 4;
    return float4((take(p + float2(-1, -1)) + take(p + float2(1, -1)) + take(p + float2(-1, 1)) + take(p + float2(1, 1))) / 4, 1);
}

float outside(float2 p, float r) {
    float2 q = abs(p) - half_size + r;
    return length(max(q, 0)) + min(max(q.x, q.y), 0) - r;
}
float3 behind(float2 p) {
    return from.SampleLevel(even, clamp(p, 0.5, patch - 0.5) / held, 0).rgb;
}
float3 beside(float2 p) {
    return other.SampleLevel(even, clamp(p / 4, 0.5, ceil(patch / 4) - 0.5) / held_small, 0).rgb;
}
float3 finish(float3 c) {
    float luma = dot(c, float3(0.2126, 0.7152, 0.0722));
    return saturate((luma + (c - luma) * sat) * gain + bias) * (1 - tint_a) + tint * tint_a;
}
float4 bend(float4 pos : SV_Position) : SV_Target {
    float2 g = pos.xy - at;
    float2 p = g - half_size;
    float2 b = g + pad - p * zoom;
    float depth = max(-outside(p, radius), 0);
    [branch] if (depth >= bezel) {
        if (bezel_only != 0) return float4(0, 0, 0, 0);
        return float4(saturate(finish(behind(b))), 1);
    }

    const float2 e = float2(0.75, 0);
    float2 n = float2(outside(p + e, inner) - outside(p - e, inner), outside(p + e.yx, inner) - outside(p - e.yx, inner));
    float len = length(n);
    n = len > 1e-5 ? n / max(len, 1e-5) : float2(0, -1);
    float om = 1 - max(depth, 0.35) / bezel;
    float q = max(1 - om * om * om * om, 1e-6);
    float rise = sqrt(sqrt(q));
    float slope = om * om * om / (rise * rise * rise) * 1.7;
    float cos1 = 1 / sqrt(1 + slope * slope);
    float sin1 = slope * cos1;
    float3 sin2 = sin1 / float3(1.46, 1.51, 1.56);
    float3 cos2 = sqrt(1 - sin2 * sin2);
    float3 m = (sin1 * cos2 - cos1 * sin2) / (cos1 * cos2 + sin1 * sin2) * (rise * 1.7 + 1) * bezel;
    float3 through;
    if (bezel_only != 0) {
        float2 edge_base = g + pad;
        float max_ext = max(pad - depth - margin, 0);
        float3 d_out = depth + margin + min(m * 0.55, max_ext);
        through = finish(float3(behind(edge_base + n * d_out.r).r, behind(edge_base + n * d_out.g).g, behind(edge_base + n * d_out.b).b));
    } else {
        through = finish(float3(behind(b - n * m.r).r, behind(b - n * m.g).g, behind(b - n * m.b).b));
    }

    float mirror = pow(max(1 - cos1, 1e-6), 1.6) * 0.9 * (1 - depth / bezel);
    float3 near = beside(b + n * ((8 + 30 * cos1) * scale + depth)) * 1.12;
    float light = dot(n, float2(-0.55, -0.835));
    float lit = max(light, 0);
    float left = max(-light, 0);
    float glint = (lit * lit * lit * 1.1 + left * left * left * 0.65 + 0.06) * exp(-depth * lip_inv) + om * om * lit * lit * 0.1;
    float3 color = saturate(through * (1 - mirror) + near * mirror + glint * lip);
    if (bezel_only != 0) {
        float t = saturate(1 - depth / bezel);
        float a = t * t * (3 - 2 * t);
        return float4(color * a, a);
    }
    return float4(color, 1);
}

// Leaves only the pixels outside Nacho Smooth's own glass surfaces that are not the same. They are counted.
void differ(float4 pos : SV_Position) {
    [loop] for (int i = 0; i < mask_count; i++) {
        float4 m = masks[i];
        if (pos.x > m.x && pos.x < m.z && pos.y > m.y && pos.y < m.w) discard;
    }
    int3 p = int3(pos.xy, 0);
    if (all(from.Load(p).rgb == other.Load(p).rgb)) discard;
}
