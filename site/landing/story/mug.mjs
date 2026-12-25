// A thrown mug whose shape and glaze can change while it is on screen.
// form 0 is a lump of clay, 1 the finished mug. The glaze runs down from the rim as `flow` goes 0..1.
import * as THREE from 'three';

const RINGS = 150;
const SEGS = 112;
export const HEIGHT = 2.05;

const mix = (a, b, t) => a + (b - a) * t;
const ease = t => t * t * (3 - 2 * t);
const part = (u, a, b) => Math.min(1, Math.max(0, (u - a) / (b - a)));

// One point of the turned outline, from the middle of the foot, up the wall, over the rim, down inside.
function outline(u, form, out) {
  const rise = ease(part(form, 0, 0.75));
  const open = ease(part(form, 0.18, 0.7));
  const h = mix(0.62, HEIGHT, rise);
  const foot = mix(1.22, 0.8, rise);
  const wall = mix(0.5, 0.085, open);
  const outer = y => {
    const v = y / h;
    const lump = foot * Math.sqrt(1 - 0.72 * v * v);
    const mug = 0.8 + 0.2 * Math.sin(Math.min(1, v * 1.25) * Math.PI / 2) - 0.035 * v * v;
    const fingers = mix(0.011, 0.0032, part(form, 0.6, 1)) * Math.sin(v * 44) * Math.sin(Math.PI * Math.min(1, v * 1.05)) * rise;
    return mix(lump, mug, rise) + fingers;
  };
  const top = outer(h);
  if (u < 0.08) { out[0] = (foot - 0.07) * (u / 0.08); out[1] = 0; }
  else if (u < 0.12) { const a = part(u, 0.08, 0.12) * Math.PI / 2; const r = 0.07; out[0] = outer(r) - r + r * Math.sin(a); out[1] = r - r * Math.cos(a); }
  else if (u < 0.52) { const y = mix(0.07, mix(h, h - wall / 2, open), part(u, 0.12, 0.52)); out[0] = outer(y); out[1] = y; }
  else {
    // The rim and the inside, or the round top of the lump while it is still closed.
    const v = part(u, 0.52, 1);
    let x; let y;
    if (u < 0.58) { const a = part(u, 0.52, 0.58) * Math.PI; const r = wall / 2; x = top - r + r * Math.cos(a); y = h - r + r * Math.sin(a); }
    else if (u < 0.9) { const w = part(u, 0.58, 0.9); y = mix(h - wall / 2, 0.3, w); x = outer(y) - wall; }
    else { const w = part(u, 0.9, 1); const c = Math.cos(w * Math.PI / 2); x = (outer(0.3) - wall) * c; y = 0.3 - 0.14 * Math.sin(w * Math.PI / 2); }
    const dx = top * (1 - v); const full = h / Math.sqrt(0.72); const dy = full * Math.sqrt(Math.max(0, 1 - (dx / foot) ** 2)) ;
    out[0] = mix(dx, x, open); out[1] = mix(dy, y, open);
  }
}

export function makeBody() {
  const geo = new THREE.BufferGeometry();
  const count = RINGS * (SEGS + 1);
  geo.setAttribute('position', new THREE.BufferAttribute(new Float32Array(count * 3), 3));
  geo.setAttribute('normal', new THREE.BufferAttribute(new Float32Array(count * 3), 3));
  geo.setAttribute('inside', new THREE.BufferAttribute(new Float32Array(count), 1));
  const index = [];
  for (let i = 0; i < RINGS - 1; i++) for (let j = 0; j < SEGS; j++) {
    const a = i * (SEGS + 1) + j; const b = a + SEGS + 1;
    index.push(a, b, a + 1, b, b + 1, a + 1);
  }
  geo.setIndex(index);
  const cos = []; const sin = [];
  for (let j = 0; j <= SEGS; j++) { cos.push(Math.cos(j / SEGS * Math.PI * 2)); sin.push(Math.sin(j / SEGS * Math.PI * 2)); }
  const line = Array.from({ length: RINGS }, () => [0, 0]);
  let last = -1;
  geo.userData.form = form => {
    if (form === last) return;
    last = form;
    const p = geo.attributes.position.array; const n = geo.attributes.normal.array; const s = geo.attributes.inside.array;
    for (let i = 0; i < RINGS; i++) outline(i / (RINGS - 1), form, line[i]);
    const wobble = 0.05 * Math.sin(Math.min(1, form * 1.4) * Math.PI);
    for (let i = 0; i < RINGS; i++) {
      const a = line[Math.max(0, i - 1)]; const b = line[Math.min(RINGS - 1, i + 1)];
      const tx = b[0] - a[0]; const ty = b[1] - a[1]; const l = Math.hypot(tx, ty) || 1;
      const nx = ty / l; const ny = -tx / l; const [r, y] = line[i];
      for (let j = 0; j <= SEGS; j++) {
        const k = (i * (SEGS + 1) + j) * 3;
        const lean = wobble * y;
        p[k] = r * cos[j] + lean * 0.6; p[k + 1] = y; p[k + 2] = r * sin[j];
        n[k] = nx * cos[j]; n[k + 1] = ny; n[k + 2] = nx * sin[j];
        s[k / 3] = i / (RINGS - 1) > 0.555 ? 1 : 0;
      }
    }
    for (const name of ['position', 'normal', 'inside']) geo.attributes[name].needsUpdate = true;
    geo.computeBoundingSphere();
  };
  geo.userData.form(1);
  return geo;
}

