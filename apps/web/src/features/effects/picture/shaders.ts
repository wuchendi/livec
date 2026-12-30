/** Textures hold the top row first, so only the canvas has to be flipped. */
export const VERTEX = `#version 300 es
uniform float flip;
out vec2 uv;
void main() {
  uv = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  gl_Position = vec4((uv * 2. - 1.) * vec2(1., flip), 0., 1.);
}`

const HEAD = `#version 300 es
precision highp float;
in vec2 uv;
out vec4 result;
uniform sampler2D source;`

/** Blurs in one direction and keeps edges: neighbours of another colour count less, on dark skin as on light skin. */
export const SOFTEN = `${HEAD}
uniform vec2 stride;
void main() {
  vec3 color = texture(source, uv).rgb, sum = color;
  float total = 1., luma = dot(color, vec3(.299, .587, .114));
  float tolerance = .033 * luma * luma + .0002;
  for (int i = -6; i <= 6; i++) {
    if (i == 0) continue;
    vec3 near = texture(source, uv + stride * float(i)).rgb, off = near - color;
    float weight = exp(-float(i * i) / 18.) * exp(-dot(off, off) / tolerance);
    sum += near * weight;
    total += weight;
  }
  result = vec4(sum / total, 1.);
}`

/** Leaves out the person, so that the blur gets no halo. Alpha says how much of the room is left. */
export const CUT = `${HEAD}
uniform sampler2D mask;
void main() {
  float room = 1. - smoothstep(.2, .6, texture(mask, uv).r);
  result = vec4(texture(source, uv).rgb * room, room);
}`

export const BLUR = `${HEAD}
uniform vec2 stride;
const float WEIGHTS[5] = float[](.2, .17, .12, .07, .04);
void main() {
  result = texture(source, uv) * WEIGHTS[0];
  for (int i = 1; i < 5; i++)
    result += WEIGHTS[i] * (texture(source, uv + stride * float(i))
      + texture(source, uv - stride * float(i)));
}`

/** Skin is told by its colour relative to its brightness, because light and dark skin differ in brightness but hardly in hue. */
export const FINISH = `${HEAD}
uniform sampler2D soft, mask, room, image;
uniform float smoothing, brightening, strength;
/** None, blur, gradient, image. */
uniform float background;
/** Warmth, saturation, contrast, fading. */
uniform vec4 look;
uniform vec2 cover;
const vec3 LUMA = vec3(.299, .587, .114);
float skin(vec3 color) {
  float luma = dot(color, LUMA);
  float red = (color.r - luma) / (luma + .02), blue = (luma - color.b) / (luma + .02);
  float size = length(vec2(red, blue)), tilt = (red - blue) / max(red + blue, .001);
  return step(0., red) * step(0., blue)
    * smoothstep(.06, .13, size) * (1. - smoothstep(.65, .9, size))
    * (1. - smoothstep(.24, .42, abs(tilt - .02)));
}
void main() {
  vec3 color = texture(source, uv).rgb, even = texture(soft, uv).rgb;
  float amount = skin(even);
  color = mix(color, even + (color - even) * .2, smoothing * amount);
  color = mix(color, log(color * 2. + 1.) / log(3.), brightening * (.25 + .75 * amount) * .7);
  if (background > .5) {
    vec3 behind;
    if (background < 1.5) {
      vec4 blurred = texture(room, uv);
      behind = blurred.a > .02 ? blurred.rgb / blurred.a : color;
    } else if (background < 2.5) behind = mix(vec3(.95, .94, .97), vec3(.8, .85, .92), uv.y);
    else behind = texture(image, (uv - .5) * cover + .5).rgb;
    color = mix(behind, color, smoothstep(.35, .7, texture(mask, uv).r));
  }
  vec3 graded = color + vec3(look.x, 0., -look.x);
  graded = mix(vec3(dot(graded, LUMA)), graded, look.y);
  graded = (graded - .5) * look.z + .5;
  graded = mix(graded, graded * .88 + .08, look.w);
  result = vec4(clamp(mix(color, graded, strength), 0., 1.), 1.);
}`
