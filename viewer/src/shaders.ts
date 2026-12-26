// The shaders of the drawing, plain GLSL for WebGL2. One world unit is a third of a bench; y is up.

/** The width of one step of the floor. */
export const STEP = 0.56;

/** What a box's `kind` says about its light: the pattern, and whether its sides are lit too. */
export const TOP = { plain: 1, hatched: 2, dotted: 3, crossed: 4, framed: 5, slatted: 6 } as const;
export const ALL = { plain: 11, hatched: 12, dotted: 13, crossed: 14, framed: 15, slatted: 16 } as const;

const PRECISION = 'precision highp float;\n';
/** The isometric view: how far x and z move a point to the side and down, and y up. */
export const SIDE = Math.SQRT1_2;
export const DOWN = 0.40824829;
export const UP = 0.81649658;
const VIEW = `const float SIDE = ${SIDE.toFixed(8)}, DOWN = ${DOWN.toFixed(8)}, UP = ${UP.toFixed(8)};\n`;

const boxVertex = `${PRECISION}${VIEW}
in vec3 corner;
in float face;       // 0 top, 1 front, 2 side
in vec4 origin;      // x, y, z, kind
in vec3 size;
in vec4 edge, light;
uniform vec4 camera; // middle of the picture, and its scale
out vec2 onFace, onFloor;
flat out vec2 faceSize, kind;
flat out vec4 edgeColour, lightColour;
void main() {
  vec3 q = corner * size;
  faceSize = face < .5 ? size.xz : face < 1.5 ? size.xy : size.zy;
  onFace = face < .5 ? q.xz : face < 1.5 ? q.xy : q.zy;
  onFace += face < .5 ? faceSize * .5 : vec2(faceSize.x * .5, 0.);
  edgeColour = edge;
  lightColour = light;
  kind = vec2(face, origin.w);
  vec3 w = q + origin.xyz;
  onFloor = w.xz;
  gl_Position = vec4(((w.x - w.z) * SIDE - camera.x) * camera.z,
                     (w.y * UP - (w.x + w.z) * DOWN - camera.y) * camera.w,
                     -(w.x + w.y + w.z) / depthRange, 1.);
}`;

const boxFragment = `${PRECISION}
in vec2 onFace, onFloor;
flat in vec2 faceSize, kind;
flat in vec4 edgeColour, lightColour;
uniform vec3 top, front, side;
uniform float hairline, glowPass;
out vec4 colour;
void main() {
  float allFaces = step(9.5, kind.y), pattern = kind.y - allFaces * 10., mask = 1.;
  if (pattern > 1.5 && pattern < 2.5) {
    mask = smoothstep(.42, .5, abs(fract((onFloor.x + onFloor.y) * 1.7) - .5) * 2.);
  } else if (pattern > 2.5 && pattern < 3.5) {
    vec2 h = abs(fract(onFloor * 2.6) - .5);
    mask = 1. - smoothstep(.2, .27, max(h.x, h.y));
  } else if (pattern > 5.5) {
    mask = 1. - smoothstep(.44, .56, fract(onFace.y / faceSize.y * 2.5 + .001));
  } else if (pattern > 4.5) {
    vec2 u = min(onFace, faceSize - onFace);
    mask = 1. - smoothstep(.2, .26, min(u.x, u.y));
  } else if (pattern > 3.5) {
    vec2 u = onFace / faceSize;
    mask = smoothstep(.07, .1, min(abs(u.x - u.y), abs(u.x + u.y - 1.)));
  }
  float shade = kind.x < .5 ? 1. : allFaces * (kind.x < 1.5 ? .72 : .5);
  float lit = lightColour.a * mask * shade;
  if (glowPass > .5) { colour = vec4(lightColour.rgb * lit * lit, 1.); return; }
  vec3 c = mix(kind.x < .5 ? top : kind.x < 1.5 ? front : side, lightColour.rgb, lit);
  vec2 perPixel = max(fwidth(onFace), 1e-5), pixels = faceSize / perPixel;
  vec2 d = min(onFace, faceSize - onFace) / perPixel;
  float line = (1. - smoothstep(hairline - .5, hairline + .5, min(d.x, d.y))) * smoothstep(1.5, 5., min(pixels.x, pixels.y));
  colour = vec4(mix(c, edgeColour.rgb, line * edgeColour.a), 1.);
}`;

