function post(t, e) {
  self.postMessage({ type: t, payload: e });
}
function workerLog() {
  try {
    post("vibe-animation-worker-log", Array.from(arguments));
  } catch {}
}
function clamp01(t) {
  return Math.max(0, Math.min(1, t));
}
function clamp(t, e, i) {
  return Math.max(e, Math.min(i, t));
}
function degHue(t) {
  return ((t % 360) + 360) % 360;
}
function randInt(t, e) {
  return Math.floor(Math.random() * (Math.floor(e) - t + 1)) + t;
}
function hslToRgb(t, e, i) {
  const n = (1 - Math.abs(2 * i - 1)) * e,
    a = (t / 60) % 6,
    o = n * (1 - Math.abs((a % 2) - 1));
  let s = 0,
    r = 0,
    l = 0;
  0 <= a && a < 1
    ? ((s = n), (r = o), (l = 0))
    : 1 <= a && a < 2
      ? ((s = o), (r = n), (l = 0))
      : 2 <= a && a < 3
        ? ((s = 0), (r = n), (l = o))
        : 3 <= a && a < 4
          ? ((s = 0), (r = o), (l = n))
          : 4 <= a && a < 5
            ? ((s = o), (r = 0), (l = n))
            : 5 <= a && a < 6 && ((s = n), (r = 0), (l = o));
  const h = i - n / 2;
  return [s + h, r + h, l + h];
}
function flatten3(t) {
  const e = new Float32Array(3 * t.length);
  let i = 0;
  for (const n of t) ((e[i++] = n[0]), (e[i++] = n[1]), (e[i++] = n[2]));
  return e;
}
function approxEqual(t, e, i) {
  return Math.abs(t - e) <= (null == i ? 1e-4 : i);
}
function arraysEqual(t, e, i) {
  if (t.length !== e.length) return !1;
  const n = null == i ? 1e-4 : i;
  for (let i = 0; i < t.length; i++) if (Math.abs(t[i] - e[i]) > n) return !1;
  return !0;
}
class Smooth {
  constructor(t, e, i) {
    ((this.currentValue = t), (this.targetValue = e), (this.duration = Math.max(1, 0 | i)), (this.elapsed = 0));
  }
  get value() {
    return this.currentValue;
  }
  updateTarget(t) {
    ((this.targetValue = t), (this.elapsed = 0));
  }
  step(t) {
    const e = clamp(this.elapsed / this.duration, 0, 1);
    return (
      (this.elapsed += t),
      (this.currentValue = this.currentValue + (this.targetValue - this.currentValue) * e),
      this.currentValue
    );
  }
}
class HueTriplet {
  constructor(t) {
    const [e, i, n] = hslToRgb(t, 1, 0.5);
    ((this.r = new Smooth(e, e, 3e3)), (this.g = new Smooth(i, i, 3e3)), (this.b = new Smooth(n, n, 3e3)));
  }
  get value() {
    return [this.r.value, this.g.value, this.b.value];
  }
  update(t) {
    const [e, i, n] = hslToRgb(t, 1, 0.5);
    (this.r.updateTarget(e), this.g.updateTarget(i), this.b.updateTarget(n));
  }
  step(t) {
    (this.r.step(t), this.g.step(t), this.b.step(t));
  }
}
class Palette {
  constructor(t) {
    this.useDefaultHue = !1;
    const e = this.createParts(t ?? 10);
    ((this.topStart = e[2]),
      (this.topEnd = e[5]),
      (this.middleStart = e[1]),
      (this.middleEnd = e[4]),
      (this.bottomStart = e[0]),
      (this.bottomEnd = e[3]));
  }
  createParts(t) {
    const e = degHue(t),
      i = this.shiftHue(e + randInt(30, 40), e);
    return [
      new HueTriplet(e),
      new HueTriplet(300),
      new HueTriplet(50),
      new HueTriplet(i),
      new HueTriplet(320),
      new HueTriplet(50),
    ];
  }
  shiftHue(t, e) {
    const i = degHue(t);
    return e >= 280 && e < 360 ? i % 360 : i;
  }
  switchToDefaultHue(t) {
    this.useDefaultHue = t;
  }
  get value() {
    return this.useDefaultHue
      ? this.createParts(10).map((t) => t.value)
      : [
          this.bottomStart.value,
          this.middleStart.value,
          this.topStart.value,
          this.bottomEnd.value,
          this.middleEnd.value,
          this.topEnd.value,
        ];
  }
  update(t, e) {
    const i = degHue(t),
      n = this.shiftHue(i + randInt(40, 80), i),
      a = degHue(e);
    (this.topStart.update(i),
      this.topEnd.update(this.shiftHue(i + randInt(30, 40), i)),
      this.middleStart.update(n),
      this.middleEnd.update(this.shiftHue(n + randInt(30, 40), i)),
      this.bottomStart.update(a),
      this.bottomEnd.update(this.shiftHue(a + randInt(30, 40), i)));
  }
  step(t) {
    (this.topStart.step(t),
      this.topEnd.step(t),
      this.middleStart.step(t),
      this.middleEnd.step(t),
      this.bottomStart.step(t),
      this.bottomEnd.step(t));
  }
}
function shaderSource(t, e) {
  return `\nprecision highp float;\n\nuniform vec2 vScreenSize;\nuniform float vTime;\nuniform float vScale;\n\nuniform vec4 vColorBackground;\n\nuniform vec3 vColor[6];\nuniform vec3 vRotation[3];\n\nuniform float vAudio[3];\nuniform float vReact[3];\n\nuniform vec2 vInteractionPoint;\nuniform float vInteraction;\n\n#define CIRCLE_WIDTH_BASE 0.8\n#define CIRCLE_WIDTH_STEP 0.2\n\n#define SPARK_STRENGTH_BASE 1.0\n#define SPARK_STRENGTH_STEP 0.3\n\n#define CIRCLE_RADIUS_BASE 0.95\n#define CIRCLE_RADIUS_STEP 0.15\n\n#define CIRCLE_OFFSET_BASE 0.0\n#define CIRCLE_OFFSET_STEP 1.57\n\nvec4 permute(vec4 x){return mod(((x*34.0)+1.0)*x, 289.0);}\nvec4 taylorInvSqrt(vec4 r){return 1.79284291400159 - 0.85373472095314 * r;}\n\nfloat snoise3(vec3 v) {\n  const vec2 C = vec2(0.1666667, 0.3333333);\n  const vec4 D = vec4(0.0, 0.5, 1.0, 2.0);\n  vec3 i = floor(v + dot(v, C.yyy));\n  vec3 x0 = v - i + dot(i, C.xxx);\n  vec3 g = step(x0.yzx, x0.xyz);\n  vec3 l = 1.0 - g;\n  vec3 i1 = min(g.xyz, l.zxy);\n  vec3 i2 = max(g.xyz, l.zxy);\n  vec3 x1 = x0 - i1 + 1.0 * C.xxx;\n  vec3 x2 = x0 - i2 + 2.0 * C.xxx;\n  vec3 x3 = x0 - 1. + 3.0 * C.xxx;\n  i = mod(i, 289.0);\n  vec4 p = permute( permute( permute(\n             i.z + vec4(0.0, i1.z, i2.z, 1.0 ))\n           + i.y + vec4(0.0, i1.y, i2.y, 1.0 ))\n           + i.x + vec4(0.0, i1.x, i2.x, 1.0 ));\n  float n_ = 0.142857142857;\n  vec3 ns = n_ * D.wyz - D.xzx;\n  vec4 j = p - 49.0 * floor(p * ns.z *ns.z);\n  vec4 x_ = floor(j * ns.z);\n  vec4 y_ = floor(j - 7.0 * x_);\n  vec4 x = x_ *ns.x + ns.yyyy;\n  vec4 y = y_ *ns.x + ns.yyyy;\n  vec4 h = 1.0 - abs(x) - abs(y);\n  vec4 b0 = vec4( x.xy, y.xy );\n  vec4 b1 = vec4( x.zw, y.zw );\n  vec4 s0 = floor(b0)*2.0 + 1.0;\n  vec4 s1 = floor(b1)*2.0 + 1.0;\n  vec4 sh = -step(h, vec4(0.0));\n  vec4 a0 = b0.xzyw + s0.xzyw*sh.xxyy;\n  vec4 a1 = b1.xzyw + s1.xzyw*sh.zzww;\n  vec3 p0 = vec3(a0.xy,h.x);\n  vec3 p1 = vec3(a0.zw,h.y);\n  vec3 p2 = vec3(a1.xy,h.z);\n  vec3 p3 = vec3(a1.zw,h.w);\n  vec4 norm = taylorInvSqrt(vec4(dot(p0,p0), dot(p1,p1), dot(p2, p2), dot(p3,p3)));\n  p0 *= norm.x;\n  p1 *= norm.y;\n  p2 *= norm.z;\n  p3 *= norm.w;\n  vec4 m = max(0.6 - vec4(dot(x0,x0), dot(x1,x1), dot(x2,x2), dot(x3,x3)), 0.0);\n  m = m * m;\n  return 42.0 * dot(m*m, vec4(dot(p0,x0), dot(p1,x1), dot(p2,x2), dot(p3,x3)));\n}\n\nfloat tri(in float x){return abs(fract(x)-.5);}\nvec3 tri3(in vec3 p){return vec3( tri(p.z+tri(p.y*20.)), tri(p.z+tri(p.x*1.)), tri(p.y+tri(p.x*1.)));}\n\nfloat triNoise3D(in vec3 p, in float spd)\n{\n  float z=0.4;\n  float rz = 0.1;\n  vec3 bp = p;\n  for (float i=0.; i<=4.; i++ )\n  {\n    vec3 dg = tri3(bp*0.01);\n    p += (dg+vTime*.1*spd);\n    bp *= 4.;\n    z *= 0.9;\n    p *= 1.6;\n    rz+= (tri(p.z+tri(0.6*p.x+0.1*tri(p.y))))/z;\n  }\n  return smoothstep(0.0, 8., rz + sin(rz + sin(z) * 2.8) * 2.2);\n}\n\nvec2 rotate(vec2 p, float a) {\n  float s = sin(a);\n  float c = cos(a);\n  return vec2(p.x * c - p.y * s, p.x * s + p.y * c);\n}\n\nfloat light(float intensity, float attenuation, float dist) {\n  return intensity / (1.0 + dist + dist * attenuation);\n}\n\nvec4 makeNoiseBlob2(vec2 uv, vec3 color1, vec3 color2, float strength, float offset) {\n  float len = length(uv);\n  float v0, v1, cl;\n  float r0, d0, n0;\n  float r, d;\n\n  n0 = snoise3( vec3(uv * 1.2 + offset, vTime * 0.5 + offset) ) * 0.5 + 0.5;\n  r0 = mix(0.0, 1.0, n0);\n  d0 = distance(uv, r0 / len * uv);\n  v0 = smoothstep(r0 + 0.1 + (sin(vTime + offset) + 1.0), r0, len);\n\n  v1 = light(0.15 * (1.0 + 1.5 * (-sin(vTime * 2. + offset * 0.5) * 0.5)) + 0.3 * strength, 10.0 , d0);\n\n  vec3 col = mix(color1, color2, uv.y * 2.);\n  col = col + v1;\n  col.rgb = clamp(col.rgb, 0.0, 1.0);\n  return vec4(col, v0);\n}\n\nvec4 makeBlob(vec2 uv,\n              float blob,\n              vec3 color1,\n              vec3 color2,\n              float width,\n              float baseReaction,\n              float likeReaction,\n              float audioStrength,\n              float offset,\n              vec2 noiseOffset) {\n  float len = length(uv);\n  float outerRadius = blob + width * 0.5 + baseReaction * (1.0 + max(likeReaction, audioStrength * 0.6) * 50. * baseReaction);\n  float strength = max(likeReaction, audioStrength);\n  vec4 noise = makeNoiseBlob2(uv * (1.0 - likeReaction * 0.5) + noiseOffset, color1, color2, strength, offset);\n  noise.a = mix(0.0, noise.a, smoothstep(outerRadius, 0.5, len));\n  noise.rgb += 0.6 * likeReaction * (1.0 - smoothstep(0.2, outerRadius * 0.8, len));\n  return noise;\n}\n\nvoid main() {\n  vec2 uv = gl_FragCoord.xy / vScreenSize.xy;\n\n  uv = uv * 2.0 - 1.0;\n  uv.y *= vScreenSize.y / min(vScreenSize.x, vScreenSize.y) / vScale;\n  uv.x *= vScreenSize.x / min(vScreenSize.x, vScreenSize.y) / vScale;\n\n  vec2 ruv = uv * 2.0;\n  float pa = atan(ruv.y, ruv.x);\n\n  float idx = (pa/3.1415) / 2.0;\n\n  vec2 ruv1 = rotate(uv * 2.0, 3.1415);\n  float pa1 = atan(ruv1.y, ruv1.x);\n  float idx1 = (pa1/3.1415) / 2.0;\n  float idx21 = (pa1/3.1415 + 1.0) / 2.0 * 3.1415;\n\n  float spark = triNoise3D(vec3(idx, 0.0, 0.0), 0.1);\n  spark = mix(spark, triNoise3D(vec3(idx1, 0.0, idx1), 0.1), smoothstep(0.9, 1.0, sin(idx21)));\n  spark = spark * 0.2 + pow(spark, 10.);\n  spark = smoothstep(0.0, spark, 0.3) * spark;\n\n  vec4 color = vColorBackground;\n  vec4 blobColor;\n  float floatIndex;\n  float radius;\n\n  float n0 = snoise3(vec3(uv * 1.2, vTime * 0.5));\n\n  for (int i = 0; i < ${t}; i++) {\n    floatIndex = float(i);\n    radius = 0.95 - 0.15 * floatIndex;\n    blobColor = makeBlob(uv,\n                         mix(radius, radius + 0.3, n0),\n                         vColor[i],\n                         vColor[i+3],\n                         0.8 - 0.2 * floatIndex,\n                         (1.0 - 0.3 * floatIndex) * spark,\n                         vReact[i],\n                         vAudio[i],\n                         0.0 + 1.57 * floatIndex,\n                         rotate(vRotation[i].xy, vTime * vRotation[i].z));\n    color.rgb = mix(color.rgb, blobColor.rgb, blobColor.a);\n    color.a = max(color.a, blobColor.a);\n  }\n\n  ${e ? "gl_FragColor = color;" : "gl_FragColor = vec4(color.rgb, 1.0);"}\n}\n`;
}
const VERT =
  "\nprecision highp float;\nattribute vec2 position;\nvoid main() {\n  gl_Position = vec4(position, 0.0, 1.0);\n}\n";
