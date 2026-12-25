// Vinyl. A flat grid is bent by deform(), then lit like a thin glossy sheet.

cbuffer C : register(b0) {
    float4 screen;  // width, height, origin x, origin y
    float4 pose;    // x, y, cos, sin
    float4 size;    // width, height, lift, border
    float4 peel;    // direction x, y, fold line position, radius
    float4 peel2;   // mix, curl angle, squash, how far it's rolled up
    float4 bend;    // x, y, ripple height, ripple phase
    float4 grab;    // x, y, where the roll has got to, seed
    float4 look;    // bubbles, wear, opacity, gloss
    float4 misc;    // pass, time, how big it is (1 = as cut), shine
    float4 now_;    // width, height, how far it has changed (1 = done)
    float4 was_;    // width, height, centre x, y of what it's changing from
};
Texture2D picture : register(t0);
Texture2D field : register(t1);
Texture2D old_picture : register(t2);
Texture2D old_field : register(t3);
SamplerState smp : register(s0);

#define PASS_SHADOW 0
#define PASS_BODY 1
#define PASS_GHOST 2
#define PASS_FLAP_SHADOW 3

static const float3 LIGHT = normalize(float3(-0.42, -0.60, 0.68));
static const float PERSPECTIVE = 1500.0;

float hash(float2 p) {
    p = frac(p * float2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return frac(p.x * p.y);
}
float noise(float2 p) {
    float2 i = floor(p), f = frac(p);
    f = f * f * (3 - 2 * f);
    return lerp(lerp(hash(i), hash(i + float2(1, 0)), f.x),
                lerp(hash(i + float2(0, 1)), hash(i + 1), f.x), f.y);
}

float3 in_air(float2 p) {
    float2 q = p - grab.xy;
    float3 r = float3(p, size.z);
    float k = length(bend.xy);
    if (k > 1e-6) {
        // The trailing side bends up along an arc, so its length stays true.
        float2 dir = bend.xy / k;
        float t = dot(q, dir);
        float kk = t > 0 ? k : k * 0.3;
        float u = abs(t);
        float a = min(u * kk, 1.35);
        float rest = u - a / kk;
        float along = sin(a) / kk + cos(a) * rest;
        float up = (1 - cos(a)) / kk + sin(a) * rest;
        r.xy += dir * (sign(t) * along - t);
        r.z += up;
        float reach = smoothstep(10, 170, length(q));
        r.z += bend.z * sin(t * 0.034 - bend.w) * reach;
        r.z += bend.z * 0.35 * sin(dot(q, float2(-dir.y, dir.x)) * 0.05 + bend.w * 0.7) * reach;
    }
    // Held by a finger: the rest hangs a touch lower.
    r.z -= min(dot(q, q) * 0.00022, size.z * 0.55);
    r.z = max(r.z, 0);
    return r;
}

float3 peeled(float2 p) {
    float s = dot(p, peel.xy);
    float u = peel.z - s;
    if (u <= 0) return float3(p, size.z);
    float R = peel.w;
    float a = min(u / R, peel2.y);
    float rest = u - a * R;
    float s2 = peel.z - R * sin(a) - cos(a) * rest;
    return float3(p + peel.xy * (s2 - s), size.z + R * (1 - cos(a)) + sin(a) * rest);
}

static const float2 ROLL_DIR = float2(-0.9578, -0.2873);

float3 deform(float2 p) {
    // Everything the roll has passed is wound around it, a bit tighter each turn.
    float u = peel2.w > 0 ? max(grab.z - dot(p, ROLL_DIR), 0) : 0;
    float2 q = p + ROLL_DIR * u;
    float3 r = lerp(in_air(q), peeled(q), peel2.x);
    r.xy *= 1 + peel2.z * float2(0.05, 0.05);
    if (u > 0) {
        float R = clamp(min(now_.x, now_.y) * 0.075, 7, 15);
        float a = u / R;
        float tight = R * max(1 - a * 0.011, 0.4);
        r.xy -= ROLL_DIR * tight * sin(a);
        r.z += R - tight * cos(a);
    }
    return r;
}

struct VO {
    float4 pos : SV_Position;
    float2 local : TEXCOORD1;
    float3 n : TEXCOORD2;
    float3 world : TEXCOORD3;
};

float2 turn(float2 p) { return float2(p.x * pose.z - p.y * pose.w, p.x * pose.w + p.y * pose.z); }

VO vs(float2 g : POSITION) {
    VO o;
    float2 p = (g - 0.5) * size.xy;
    o.local = p;
    float3 r = misc.x == PASS_GHOST ? float3(p, 0) : deform(p);
    float3 dx = deform(p + float2(1.5, 0)) - deform(p - float2(1.5, 0));
    float3 dy = deform(p + float2(0, 1.5)) - deform(p - float2(0, 1.5));
    float3 n = normalize(cross(dx, dy) + float3(0, 0, 1e-5));
    o.n = float3(turn(n.xy), n.z);
    r *= misc.z;
    r.xy = turn(r.xy);
    float2 at;
    if (misc.x == PASS_SHADOW || misc.x == PASS_FLAP_SHADOW) {
        // Light comes from the top left, so height pushes the shadow away.
        float h = 130 * (1 - exp(-r.z / 130));
        at = pose.xy + r.xy + float2(0.30, 0.52) * h + float2(0.6, 1.4);
    } else {
        at = pose.xy + r.xy * (1 + r.z / PERSPECTIVE) - float2(0, r.z * 0.10);
    }
    o.world = float3(at, r.z);
    float2 c = (at - screen.zw) / screen.xy * 2 - 1;
    o.pos = float4(c.x, -c.y, saturate(0.5 - r.z / 4000), 1);
    return o;
}

// Distance to the cut line, also past the edge of the picture.
float layer(Texture2D f, float2 p, float2 wh) {
    return f.Sample(smp, p / wh + 0.5).r * 256 + length(max(abs(p) - 0.5 * wh, 0));
}
float dist(float2 p) {
    float d = layer(field, p, now_.xy);
    if (now_.z >= 1) return d;
    float t = now_.z;
    return lerp(layer(old_field, p - was_.zw, was_.xy), d, t * t * (3 - 2 * t));
}
float3 printed(float2 p) {
    float3 c = picture.Sample(smp, p / now_.xy + 0.5).rgb;
    if (now_.z >= 1) return c;
    return lerp(old_picture.Sample(smp, (p - was_.zw) / was_.xy + 0.5).rgb, c, smoothstep(0.1, 0.65, now_.z));
}

float4 ps(VO i, bool front : SV_IsFrontFace) : SV_Target {
    float d = dist(i.local);
    float border = size.w;

    if (misc.x == PASS_SHADOW || misc.x == PASS_FLAP_SHADOW) {
        float soft = min(2.2 + i.world.z * 0.30, 40) / misc.z;
        float a = 1 - smoothstep(border - soft, border + soft, d);
        a *= misc.x == PASS_FLAP_SHADOW ? 0.20 : 0.40;
        a *= 1 / (1 + i.world.z / 85);
        return float4(0.02 * a, 0.01 * a, 0.03 * a, a) * look.z;
    }
    if (misc.x == PASS_GHOST) {
        // What's left behind: a faint cut line.
        // Mid grey, so it shows on light and dark pages alike.
        float a = saturate(1.4 - abs(d)) * 0.5 * look.z * look.z;
        return float4((0.55 * a).xxx, a);
    }

    float px = max(length(float2(ddx(d), ddy(d))), 0.35);
    float cover = saturate(0.5 - (d - border) / px);
    clip(cover - 0.004);

    float3 n = normalize(i.n);
    if (peel2.w > 0.002) {
        // Per pixel, or a tight roll shows the grid it's made of.
        float3 fx = deform(i.local + float2(0.7, 0)) - deform(i.local - float2(0.7, 0));
        float3 fy = deform(i.local + float2(0, 0.7)) - deform(i.local - float2(0, 0.7));
        float3 f = normalize(cross(fx, fy) + float3(0, 0, 1e-5));
        n = float3(turn(f.xy), f.z);
    }
    bool back = !front;
    if (back) n = -n;

    float3 col;
    float gloss;
    if (!back) {
        float inside = saturate(0.5 - d / px);
        float3 pic = printed(i.local);
        col = lerp(float3(0.985, 0.985, 0.98), pic, inside);
        // The printed picture sits a hair below the clear edge.
        col *= 1 - 0.07 * saturate(1 - abs(d - 0.8) / 1.2);

        // Thickness: light catches the top left edge, the far edge goes dark.
        float2 slope = float2(dist(i.local + float2(1.5, 0)) - dist(i.local - float2(1.5, 0)),
                              dist(i.local + float2(0, 1.5)) - dist(i.local - float2(0, 1.5))) / 3;
        slope = turn(slope);
        float rim = saturate(1 - (border - d) / 2.4);
        n = normalize(n + float3(slope * rim * 0.75, 0));

        // Handling wears the border thin in places.
        float scuff = noise(i.local * 0.35 + grab.w) * noise(i.local * 0.09 + 4);
        float worn = look.y * smoothstep(0.30, 0.55, scuff) * smoothstep(border - 7, border, d);
        col = lerp(col, float3(0.80, 0.78, 0.74), worn * 0.8);

        // Trapped air: little domes that shrink away after it lands.
        if (look.x > 0) {
            float2 cell = floor(i.local / 34);
            float2 best = 0;
            [unroll] for (int y = -1; y <= 1; y++) [unroll] for (int x = -1; x <= 1; x++) {
                float2 id = cell + float2(x, y);
                float r = hash(id + grab.w);
                if (r > 0.68) {
                    float2 c = (id + 0.25 + 0.5 * float2(hash(id + 7.1), hash(id + 3.7))) * 34;
                    float life = saturate(look.x * 1.7 - (1 - r) * 1.4);
                    float R = (5 + 13 * hash(id + 1.9)) * sqrt(life);
                    float2 v = i.local - c; float l = length(v);
                    // Steepest halfway out, flat on top and at the rim.
                    float dome = saturate(1 - l / max(R, 0.01));
                    best += v / max(l, 0.01) * dome * (1 - dome) * 4 * life;
                }
            }
            n = normalize(n + float3(turn(best) * 0.17, 0));
        }
        gloss = 1;
    } else {
        // Backing paper with a faint printed grid.
        col = float3(0.925, 0.905, 0.86);
        float2 q = float2(i.local.x + i.local.y, i.local.x - i.local.y) / 26;
        float2 gl = abs(frac(q) - 0.5);
        col -= 0.055 * saturate(1 - (0.5 - max(gl.x, gl.y)) * 26);
        col += (hash(floor(i.local * 1.3)) - 0.5) * 0.018;
        gloss = 0.22;
    }

    // Light it, relative to lying flat, so a resting sticker keeps its colours.
    float lit = dot(n, LIGHT) - LIGHT.z;
    // Eases off both ways: room light fills the dark side, nothing blows out.
    col *= lit < 0 ? 1 - 0.40 * (1 - exp(lit * 1.7)) : 1 + 0.08 * (1 - exp(-lit * 2.5));

    float3 h = normalize(LIGHT + float3(0, 0, 1));
    float tilt = saturate(1 - n.z);
    float spec = pow(saturate(dot(n, h)), 48) * 0.26 * smoothstep(0.004, 0.09, tilt);
    // A soft window reflection that slides as the sticker moves and bends.
    float slide = dot(i.world.xy, float2(0.8, 0.6)) / 620 + dot(n.xy, float2(1.5, 1.2)) + 0.13;
    float w = abs(frac(slide) - 0.5) * 2;
    float window = smoothstep(0.64, 0.84, w) * 0.6 + smoothstep(0.56, 0.60, w) * (1 - smoothstep(0.62, 0.66, w)) * 0.4;
    spec += window * look.w * (0.35 + saturate(n.z) * 0.65);
    col = col + (1 - col) * saturate(spec * gloss);

    // Light slides across it once when it's fresh, and again and again while
    // the agent is thinking. A wide soft band with a thin bright one behind.
    if (misc.w > 0 && !back) {
        float at = dot(i.local, float2(0.86, 0.5)) / (0.5 * dot(now_.xy, float2(0.86, 0.5)));
        float x = at - lerp(1.6, -1.6, misc.w);
        float band = exp(-x * x / 0.07) * 0.34 + exp(-(x + 0.52) * (x + 0.52) / 0.004) * 0.22;
        col += (1 - col) * band;
        // White on white shows nothing, so the edge dims a touch instead.
        col *= 1 - band * 0.16 * saturate(d / 2);
    }

    float a = cover * look.z;
    return float4(saturate(col) * a, a);
}

// ---- The frozen screen --------------------------------------------------------

struct PO { float4 pos : SV_Position; };

PO page_vs(uint id : SV_VertexID) {
    PO o;
    o.pos = float4(id == 1 ? 3 : -1, id == 2 ? -3 : 1, 0, 1);
    return o;
}

float4 page_ps(PO i) : SV_Target {
    float2 p = i.pos.xy;
    float g = look.z, age = pose.z, k = pose.w;
    // One ripple runs out from the cursor and bends the page as it passes.
    float2 v = p + screen.zw - pose.xy;
    float d = length(v);
    float x = (d - age * 2300 * k) / (120 * k);
    float ring = exp(-x * x) * exp(-age * 3.4) * saturate(age * 14);
    float2 q = p - v / max(d, 1) * ring * x * 15 * k;
    float3 col = picture.Sample(smp, q / screen.xy).rgb;
    // Dim enough that the white line stands out on a white page.
    col *= 1 - 0.24 * g;
    // The front of the ripple catches the light, the back is in its own shade.
    col *= 1 + ring * (x < 0 ? 0.20 : 0.34) * -clamp(x * 1.6, -1, 1);
    col += ring * 0.05;
    return float4(saturate(col) * g, g);
}

// ---- The line you draw ----------------------------------------------------------------------

struct LI { float2 pos : POSITION; float4 col : COLOR; float4 info : TEXCOORD; };
struct LO { float4 pos : SV_Position; float4 col : COLOR; float4 info : TEXCOORD; };

LO line_vs(LI i) {
    LO o;
    float2 c = (i.pos - screen.zw) / screen.xy * 2 - 1;
    o.pos = float4(c.x, -c.y, 0, 1);
    o.col = i.col;
    o.info = i.info;
    return o;
}

// info: offset from the centre (x, y), half width, how far the shadow reaches.
// The line is a strip of white vinyl: the edge of the sticker you're cutting.
float4 line_ps(LO i) : SV_Target {
    float d = length(i.info.xy);
    float core = saturate(i.info.z + 0.5 - d);
    float far = saturate((d - i.info.z) / (i.info.w - i.info.z));
    float shade = pow(1 - far, 2.2) * 0.46;
    // Rounded over a little at the sides, so it reads as something solid.
    float3 c = 0.985 - 0.13 * smoothstep(0.55, 1.0, d / i.info.z);
    float a = max(core, shade * (1 - core));
    return float4(c * core, a) * i.col.a;
}

// Our own mouse pointer, exactly as big as its picture.
struct AO { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
AO arrow_vs(uint id : SV_VertexID) {
    float2 uv = float2(id == 1 || id == 2 || id == 4, id == 2 || id == 4 || id == 5);
    float2 p = (pose.xy + uv * pose.zw) / screen.xy;
    AO o;
    o.pos = float4(p.x * 2 - 1, 1 - p.y * 2, 0, 1);
    o.uv = uv;
    return o;
}

float4 arrow_ps(AO i) : SV_Target {
    return picture.Sample(smp, i.uv);
}