// A shape of a person's own (shapes.ts). What a motion does is one of its `kinds`: 0 slides, 1 to 3 turn around an axis,
// 4 grows. Its way is how far it slides, or a place, and the angle or the size at the start. Units do not move.
const shapeVertex = `${PRECISION}${VIEW}
in vec3 corner, normal;
in vec4 inside;      // how far from up to four edges, as a part of the farthest corner
in vec4 look;        // tone, share of the light, what the light follows, and 1 for glass or 2 for mesh
in vec3 moves;       // the motions that it follows, one after the other, or -1
in vec4 origin;      // x, y, z, and how far it has risen
in vec4 edge, light;
#ifdef STATION
in vec4 out1, out2;  // how far out each motion is
in vec4 glow1, glow2; // how bright what shines with each motion is
in vec4 state;       // the light of a signal lamp
uniform float kinds[8];
uniform vec4 ways[8];
#endif
uniform vec4 camera;
out vec3 facing, onPart;
out vec4 toEdge;
flat out vec3 tone;
flat out vec4 edgeColour, lightColour;
vec3 turned(vec3 p, float axis, float angle) {
  float c = cos(angle), s = sin(angle);
  if (axis < 1.5) return vec3(p.x, p.y * c + p.z * s, p.z * c - p.y * s);
  if (axis < 2.5) return vec3(p.x * c + p.y * s, p.y * c - p.x * s, p.z);
  return vec3(p.x * c - p.z * s, p.y, p.z * c + p.x * s);
}
void main() {
  vec3 p = corner;
  facing = normal;
  onPart = corner;
  toEdge = inside;
  tone = look.xyw;
  edgeColour = edge;
  lightColour = light;
#ifdef STATION
  for (int joint = 0; joint < 3; joint++) {
    int i = int(moves[joint]);
    if (i < 0) break;
    float far = i < 4 ? out1[i] : out2[i - 4], kind = kinds[i];
    vec4 way = ways[i];
    if (kind < .5) p += way.xyz * far;
    else if (kind > 3.5) p = way.xyz + (p - way.xyz) * mix(way.w, 1., far);
    else {
      p = way.xyz + turned(p - way.xyz, kind, way.w * far);
      facing = turned(facing, kind, way.w * far);
    }
  }
  int follows = int(look.z);
  if (follows >= 0) lightColour.a = follows < 4 ? glow1[follows] : glow2[follows - 4];
  else if (follows == -2) lightColour = state;
#endif
  vec3 w = vec3(p.x, p.y * origin.w, p.z) + origin.xyz;
  gl_Position = vec4(((w.x - w.z) * SIDE - camera.x) * camera.z,
                     (w.y * UP - (w.x + w.z) * DOWN - camera.y) * camera.w,
                     -(w.x + w.y + w.z) / depthRange, 1.);
}`;