class Loop {
  constructor(t, e) {
    ((this.targetFps = Math.max(1, 0 | t)),
      (this.fn = e),
      (this.active = !1),
      (this.timer = null),
      (this.last = 0),
      (this.useRaf = "function" == typeof self.requestAnimationFrame && "function" == typeof self.cancelAnimationFrame),
      (this.rafId = 0),
      (this.adaptiveScale = 1),
      (this.minFps = 18),
      (this.maxFps = this.targetFps));
  }
  setAdaptiveScale(t) {
    this.adaptiveScale = clamp(t, 0.3, 1);
  }
  currentInterval() {
    return 1e3 / Math.max(this.minFps, Math.min(this.maxFps, Math.round(this.targetFps * this.adaptiveScale)));
  }
  start() {
    if (!this.active)
      if (((this.active = !0), (this.last = performance.now() - this.currentInterval()), this.useRaf)) {
        const t = (e) => {
          if (!this.active) return;
          const i = e - this.last;
          // Clamp dt so waking from long idle/sleep never explodes shader time or freezes smoothing
          if (i >= this.currentInterval() - 0.1) {
            this.last = e - (i % this.currentInterval());
            this.fn(Math.min(100, Math.max(1, i)));
          }
          this.rafId = self.requestAnimationFrame(t);
        };
        this.rafId = self.requestAnimationFrame(t);
      } else {
        const t = () => {
          if (!this.active) return;
          const t = performance.now(),
            e = t - this.last;
          ((this.last = t), this.fn(Math.min(100, Math.max(1, e))));
        };
        t();
        this.timer = setInterval(t, this.currentInterval());
      }
  }
  stop() {
    this.active &&
      ((this.active = !1),
      this.useRaf ? self.cancelAnimationFrame(this.rafId) : (clearInterval(this.timer), (this.timer = null)));
  }
}
class UniformState {
  constructor(t, e) {
    ((this.isMobile = !1),
      (this.background = 0),
      (this.baseScale = 1),
      (this.energy = new Smooth(0.2, 0.2, 250)),
      (this.time = Math.floor(3600 * Math.random())),
      (this.palette = new Palette(t ?? 10)),
      (this.rotation = [
        [-0.3, 0.3, 0.2],
        [-0.3, -0.3, -0.2],
        [-0.3, -0.3, 0.2],
      ]),
      (this.audioLow = 0),
      (this.audioMiddle = 0),
      (this.audioHigh = 0),
      (this.audioRatio = new Smooth(0, 0, 1e3)),
      (this.reactTop = new Smooth(0, 0, 600)),
      (this.reactMiddle = new Smooth(0, 0, 600)),
      (this.reactBottom = new Smooth(0, 0, 600)),
      (this.point = [0, 0]),
      (this.interaction = 0),
      (this.logicalWidth = 0),
      (this.logicalHeight = 0),
      (this.options = {
        transparent: !(!e || !e.transparent),
        antialias: !(!e || !e.antialias),
        canvasSize: {
          mobileSizePx: Math.min(384, (e && e.canvasSize && e.canvasSize.mobileSizePx) ?? 384),
          desktopSizePx: Math.min(512, (e && e.canvasSize && e.canvasSize.desktopSizePx) ?? 512),
          mobileScale: (e && e.canvasSize && e.canvasSize.mobileScale) ?? 0.4,
          desktopScale: (e && e.canvasSize && e.canvasSize.desktopScale) ?? 0.35,
        },
      }),
      (this.audio = void 0),
      (this.u_vScreenSize = new Float32Array(2)),
      (this.u_vColorBackground = new Float32Array(4)),
      (this.u_vColor = new Float32Array(18)),
      (this.u_vRotation = new Float32Array(9)),
      (this.u_vAudio = new Float32Array(3)),
      (this.u_vReact = new Float32Array(3)),
      (this.u_vInteractionPoint = new Float32Array(2)),
      (this.prev = {
        vTime: -1,
        vScale: -1,
        vColorBackground: new Float32Array(4),
        vColor: new Float32Array(18),
        vRotation: new Float32Array(9),
        vAudio: new Float32Array(3),
        vReact: new Float32Array(3),
        vScreenSize: new Float32Array(2),
        vInteractionPoint: new Float32Array(2),
        vInteraction: -1,
      }),
      this.updateSize());
  }
  get dpr() {
    // Blurred shader gradients look identical at 1x while cutting VRAM & fill rate by >55% on HiDPI
    return 1;
  }
  get fragmentScale() {
    return this.isMobile
      ? this.baseScale * this.options.canvasSize.mobileScale
      : this.baseScale * this.options.canvasSize.desktopScale;
  }
  getDimensions() {
    const t = this.isMobile ? this.options.canvasSize.mobileSizePx : this.options.canvasSize.desktopSizePx;
    return { width: t, height: t };
  }
  updateLayout(t) {
    ((this.isMobile = !!t), this.updateSize());
  }
  updateSize() {
    const t = this.getDimensions();
    ((this.logicalWidth = t.width), (this.logicalHeight = t.height));
  }
  updatePlayingState(t) {
    this.audioRatio.updateTarget(t ? 1 : 0);
  }
  updateColor(t, e) {
    this.palette.update(t, e);
  }
  switchToDefaultHue(t) {
    this.palette.switchToDefaultHue(t);
  }
  updateBackgroundColor(t) {
    this.background = clamp(t, 0, 1);
  }
  updateBaseScale(t) {
    this.baseScale = clamp(t, 0, 1);
  }
  updateEnergy(t) {
    this.energy.updateTarget(t);
  }
  updateNewEnergy(t) {
    this.energy.targetValue = t;
  }
  updateAudioFrequencies(t) {
    this.audio = t;
  }
  getUpdatedAudioParam(t, e, i) {
    const n = null == i ? 0.02 : i,
      a = clamp01(t),
      o = clamp01(e);
    return o > a ? o : o < a ? a - Math.min(n, a - o) : a;
  }
  step(t) {
    (this.energy.step(t),
      this.palette.step(t),
      this.reactTop.step(t),
      this.reactMiddle.step(t),
      this.reactBottom.step(t));
    const e = (this.energy.value * t) / 1e3;
    ((this.time = (this.time + e) % 86400),
      this.audio &&
        (this.audioRatio.step(t),
        (this.audioLow = this.getUpdatedAudioParam(this.audioLow, this.audio.low) * this.audioRatio.value),
        (this.audioMiddle = this.getUpdatedAudioParam(this.audioMiddle, this.audio.middle) * this.audioRatio.value),
        (this.audioHigh = this.getUpdatedAudioParam(this.audioHigh, this.audio.high) * this.audioRatio.value)));
  }
  updateUniformBuffers(t) {
    const e = this.dpr;
    ((this.u_vScreenSize[0] = this.logicalWidth * e),
      (this.u_vScreenSize[1] = this.logicalHeight * e),
      (this.u_vColorBackground[0] = this.background),
      (this.u_vColorBackground[1] = this.background),
      (this.u_vColorBackground[2] = this.background),
      (this.u_vColorBackground[3] = t ? 0 : 1));
    const i = flatten3(this.palette.value);
    this.u_vColor.set(i);
    const n = flatten3(this.rotation);
    (this.u_vRotation.set(n),
      (this.u_vAudio[0] = this.audioLow),
      (this.u_vAudio[1] = this.audioMiddle),
      (this.u_vAudio[2] = this.audioHigh),
      (this.u_vReact[0] = this.reactTop.value),
      (this.u_vReact[1] = this.reactMiddle.value),
      (this.u_vReact[2] = this.reactBottom.value),
      (this.u_vInteractionPoint[0] = this.point[0]),
      (this.u_vInteractionPoint[1] = this.point[1]));
  }
  toUniforms(t) {
    return (
      this.updateUniformBuffers(t),
      {
        vScreenSize: this.u_vScreenSize,
        vTime: this.time,
        vScale: this.fragmentScale,
        vColorBackground: this.u_vColorBackground,
        vColor: this.u_vColor,
        vRotation: this.u_vRotation,
        vAudio: this.u_vAudio,
        vReact: this.u_vReact,
        vInteractionPoint: this.u_vInteractionPoint,
        vInteraction: 0,
      }
    );
  }
}
class Engine {
  constructor(t) {
    ((this.canvas = t.canvas),
      (this.uniforms = new UniformState(t.collectionHue ?? 10, t.shaderOptions)),
      (this.transparent = !!this.uniforms.options.transparent));
    const e =
      this.canvas.getContext("webgl2", {
        alpha: this.transparent,
        antialias: this.uniforms.options.antialias,
        preserveDrawingBuffer: false,
        premultipliedAlpha: this.transparent,
        powerPreference: "low-power",
      }) ||
      this.canvas.getContext("webgl", {
        alpha: this.transparent,
        antialias: this.uniforms.options.antialias,
        preserveDrawingBuffer: false,
        premultipliedAlpha: this.transparent,
        powerPreference: "low-power",
      });
    if (!e) throw new Error("WebGL context not available");
    ((this.gl = e),
      (this.state = t.state || "DEFAULT"),
      (this.circleCount = "LITE" === this.state ? 2 : 3),
      (this.program = null),
      (this.attribPos = -1),
      (this.bufPos = null),
      (this.uLocs = {}),
      (this.enabled = !0),
      (this.visible = !0),
      (this.baseFps = Math.min(60, null != t.fps ? t.fps : 60)),
      (this.loop = new Loop(this.baseFps, (t) => this.render(t))),
      (this.prev = {}),
      this.setupGL(!0),
      this.buildProgram(),
      this.attachContextEvents(),
      // Draw frame 1 immediately so the wave is NEVER a blank black canvas even if occluded on startup
      this.render(16),
      this.loop.start());
  }
  attachContextEvents() {
    const t = this.gl.canvas;
    this._onContextLost = (ev) => {
      ev && ev.preventDefault && ev.preventDefault();
      this.loop.stop();
    };
    this._onContextRestored = () => {
      try {
        // Must pass `true` to recreate vertex buffer `bufPos` after WebGL context loss!
        this.setupGL(!0);
        this.buildProgram();
        this.syncLoop();
      } catch (err) {
        post("vibe-animation-worker-error", String((err && err.message) || err || "Context restore failed"));
      }
    };
    t &&
      t.addEventListener &&
      (t.addEventListener("webglcontextlost", this._onContextLost, !1),
      t.addEventListener("webglcontextrestored", this._onContextRestored, !1));
  }
  setupGL(t) {
    const e = this.uniforms.getDimensions(),
      i = this.uniforms.dpr;
    if (
      ((this.canvas.width = Math.max(1, Math.floor(e.width * i))),
      (this.canvas.height = Math.max(1, Math.floor(e.height * i))),
      this.gl.viewport(0, 0, this.canvas.width, this.canvas.height),
      t)
    ) {
      const t = this.gl.createBuffer();
      if (!t) throw new Error("Buffer create failed");
      ((this.bufPos = t), this.gl.bindBuffer(this.gl.ARRAY_BUFFER, t));
      const e = new Float32Array([-1, -1, 3, -1, -1, 3]);
      this.gl.bufferData(this.gl.ARRAY_BUFFER, e, this.gl.STATIC_DRAW);
    }
    this.gl.disable(this.gl.BLEND);
  }
  createShader(t, e) {
    const i = this.gl.createShader(t);
    if (!i) throw new Error("shader alloc");
    if (
      (this.gl.shaderSource(i, e), this.gl.compileShader(i), !this.gl.getShaderParameter(i, this.gl.COMPILE_STATUS))
    ) {
      const t = this.gl.getShaderInfoLog(i) || "compile error";
      throw (this.gl.deleteShader(i), new Error(t));
    }
    return i;
  }
  buildProgram() {
    this.program && (this.gl.deleteProgram(this.program), (this.program = null));
    const t = this.createShader(this.gl.VERTEX_SHADER, VERT),
      e = this.createShader(this.gl.FRAGMENT_SHADER, shaderSource(this.circleCount, this.transparent)),
      i = this.gl.createProgram();
    if (!i) throw new Error("program alloc");
    if (
      ((this.program = i),
      this.gl.attachShader(i, t),
      this.gl.attachShader(i, e),
      this.gl.linkProgram(i),
      !this.gl.getProgramParameter(i, this.gl.LINK_STATUS))
    ) {
      const t = this.gl.getProgramInfoLog(i) || "link error";
      throw new Error(t);
    }
    (this.gl.useProgram(i),
      (this.attribPos = this.gl.getAttribLocation(i, "position")),
      this.gl.bindBuffer(this.gl.ARRAY_BUFFER, this.bufPos),
      this.gl.enableVertexAttribArray(this.attribPos),
      this.gl.vertexAttribPointer(this.attribPos, 2, this.gl.FLOAT, !1, 0, 0),
      (this.uLocs.vScreenSize = this.gl.getUniformLocation(i, "vScreenSize")),
      (this.uLocs.vTime = this.gl.getUniformLocation(i, "vTime")),
      (this.uLocs.vScale = this.gl.getUniformLocation(i, "vScale")),
      (this.uLocs.vColorBackground = this.gl.getUniformLocation(i, "vColorBackground")),
      (this.uLocs.vColor = this.gl.getUniformLocation(i, "vColor[0]")),
      (this.uLocs.vRotation = this.gl.getUniformLocation(i, "vRotation[0]")),
      (this.uLocs.vAudio = this.gl.getUniformLocation(i, "vAudio")),
      (this.uLocs.vReact = this.gl.getUniformLocation(i, "vReact")),
      (this.uLocs.vInteractionPoint = this.gl.getUniformLocation(i, "vInteractionPoint")),
      (this.uLocs.vInteraction = this.gl.getUniformLocation(i, "vInteraction")),
      (this.prev = {
        vTime: -1,
        vScale: -1,
        vColorBackground: new Float32Array(4),
        vColor: new Float32Array(18),
        vRotation: new Float32Array(9),
        vAudio: new Float32Array(3),
        vReact: new Float32Array(3),
        vScreenSize: new Float32Array(2),
        vInteractionPoint: new Float32Array(2),
        vInteraction: -1,
      }));
  }
  applyUniforms(t) {
    (arraysEqual(t.vScreenSize, this.prev.vScreenSize) ||
      (this.prev.vScreenSize.set(t.vScreenSize), this.gl.uniform2fv(this.uLocs.vScreenSize, t.vScreenSize)),
      approxEqual(t.vTime, this.prev.vTime, 1e-6) ||
        ((this.prev.vTime = t.vTime), this.gl.uniform1f(this.uLocs.vTime, t.vTime)),
      approxEqual(t.vScale, this.prev.vScale, 1e-6) ||
        ((this.prev.vScale = t.vScale), this.gl.uniform1f(this.uLocs.vScale, t.vScale)),
      arraysEqual(t.vColorBackground, this.prev.vColorBackground) ||
        (this.prev.vColorBackground.set(t.vColorBackground),
        this.gl.uniform4fv(this.uLocs.vColorBackground, t.vColorBackground)),
      arraysEqual(t.vColor, this.prev.vColor) ||
        (this.prev.vColor.set(t.vColor), this.gl.uniform3fv(this.uLocs.vColor, t.vColor)),
      arraysEqual(t.vRotation, this.prev.vRotation) ||
        (this.prev.vRotation.set(t.vRotation), this.gl.uniform3fv(this.uLocs.vRotation, t.vRotation)),
      arraysEqual(t.vAudio, this.prev.vAudio) ||
        (this.prev.vAudio.set(t.vAudio), this.gl.uniform1fv(this.uLocs.vAudio, t.vAudio)),
      arraysEqual(t.vReact, this.prev.vReact) ||
        (this.prev.vReact.set(t.vReact), this.gl.uniform1fv(this.uLocs.vReact, t.vReact)),
      arraysEqual(t.vInteractionPoint, this.prev.vInteractionPoint) ||
        (this.prev.vInteractionPoint.set(t.vInteractionPoint),
        this.gl.uniform2fv(this.uLocs.vInteractionPoint, t.vInteractionPoint)),
      approxEqual(t.vInteraction, this.prev.vInteraction, 1e-6) ||
        ((this.prev.vInteraction = t.vInteraction), this.gl.uniform1f(this.uLocs.vInteraction, t.vInteraction)));
  }
  render(t) {
    if (!this.gl || (typeof this.gl.isContextLost === "function" && this.gl.isContextLost())) {
      this.loop.stop();
      return;
    }
    if (!this.program || !this.bufPos) {
      try {
        this.setupGL(!0);
        this.buildProgram();
      } catch {
        return;
      }
    }
    const e =
      this.uniforms.energy.value > 0.28 ||
      this.uniforms.audioLow + this.uniforms.audioMiddle + this.uniforms.audioHigh > 0.03;
    (this.loop.setAdaptiveScale(e ? 1 : 0.5), this.uniforms.step(t));
    const i = this.uniforms.toUniforms(this.transparent),
      n = this.uniforms.getDimensions(),
      a = this.uniforms.dpr,
      o = Math.max(1, Math.floor(n.width * a)),
      s = Math.max(1, Math.floor(n.height * a));
    if (
      ((this.canvas.width === o && this.canvas.height === s) ||
        ((this.canvas.width = o), (this.canvas.height = s), this.gl.viewport(0, 0, o, s)),
      this.transparent)
    ) {
      (this.gl.clearColor(0, 0, 0, 0), this.gl.clear(this.gl.COLOR_BUFFER_BIT));
    } else {
      const t = this.uniforms.background;
      (this.gl.clearColor(t, t, t, 1), this.gl.clear(this.gl.COLOR_BUFFER_BIT));
    }
    (this.gl.useProgram(this.program), this.applyUniforms(i), this.gl.drawArrays(this.gl.TRIANGLES, 0, 3));
  }
  enableLite() {
    ((this.state = "LITE"), (this.circleCount = 2), this.buildProgram());
  }
  applySettings(t) {
    const e = t || {};
    (null != e.hue &&
      null != e.collectionHue &&
      this.uniforms.updateColor(clamp(e.hue, 0, 360), clamp(e.collectionHue, 0, 360)),
      null != e.energy && this.uniforms.updateEnergy(clamp(e.energy, 0, 2)),
      null != e.backgroundColor && this.uniforms.updateBackgroundColor(clamp(e.backgroundColor, 0, 1)),
      null != e.baseScale && this.uniforms.updateBaseScale(clamp(e.baseScale, 0, 1)),
      "boolean" == typeof e.useDefaultHue && this.uniforms.switchToDefaultHue(e.useDefaultHue),
      workerLog("applySettings", e));
  }
  likeAnimation() {
    const t = this.uniforms;
    (t.reactTop.updateTarget(0.7),
      setTimeout(() => t.reactMiddle.updateTarget(0.7), 100),
      setTimeout(() => t.reactBottom.updateTarget(0.7), 150),
      setTimeout(() => t.reactTop.updateTarget(0), 850),
      setTimeout(() => t.reactMiddle.updateTarget(0), 950),
      setTimeout(() => t.reactBottom.updateTarget(0), 1050));
  }
  play(t) {
    const e = Object.assign({ energy: 0.6 }, t || {});
    (this.uniforms.updatePlayingState(!0), this.applySettings(e));
  }
  idle() {
    (this.uniforms.updateEnergy(0.2), this.uniforms.updatePlayingState(!1));
  }
  syncLoop() {
    this.enabled && this.visible ? this.loop.start() : this.loop.stop();
  }
  setVisible(t) {
    ((this.visible = !!t), this.syncLoop());
  }
  enable() {
    ((this.enabled = !0), this.syncLoop());
  }
  disable() {
    ((this.enabled = !1), this.syncLoop());
  }
  updateLayout(t) {
    const e = t && t.isMobile;
    this.uniforms.updateLayout(!!e);
  }
  setAudio(t) {
    this.uniforms.updateAudioFrequencies(t);
  }
  setNewEnergy(t) {
    this.uniforms.updateNewEnergy(Number(t));
  }
  destroy() {
    try {
      this.loop.stop();
    } catch {}
    try {
      const c = this.gl && this.gl.canvas;
      c && c.removeEventListener && (this._onContextLost && c.removeEventListener("webglcontextlost", this._onContextLost, !1), this._onContextRestored && c.removeEventListener("webglcontextrestored", this._onContextRestored, !1));
    } catch {}
    try {
      this.program && this.gl.deleteProgram(this.program);
    } catch {}
    try {
      this.bufPos && this.gl.deleteBuffer(this.bufPos);
    } catch {}
    ((this.program = null), (this.bufPos = null));
  }
}
let engine = null;
self.addEventListener("message", (t) => {
  const e = t.data || {},
    i = e.type,
    n = e.payload;
  try {
    switch (i) {
      case "vibe-animation-worker-init":
        (engine && engine.destroy(), (engine = new Engine(n)));
        break;
      case "vibe-animation-worker-apply-settings":
        engine && engine.applySettings(n);
        break;
      case "vibe-animation-worker-update-layout":
        engine && engine.updateLayout(n);
        break;
      case "vibe-animation-worker-audio-analyzer-frequencies":
        engine && engine.setAudio(n);
        break;
      case "vibe-animation-worker-update-energy":
        engine && engine.setNewEnergy(n);
        break;
      case "vibe-animation-worker-enable":
        engine && engine.enable();
        break;
      case "vibe-animation-worker-disable":
        engine && engine.disable();
        break;
      case "vibe-animation-worker-visibility":
        engine && engine.setVisible(n);
        break;
      case "vibe-animation-worker-ping":
        post("vibe-animation-worker-pong", {
          active: !!(engine && engine.loop && engine.loop.active),
          enabled: !!(engine && engine.enabled),
          visible: !!(engine && engine.visible),
          lost: !!(engine && engine.gl && typeof engine.gl.isContextLost === "function" && engine.gl.isContextLost()),
        });
        break;
      case "vibe-animation-worker-idle-animation":
        engine && engine.idle();
        break;
      case "vibe-animation-worker-play-animation":
        engine && engine.play(n);
        break;
      case "vibe-animation-worker-like-animation":
        engine && engine.likeAnimation();
        break;
      case "vibe-animation-worker-enable-lite-animation":
        engine && engine.enableLite();
    }
  } catch (t) {
    post("vibe-animation-worker-error", String((t && t.message) || t || "Unknown error"));
  }
});
