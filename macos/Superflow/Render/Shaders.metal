#include <metal_stdlib>
using namespace metal;

struct Uniforms {
    float4 resTime; // x, y = resolution in points; z = time in seconds; w = mode
    float4 progPtr; // x = progress; yz = pointer in points; w = reduce motion
};

struct VOut {
    float4 position [[position]];
    float2 point;
};

vertex VOut fullscreen_vertex(uint vid [[vertex_id]],
                              constant Uniforms &u [[buffer(0)]]) {
    float2 p = float2((vid == 1 || vid == 3) ? 1.0 : -1.0,
                      (vid >= 2) ? 1.0 : -1.0);
    VOut out;
    out.position = float4(p, 0.0, 1.0);
    // Flip Y so the fragment coordinate matches SwiftUI's top-left origin.
    out.point = float2((p.x * 0.5 + 0.5) * u.resTime.x,
                       (0.5 - p.y * 0.5) * u.resTime.y);
    return out;
}

constant float BAYER[16] = {0.0, 8.0, 2.0, 10.0,
                            12.0, 4.0, 14.0, 6.0,
                            3.0, 11.0, 1.0, 9.0,
                            15.0, 7.0, 13.0, 5.0};

inline float jsHash(int x, int y) {
    uint n = uint(x) * 374761393u + uint(y) * 668265263u;
    n = (n ^ (n >> 13)) * 1274126177u;
    return float(n ^ (n >> 16)) / 4294967296.0;
}

inline float bayerAt(int x, int y) {
    return BAYER[(y & 3) * 4 + (x & 3)] / 16.0;
}

fragment half4 superflow_fragment(VOut in [[stage_in]],
                                  constant Uniforms &u [[buffer(0)]],
                                  texture2d<float> sourceTex [[texture(0)]],
                                  texture2d<float> paletteTex [[texture(1)]],
                                  sampler nearest [[sampler(0)]]) {
    float2 res = u.resTime.xy;
    float t = u.resTime.z;
    int mode = int(u.resTime.w + 0.5);

    if (mode == 1) {
        // Download meter: 2pt cells, filled from the left, four dithered
        // leading columns, blue ramp. The surrounding surface is supplied by
        // SwiftUI so the inset shadow stays consistent with the rest of the UI.
        const float cell = 2.0;
        float cols = floor(res.x / cell);
        float rows = floor(res.y / cell);
        float2 p = in.point / cell;
        int cx = int(floor(p.x));
        int cy = int(floor(p.y));
        if (float(cx) >= cols || float(cy) >= rows || cx < 0 || cy < 0) discard_fragment();

        float progress = clamp(u.progPtr.x, 0.0, 1.0);
        float edge = floor(progress * cols);
        float3 tint = float3(0.0);
        bool filled = false;

        if (float(cx) < edge - 4.0) {
            filled = true;
            tint = paletteTex.sample(nearest, float2((6.0 + 0.5) / 10.0, 0.5)).rgb;
        } else if (float(cx) < edge) {
            int k = int(edge - 1.0 - float(cx));
            if (k < 0) k = 0;
            if (k > 3) k = 3;
            float density[4] = {0.14, 0.32, 0.55, 0.80};
            float h = jsHash(cx * 13 + 5, cy * 31 + 11);
            if (h < density[k]) {
                filled = true;
                float bias = float(k) * 0.08;
                float idx = clamp(6.0 + bias * 9.0, 0.0, 9.0);
                tint = paletteTex.sample(nearest, float2((idx + 0.5) / 10.0, 0.5)).rgb;
            }
        }

        if (!filled) discard_fragment();
        return half4(half3(tint), 1.0);
    }

    // Onboarding field: a one-to-one port of the dither reference. Ambient
    // cells, the source glyph, the travelling wave, sparkles, and the pointer
    // glow all resolve to a ten-step palette derived from Blue 650.
    float cell = clamp(round(min(res.x, res.y) / 100.0), 6.0, 12.0);
    float2 grid = ceil(res / cell);
    float2 c = floor(in.point / cell);
    int gx = int(c.x);
    int gy = int(c.y);

    float n = jsHash(gx, gy);
    float field = 0.5 + 0.5 * sin(c.x * 0.07 + c.y * 0.11);
    float b = bayerAt(gx, gy);
    float v = n * 0.55 + field * 0.25 + b * 0.20;
    float base = v < 0.46 ? 0.015 : (v < 0.78 ? 0.045 : 0.075);
    float kind = 0.0;
    float spark = 0.0;

    float scale = max(0.1, min(grid.x / 80.0, grid.y / 100.0) * 0.94);
    float ox = (grid.x - 80.0 * scale) * 0.5;
    float oy = (grid.y - 100.0 * scale) * 0.5;
    float2 s = floor((c - float2(ox, oy)) / scale);

    if (s.x >= 0.0 && s.y >= 0.0 && s.x < 80.0 && s.y < 100.0) {
        float4 src = sourceTex.sample(nearest, float2((s.x + 0.5) / 80.0, (s.y + 0.5) / 100.0));
        if (src.a > 0.5) {
            float value = 0.22 + src.r * 0.5 + src.g * 0.16;
            base = max(base, value);
            kind = 1.0;
            if (src.b > 0.1) {
                spark = src.b;
                base += 0.04;
            }
        }
    }

    float wave = 0.5 + 0.5 * sin((c.x * 0.33 + c.y * 0.52) * 0.18 - t * 1.35);
    float value = base + wave * 0.13;
    if (kind > 0.5) value += wave * 0.07;

    if (spark > 0.5) {
        float pulse = sin(t * 1.3888889 + c.x * 1.7) * sin(t * 0.8064516 + c.y * 2.3);
        if (pulse > 0.72) value += 0.24;
    }

    if (u.progPtr.y > -50.0) {
        float2 pointer = u.progPtr.yz / cell;
        float2 d = c - pointer;
        float d2 = dot(d, d);
        if (d2 < 150.0) value += (1.0 - d2 / 150.0) * 0.16;
    }

    float levels = 9.0;
    float q = clamp(floor(value * levels + b), 0.0, levels);
    float3 col = paletteTex.sample(nearest, float2((q + 0.5) / 10.0, 0.5)).rgb;
    return half4(half3(col), 1.0);
}