const shapeFragment = `${PRECISION}
in vec3 facing, onPart;
in vec4 toEdge;
flat in vec3 tone;
flat in vec4 edgeColour, lightColour;
uniform vec3 top, front, side, ink;
uniform float hairline, glowPass;
out vec4 colour;
float drawn(float away) { return 1. - smoothstep(hairline - .5, hairline + .5, away); }
void main() {
  vec4 perPixel = max(fwidth(toEdge), 1e-6), away = toEdge / perPixel;
  vec4 lines = (1. - smoothstep(hairline - .5, hairline + .5, away)) * smoothstep(1.5, 5., 1. / perPixel);
  float line = max(max(lines.x, lines.y), max(lines.z, lines.w)), lit = lightColour.a * tone.y;
  // What looks up, to the front and to the side has the look of a box there, and what is between them one between.
  vec3 m = max(facing, 0.);
  m *= m;
  m /= max(m.x + m.y + m.z, 1e-4);
  // The rim of what is round is where it turns away.
  float turn = dot(facing, vec3(.57735027)), each = max(fwidth(turn), 1e-6);
  float rim = drawn(turn / each) * smoothstep(1.5, 5., 15. / each);
  vec2 on = m.y > .5 ? onPart.xz : m.z > .5 ? onPart.xy : onPart.zy, across = max(fwidth(on), 1e-6);
  if (tone.z > .5) {
    // One looks through glass and mesh: nothing is drawn but their edges and a few lines on them.
    float within;
    if (tone.z < 1.5) {
      float slant = (on.x + on.y) * .6, wide = max(fwidth(slant), 1e-6), at = fract(slant);
      // From so far away that the two would run together, there are none.
      within = drawn(min(abs(at - .42), abs(at - .5)) / wide) * .4 * smoothstep(1.5, 3.5, .08 / wide);
    } else {
      // Its wires are never nearer to each other than a few pixels.
      vec2 pitch = .16 * exp2(ceil(max(log2(across * 5. / .16), 0.)));
      vec2 wire = (.5 - abs(fract(on / pitch) - .5)) * pitch / across;
      within = drawn(min(wire.x, wire.y)) * .5;
    }
    float all = max(max(line, rim), within);
    if (all < .2) discard;
    vec3 seen = mix(mix(front, edgeColour.rgb, all * edgeColour.a), lightColour.rgb, lit * all);
    colour = glowPass > .5 ? vec4(lightColour.rgb * lit * lit * all, 1.) : vec4(seen, 1.);
    return;
  }
  lit *= dot(m, vec3(.5, 1., .72));
  if (glowPass > .5) { colour = vec4(lightColour.rgb * lit * lit, 1.); return; }
  vec3 c = mix(m.x * side + m.y * top + m.z * front, ink, tone.x * dot(m, vec3(.55, 1., .75)));
  c = mix(c, lightColour.rgb, lit);
  colour = vec4(mix(c, edgeColour.rgb, max(line, rim) * edgeColour.a), 1.);
}`;

const beamFragment = `${PRECISION}
flat in vec4 lightColour;
uniform float glowPass;
out vec4 colour;
void main() { colour = vec4(lightColour.rgb * lightColour.a * (glowPass > .5 ? .6 : 1.), 1.); }`;

const floorVertex = `${PRECISION}${VIEW}
in vec2 corner;
uniform vec4 camera;
out vec2 world;
void main() {
  vec2 s = corner / camera.zw + camera.xy;
  float a = s.x / SIDE, b = -s.y / DOWN;
  world = vec2(a + b, b - a) * .5;
  gl_Position = vec4(corner, 0., 1.);
}`;