export function makeHandle() {
  const curve = new THREE.CatmullRomCurve3([[0.9, 1.56], [1.03, 1.65], [1.24, 1.69], [1.52, 1.56], [1.62, 1.16], [1.46, 0.76], [1.14, 0.52], [0.95, 0.47], [0.83, 0.46]].map(([x, y]) => new THREE.Vector3(x, y, 0)), false, 'centripetal');
  const N = 70; const M = 26; const pos = []; const nor = []; const idx = [];
  for (let i = 0; i <= N; i++) {
    const t = i / N; const p = curve.getPointAt(t); const d = curve.getTangentAt(t);
    const side = new THREE.Vector3(-d.y, d.x, 0);
    const flare = 1 + 0.3 * Math.pow(Math.abs(t - 0.5) * 2, 7);
    const wide = 0.2 * flare; const thick = 0.085 * flare;
    for (let j = 0; j <= M; j++) {
      const a = j / M * Math.PI * 2; const c = Math.cos(a); const s = Math.sin(a);
      pos.push(p.x + side.x * thick * c, p.y + side.y * thick * c, wide * s);
      const n = new THREE.Vector3(side.x * c / thick, side.y * c / thick, s / wide).normalize().addScaledVector(d, (t < 0.5 ? 1 : -1) * 1.6 * Math.pow(Math.abs(t - 0.5) * 2, 7)).normalize(); // turns to face the wall's way where the ends widen
      nor.push(n.x, n.y, n.z);
      if (i < N && j < M) { const k = i * (M + 1) + j; idx.push(k, k + 1, k + M + 1, k + M + 1, k + 1, k + M + 2); }
    }
  }
  const geo = new THREE.BufferGeometry();
  geo.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  geo.setAttribute('normal', new THREE.Float32BufferAttribute(nor, 3));
  geo.setAttribute('inside', new THREE.Float32BufferAttribute(new Float32Array(pos.length / 3), 1));
  geo.setIndex(idx);
  return geo;
}

// Raw clay below, glaze above, the edge as uneven as a real dip.
export function makeGlaze() {
  const u = { uOld: { value: new THREE.Color('#c9a27e') }, uNew: { value: new THREE.Color('#c9a27e') }, uOldGlazed: { value: 0 }, uFlow: { value: 0 }, uWet: { value: 0 } };
  const m = new THREE.MeshPhysicalMaterial({ color: '#ffffff', roughness: 0.5, clearcoat: 1, clearcoatRoughness: 0.06, side: THREE.DoubleSide, envMapIntensity: 1 });
  m.onBeforeCompile = sh => {
    Object.assign(sh.uniforms, u);
    sh.vertexShader = sh.vertexShader
      .replace('#include <common>', '#include <common>\nattribute float inside;\nvarying vec3 vAt;\nvarying float vIn;')
      .replace('#include <begin_vertex>', '#include <begin_vertex>\nvAt = position; vIn = inside;');
    sh.fragmentShader = sh.fragmentShader
      .replace('#include <common>', `#include <common>
varying vec3 vAt; varying float vIn;
uniform vec3 uOld, uNew; uniform float uOldGlazed, uFlow, uWet;
float gGlazed;
float h31(vec3 p){ p = fract(p * .1031); p += dot(p, p.zyx + 31.32); return fract((p.x + p.y) * p.z); }
float vn(vec3 p){ vec3 i = floor(p), f = fract(p); f = f*f*(3.-2.*f);
  return mix(mix(mix(h31(i),h31(i+vec3(1,0,0)),f.x),mix(h31(i+vec3(0,1,0)),h31(i+vec3(1,1,0)),f.x),f.y),
             mix(mix(h31(i+vec3(0,0,1)),h31(i+vec3(1,0,1)),f.x),mix(h31(i+vec3(0,1,1)),h31(i+vec3(1,1,1)),f.x),f.y),f.z); }`)
      .replace('#include <color_fragment>', `#include <color_fragment>
{
  vec2 dir = normalize(vAt.xz + 1e-4);
  float runs = vn(vec3(dir * 3.2, 1.)) * .7 + vn(vec3(dir * 8.5, 4.)) * .3;
  float dip = .3 + .26 * runs;
  float front = mix(2.45, -.35, uFlow) + (runs - .5) * .75 * smoothstep(0., .15, uFlow);
  float arrived = smoothstep(front - .012, front + .012, vAt.y);
  float covered = max(vIn, smoothstep(dip - .01, dip + .012, vAt.y));
  float glazed = covered * max(arrived, uOldGlazed);
  vec3 col = mix(uOld, uNew, arrived);
  // Thick where it runs, thin and warm where it breaks over the rim.
  float cloud = vn(vAt * vec3(2.2, 1.1, 2.2)) * .6 + vn(vAt * vec3(7., 2.5, 7.)) * .4;
  col *= .86 + .28 * cloud;
  float edge = smoothstep(.09, .0, abs(vAt.y - dip)) * (1. - vIn);
  col *= 1. - .22 * edge;
  float rim = smoothstep(1.975, 2.04, vAt.y);
  col = mix(col, vec3(.55, .29, .13), rim * .55);
  float speck = step(.977, h31(floor(vAt * 34.))) * smoothstep(.55, .2, length(fract(vAt * 34.) - .5));
  col = mix(col, vec3(.2, .09, .04), speck * .5);
  vec3 clay = vec3(.60, .385, .235) * (.88 + .16 * vn(vAt * vec3(5., 26., 5.)) + .1 * vn(vAt * 60.));
  clay = mix(clay, clay * .74, uWet);
  diffuseColor.rgb = mix(clay, col, glazed);
  gGlazed = glazed;
}`)
      .replace('#include <roughnessmap_fragment>', '#include <roughnessmap_fragment>\nroughnessFactor = mix(mix(.92, .4, uWet), .26, gGlazed);')
      .replace('#include <lights_physical_fragment>', '#include <lights_physical_fragment>\nmaterial.clearcoat = mix(.35 * uWet, 1., gGlazed);');
  };
  m.userData = u;
  return m;
}