const floorFragment = `${PRECISION}const float STEP = ${String(STEP)};
in vec2 world;
uniform sampler2D floorLight;
uniform vec3 ground, ink, acid;
uniform vec4 lightMap;  // where the light on the floor begins, and its size
uniform vec4 middle;    // of the line, and its size
uniform vec4 selected;  // the ring around what is selected: middle and half size
uniform vec3 options;   // faint light of the floor, strength of the ring, outline of the ring
out vec4 colour;
void main() {
  vec2 g = world / STEP, id = floor(g) + .5, f = abs(fract(g) - .5), w = fwidth(g);
  float inside = (1. - smoothstep(.42 - w.x, .42 + w.x, f.x)) * (1. - smoothstep(.42 - w.y, .42 + w.y, f.y));
  inside = mix(inside, .7, smoothstep(.2, .45, max(w.x, w.y)));
  vec2 c = id * STEP, q = (c - middle.xy) / middle.zw, u = (c - lightMap.xy) / lightMap.zw;
  float base = options.x * exp(-dot(q, q));
  vec4 l = all(greaterThan(u, vec2(0.))) && all(lessThan(u, vec2(1.))) ? texture(floorLight, u) : vec4(0.);
  float a = l.a + base;
  vec3 lit = (l.rgb + ink * base) / max(a, 1e-4), r = mix(ground, lit, min(a, .85) * inside);
  vec2 s = abs(c - selected.xy) - selected.zw;
  float ring = max(s.x, s.y);
  if (options.y > 0. && ring < 0. && ring > -STEP) {
    r = mix(r, acid, inside * options.y);
    if (options.z > .5) r = mix(r, ink, step(.33, max(f.x, f.y)) * inside);
  }
  colour = vec4(r, 1.);
}`;

// The light on the floor: one pixel for each step of it, one small square for each light.
const lampVertex = `${PRECISION}
in vec2 corner;
in vec4 origin;  // x, z, reach, radius of the ring of a new breakdown
in vec4 light;
uniform vec4 lightMap;
flat out vec4 lamp, lightColour;
out vec2 away;
void main() {
  lamp = origin;
  lightColour = light;
  away = corner * (origin.w > 0. ? origin.w + 3. : 2.4 * sqrt(origin.z));
  gl_Position = vec4((origin.xy + away - lightMap.xy) / lightMap.zw * 2. - 1., 0., 1.);
}`;

const lampFragment = `${PRECISION}
flat in vec4 lamp, lightColour;
in vec2 away;
out vec4 colour;
void main() {
  float r = length(away), a = lightColour.a * exp(-r * r / lamp.z);
  if (lamp.w > 0.) a += max(0., 1. - lamp.w / 16.) * .8 * exp(-pow(r - lamp.w, 2.) * 1.6);
  colour = vec4(lightColour.rgb * a, a);
}`;

const pictureVertex = `${PRECISION}
in vec2 corner;
out vec2 uv;
void main() { uv = corner * .5 + .5; gl_Position = vec4(corner, 0., 1.); }`;

const picture = `${PRECISION}
in vec2 uv;
uniform sampler2D first, second;
uniform vec2 pixel;
out vec4 colour;
vec4 near(vec2 d) { return texture(first, uv + d * pixel); }
`;

const smaller = `${picture}
void main() {
  colour = (near(vec2(0.)) * 4. + near(vec2(1., 1.)) + near(vec2(-1., -1.)) + near(vec2(1., -1.)) + near(vec2(-1., 1.))) / 8.;
}`;

const larger = `${picture}
void main() {
  vec4 wide = near(vec2(-2., 0.)) + near(vec2(2., 0.)) + near(vec2(0., 2.)) + near(vec2(0., -2.));
  vec4 close = near(vec2(1., 1.)) + near(vec2(-1., 1.)) + near(vec2(1., -1.)) + near(vec2(-1., -1.));
  colour = .62 * (wide + 2. * close) / 12. + .5 * texture(second, uv);
}`;

const halo = `${picture}
void main() { colour = vec4(texture(first, uv).rgb * .62 + texture(second, uv).rgb * .12, 0.); }`;

/** `depthRange` is set for the drawing: far more than its size, so that nothing is cut off. */
export const box = { vertex: boxVertex, fragment: boxFragment };
export const shape = { vertex: shapeVertex, fragment: shapeFragment };
export const beam = { vertex: boxVertex, fragment: beamFragment };
export const floor = { vertex: floorVertex, fragment: floorFragment };
export const lamp = { vertex: lampVertex, fragment: lampFragment };
export const shrink = { vertex: pictureVertex, fragment: smaller };
export const grow = { vertex: pictureVertex, fragment: larger };
export const addHalo = { vertex: pictureVertex, fragment: halo };
