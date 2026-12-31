// The solid things on the stage, all cast from one white clay like an architect's model: modules, the agents that
// plug into them, carriers, roads, the price label, and models of what a module may one day run.
import * as THREE from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';

export const lerp = (a, b, t) => a + (b - a) * t;
export const clamp = t => Math.min(1, Math.max(0, t));
export const smooth = (t, a = 0, b = 1) => { const x = clamp((t - a) / (b - a)); return x * x * (3 - 2 * x); };
// A value that follows its goal like a weight on a damped spring: it starts softly, never overshoots, and does not
// care how long a frame took.
export const spring = (v = 0) => ({ v, d: 0 });
export function follow(s, goal, dt, speed) { const e = Math.exp(-speed * dt); const x = s.v - goal; const k = s.d + speed * x; s.v = goal + (x + k * dt) * e; s.d = (s.d - speed * k * dt) * e; return s.v; }
export const ease = (t, a = 0, b = 1) => { const x = clamp((t - a) / (b - a)); return x * x * x * (x * (x * 6 - 15) + 10); };
const FONT = '"IBM Plex Sans", sans-serif';

// Everything is the same matte white; shape, light and shade do the work. Colour is only ever a thin strip:
// blue for what is chosen, orange for the visitor's own, an agent's own on its top edge. Tyres and slots are graphite.
export const ink = { text: '#23272e', soft: '#565d69', line: '#cdd2da', ground: '#eceef0', white: '#ffffff', blue: '#1f4b99', own: '#f5620f', grey: '#b4b9c1' };
export const matte = (color, roughness = 0.85) => new THREE.MeshStandardMaterial({ color, roughness });
export const paint = { clay: matte('#fafafa'), shade: matte('#d9dce0'), base: matte('#8b9199'), dark: matte('#33373e'), blue: matte(ink.blue) };

export function block(w, h, d, r, material, x = 0, y = 0, z = 0) {
  const m = new THREE.Mesh(new RoundedBoxGeometry(w, h, d, 1, Math.min(r, w / 2, h / 2, d / 2)), material);
  m.position.set(x, y, z); m.castShadow = m.receiveShadow = true; return m;
}
// Small detail: a plain box, no bevel.
const chip = (w, h, d, material, x = 0, y = 0, z = 0) => { const m = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), material); m.position.set(x, y, z); m.castShadow = m.receiveShadow = true; return m; };
const sharp = (w, h, d, material, x, y, z) => block(w, h, d, 0.016, material, x, y, z);
const wheel = (r, x, y, z, wide = 0.2) => [[r, wide, paint.dark], [r * 0.58, wide + 0.02, paint.clay], [r * 0.2, wide + 0.05, paint.shade]].map(([size, w, m]) => { const o = new THREE.Mesh(new THREE.CylinderGeometry(size, size, w, 24), m); o.rotation.x = Math.PI / 2; o.position.set(x, y, z); o.castShadow = o.receiveShadow = true; return o; });
// The soft dark where a thing meets the floor.
let soft;
export function contact(w, d, strength = 0.34, spread = 1.1) {
  if (!soft) {
    const c = document.createElement('canvas'); c.width = c.height = 128; const g = c.getContext('2d'); const px = g.createImageData(128, 128);
    for (let i = 0; i < 128 * 128; i++) { const f = v => { const k = clamp((1 - Math.abs(v / 63.5 - 1)) / 0.5); return k * k * (3 - 2 * k); }; px.data[i * 4 + 3] = 255 * f(i % 128) * f(Math.floor(i / 128)); }
    g.putImageData(px, 0, 0); soft = new THREE.CanvasTexture(c);
  }
  const m = new THREE.Mesh(new THREE.PlaneGeometry(w + spread * 2, d + spread * 2), new THREE.MeshBasicMaterial({ map: soft, color: '#2b3038', transparent: true, opacity: strength, depthWrite: false, toneMapped: false }));
  m.rotation.x = -Math.PI / 2; m.position.y = 0.012; m.renderOrder = -1; return m;
}
// Joins what never moves apart, one mesh per material: a stage of hundreds of blocks draws in a few dozen calls.
export function bake(group) {
  group.updateMatrixWorld(true); const back = group.matrixWorld.clone().invert(); const by = new Map(); const old = [];
  group.traverse(o => { if (!o.isMesh && !o.isLineSegments) return; const k = `${o.material.uuid}`; const geo = o.geometry.index ? o.geometry.toNonIndexed() : o.geometry.clone(); if (o.isLineSegments) for (const n of Object.keys(geo.attributes)) if (n !== 'position') geo.deleteAttribute(n); geo.applyMatrix4(back.clone().multiply(o.matrixWorld)); if (!by.has(k)) by.set(k, { o, list: [] }); by.get(k).list.push(geo); old.push(o); });
  for (const o of old) o.removeFromParent();
  for (const { o, list } of by.values()) { const m = o.isMesh ? new THREE.Mesh(mergeGeometries(list), o.material) : new THREE.LineSegments(mergeGeometries(list), o.material); m.castShadow = o.castShadow; m.receiveShadow = o.receiveShadow; group.add(m); }
  return group;
}
export function sheet(w, h, pixels) {
  const c = document.createElement('canvas'); c.width = Math.round(w * pixels); c.height = Math.round(h * pixels);
  const map = new THREE.CanvasTexture(c); map.colorSpace = THREE.SRGBColorSpace; map.anisotropy = 8;
  return { c, g: c.getContext('2d'), map };
}
const fitText = (g, text, max, size, weight) => { let s = size; do { g.font = `${weight} ${s}px ${FONT}`; s -= 2; } while (g.measureText(text).width > max && s > 10); };

// An agent is a tablet: its colour on the top edge, its name on both faces.
export function makeAgent({ name, color }) {
  const g = new THREE.Group(); g.add(sharp(1.5, 1.44, 0.15, paint.clay, 0, 0.72, 0), sharp(1.5, 0.11, 0.15, matte(color, 0.6), 0, 1.505, 0), ...[-1, 1].flatMap(s => [chip(1.34, 0.02, 0.02, paint.shade, 0, 0.36, s * 0.076), ...[-2, -1, 0, 1, 2].map(i => chip(0.1, 0.2, 0.02, paint.shade, i * 0.22, 0.16, s * 0.076))])); bake(g);
  const t = sheet(1.4, 1.2, 260);
  const face = new THREE.MeshBasicMaterial({ map: t.map, transparent: true, toneMapped: false });
  for (const s of [0, 1]) { const p = new THREE.Mesh(new THREE.PlaneGeometry(1.4, 1.2), face); p.position.set(0, 0.88, s ? -0.08 : 0.08); p.rotation.y = s ? Math.PI : 0; g.add(p); }
  g.userData.draw = (text = name) => {
    const { c, g: x } = t; x.clearRect(0, 0, c.width, c.height); x.fillStyle = ink.text; x.textBaseline = 'middle'; x.textAlign = 'left';
    const lines = text.length > 9 ? text.split(' ') : [text];
    fitText(x, lines.reduce((a, b) => (a.length > b.length ? a : b)), c.width - 56, lines.length > 1 ? 68 : 80, 600);
    lines.forEach((l, i) => x.fillText(l, 26, 56 + i * 70)); t.map.needsUpdate = true;
  };
  g.userData.draw();
  return g;
}

// A module: a cabinet that shows its job from outside. In front its label, or the work it is doing, set into the
// face; on top the keys of its functions and the dock an agent stands in; on both sides the drawers of its records,
// over a door where work comes in and goes out. Open, the keys and the records rise out of it.
export const TOP = 1.5; export const DOCK = -0.5; // where the agent stands, back from the middle
const W = 2.9; const D = 2.1; const BAY = { w: 2.62, h: 0.94, y: 0.75 };
const shell = () => {
  const g = new THREE.Group(); const c = paint.clay; const front = D / 2;
  for (const x of [-1, 1]) for (const z of [-1, 1]) g.add(chip(0.3, 0.06, 0.3, paint.base, x * (W / 2 - 0.25), 0.03, z * (front - 0.25)));
  // The body is a core with its faces laid on it, so every recess is a real one.
  g.add(chip(W - 0.36, 1.2, D - 0.3, paint.shade, 0, 0.68, 0), sharp(W, 0.16, 0.2, c, 0, 0.14, front - 0.1), sharp(W, 0.1, 0.2, c, 0, 1.27, front - 0.1), sharp(W, 1.26, 0.12, c, 0, 0.69, 0.06 - front));
  for (const s of [-1, 1]) {
    const x = s * W / 2;
    g.add(sharp(0.14, 1.0, 0.2, c, x - s * 0.07, 0.72, front - 0.1), sharp(0.2, 1.26, 0.12, c, x - s * 0.1, 0.69, 0.06 - front), sharp(0.2, 0.1, D, c, x - s * 0.1, 1.27, 0));
    // Two rows of drawers, then the door between its posts.
    for (const y of [1.075, 0.795]) for (const z of [-1, 1]) g.add(sharp(0.16, 0.25, 0.87, c, x - s * 0.1, y, z * 0.455), chip(0.02, 0.045, 0.26, paint.base, x - s * 0.018, y + 0.05, z * 0.455));
    g.add(sharp(0.2, 0.62, 0.42, c, x - s * 0.1, 0.36, -0.72), sharp(0.2, 0.62, 0.42, c, x - s * 0.1, 0.36, 0.72), chip(0.03, 0.56, 1.04, paint.dark, x - s * 0.16, 0.36, 0), chip(0.2, 0.05, 1.04, c, x - s * 0.1, 0.645, 0));
  }
  return bake(g);
};
const cover = () => {
  const g = new THREE.Group(); const c = paint.clay;
  g.add(sharp(W, 0.13, D, c, 0, TOP - 0.065, 0));
  // The dock: a collar around the slot.
  g.add(chip(1.62, 0.012, 0.2, paint.dark, 0, TOP + 0.05, DOCK)); for (const s of [-1, 1]) g.add(sharp(2, 0.1, 0.13, c, 0, TOP + 0.04, DOCK + s * 0.165), sharp(0.19, 0.1, 0.2, c, s * 0.905, TOP + 0.04, DOCK));
  // The keys: one for each function, in a tray of their own.
  g.add(chip(2.44, 0.012, 0.84, paint.shade, 0, TOP + 0.004, 0.42)); for (let i = 0; i < 6; i++) for (let j = 0; j < 2; j++) if (i || j) g.add(sharp(0.34, 0.07, 0.34, c, -1 + i * 0.4, TOP + 0.035, 0.22 + j * 0.4));
  return bake(g);
};
let parts;
export function makeModule({ open = false } = {}) {
  parts ??= [shell(), cover()];
  const g = new THREE.Group(); const skin = matte(ink.grey, 0.6); const lid = new THREE.Group(); lid.add(parts[1].clone(), sharp(0.34, 0.07, 0.34, skin, -1, TOP + 0.035, 0.22));
  g.add(parts[0].clone(), lid, chip(W - 0.05, 0.05, D - 0.05, skin, 0, 1.345, 0));
  const tray = new THREE.Group(); const records = new THREE.Group();
  if (open) {
    tray.add(sharp(W - 0.2, 0.06, D - 0.2, paint.clay));
    for (let i = 0; i < 4; i++) for (let j = 0; j < 3; j++) tray.add(sharp(0.5, 0.12, 0.5, i * 3 + j === 4 ? skin : paint.clay, -0.96 + i * 0.64, 0.09, -0.62 + j * 0.62));
    for (let i = 0; i < 5; i++) records.add(sharp(2.3, 0.86, 0.04, paint.clay, 0, 0, -0.72 + i * 0.36), chip(0.5, 0.1, 0.05, paint.shade, -0.8 + i * 0.36, 0.46, -0.72 + i * 0.36));
    g.add(bake(tray), bake(records));
  }
  const t = sheet(BAY.w, BAY.h, 330);
  const screen = new THREE.Mesh(new THREE.PlaneGeometry(BAY.w, BAY.h), new THREE.MeshBasicMaterial({ map: t.map, toneMapped: false, transparent: true }));
  screen.position.set(0, BAY.y - 0.03, D / 2 - 0.1); g.add(screen);
  // How far the first piece of work is: a bar that grows over its row.
  const bar = new THREE.Mesh(new THREE.PlaneGeometry(1, 1).translate(0.5, 0, 0), new THREE.MeshBasicMaterial({ color: ink.blue, transparent: true, opacity: 0, depthWrite: false, toneMapped: false })); bar.position.set((ROW0.x - BAY.w * 330 / 2) / 330, BAY.y - 0.03 + (BAY.h * 330 / 2 - ROW0.y - ROW0.h / 2) / 330, D / 2 - 0.094); bar.scale.y = ROW0.h / 330; bar.visible = false; g.add(bar);
  g.userData = {
    lid, screen: t, face: screen.material, bar, skin,
    progress(part, seen) { bar.visible = seen > 0.01; bar.scale.x = Math.max(0.001, part * (BAY.w * 330 - ROW0.x * 2) / 330); bar.material.opacity = 0.24 * seen; },
    open(k) {
      const a = smooth(k, 0, 0.55); const b = smooth(k, 0.2, 0.8);
      lid.position.y = a * 2.15; tray.visible = records.visible = k > 0.001;
      tray.position.y = 1.1 + b * 1.05; records.position.y = 0.8 + smooth(k, 0.35, 1) * 0.5;
      return lid.position.y;
    },
  };
  if (open) g.userData.open(0);
  return g;
}

// Draws a Lucide icon (icons.mjs) with its top left corner at x, y.
function drawIcon(g, shapes, x, y, size) {
  g.save(); g.translate(x, y); g.scale(size / 24, size / 24); g.lineWidth = 2; g.lineCap = g.lineJoin = 'round';
  for (const [tag, a] of shapes) {
    const p = new Path2D(tag === 'path' ? a.d : undefined);
    if (tag === 'rect') p.roundRect(+a.x || 0, +a.y || 0, +a.width, +a.height, +a.rx || 0);
    if (tag === 'circle') p.arc(+a.cx, +a.cy, +a.r, 0, 7);
    if (tag === 'line') { p.moveTo(+a.x1, +a.y1); p.lineTo(+a.x2, +a.y2); }
    if (tag === 'polyline' || tag === 'polygon') a.points.trim().split(/[ ,]+/).map(Number).forEach((v, i, all) => { if (i % 2) p[i === 1 ? 'moveTo' : 'lineTo'](all[i - 1], v); });
    g.stroke(p);
  }
  g.restore();
}
// The front of a module, laid out like its card in the Store: on the shelf its icon, name and maker, at work what it is doing.
const ROW0 = { x: 34, y: 84, h: 66, step: 74 };
export function drawScreen({ c, g, map }, { name, icon, by, who, dot, rows, empty }) {
  const w = c.width; const h = c.height; const box = (x, y, bw, bh, r, fill) => { g.fillStyle = fill; g.beginPath(); g.roundRect(x, y, bw, bh, r); g.fill(); };
  g.clearRect(0, 0, w, h); g.textBaseline = 'middle'; g.textAlign = 'left';
  box(0, 0, w, h, 0, rows ? '#fbfbfc' : '#f0f1f3');
  if (!rows) {
    const x = icon ? 232 : 52; g.fillStyle = g.strokeStyle = ink.text; if (icon) drawIcon(g, icon, 50, 84, 144);
    fitText(g, name, w - x - 40, 116, 600); g.fillText(name, x, 126);
    g.globalAlpha = 0.7; fitText(g, by, w - x - 40, 64, 500); g.fillText(by, x + 3, 214); g.globalAlpha = 1;
  } else {
    g.fillStyle = ink.text; g.font = `600 48px ${FONT}`; g.fillText(name, 36, 46);
    g.textAlign = 'right'; g.font = `500 38px ${FONT}`; g.fillStyle = who ? ink.text : ink.soft; g.fillText(who || empty, w - 36, 47);
    if (who) box(w - 36 - g.measureText(who).width - 40, 34, 24, 24, 5, dot);
    g.textAlign = 'left';
    rows.forEach((text, i) => { const y = ROW0.y + i * ROW0.step; box(ROW0.x, y, w - ROW0.x * 2, ROW0.h, 6, '#eaecef'); g.fillStyle = ink.text; fitText(g, text, w - 130, 38, 500); g.fillText(text, ROW0.x + 22, y + 35); });
  }
  // The panel lies deep in the face: its edge casts a soft shade on it.
  const dim = g.createLinearGradient(0, 0, 0, 34); dim.addColorStop(0, '#2b303844'); dim.addColorStop(1, '#2b303800'); g.fillStyle = dim; g.fillRect(0, 0, w, 34);
  const side = g.createLinearGradient(0, 0, 22, 0); side.addColorStop(0, '#2b303830'); side.addColorStop(1, '#2b303800'); g.fillStyle = side; g.fillRect(0, 0, 22, h);
  map.needsUpdate = true;
}

// What joins two modules: a piece of road. A carrier takes each piece of work across; where it is, is a function of distance.
export function makeBelt(length) {
  const g = new THREE.Group(); for (const s of [-1, 1]) g.add(chip(length, 0.05, 0.07, paint.clay, 0, 0.115, s * 0.62)); for (let i = 0; i < 4; i++) g.add(chip(0.34, 0.012, 0.05, paint.shade, (i - 1.5) * length / 4, 0.094, 0)); bake(g);
  g.userData = { length, at(p, object) { object.position.set(p - length / 2 - 0.45, 0.09, 0); } };
  return g;
}
export function makeCarrier(load = 0) {
  const g = new THREE.Group(); g.add(sharp(0.86, 0.13, 0.66, paint.clay, 0, 0.17, 0), chip(0.03, 0.05, 0.4, paint.dark, 0.43, 0.18, 0), ...[-0.27, 0.27].flatMap(x => [-0.3, 0.3].flatMap(z => wheel(0.1, x, 0.1, z, 0.1))));
  if (load) g.add(sharp(0.74, load, 0.56, paint.clay, -0.02, 0.24 + load / 2, 0), chip(0.75, 0.02, 0.57, paint.shade, -0.02, 0.24 + load * 0.72, 0));
  else g.add(sharp(0.62, 0.05, 0.5, paint.clay, -0.02, 0.27, 0), chip(0.3, 0.012, 0.07, paint.blue, -0.1, 0.3, -0.12), chip(0.42, 0.012, 0.04, paint.shade, -0.04, 0.3, 0.02), chip(0.42, 0.012, 0.04, paint.shade, -0.04, 0.3, 0.12));
  return bake(g);
}
// Roads lie a little above the floor. They share one height and one white, so where two meet they simply join.
const HIGH = 0.09;
export function makeRoad(points, wide, round = 2.4) {
  const path = new THREE.CurvePath(); const v = points.map(([x, z]) => new THREE.Vector2(x, z)); let from = v[0];
  v.forEach((p, i) => { if (!i) return; const next = v[i + 1]; if (!next) { path.add(new THREE.LineCurve(from, p)); return; } const r = Math.min(round, p.distanceTo(v[i - 1]) / 2, p.distanceTo(next) / 2); const a = p.clone().add(v[i - 1].clone().sub(p).setLength(r)); const b = p.clone().add(next.clone().sub(p).setLength(r)); path.add(new THREE.LineCurve(from, a)); path.add(new THREE.QuadraticBezierCurve(a, p, b)); from = b; });
  const line = path.curves.flatMap((c, i) => c.getPoints(c.isLineCurve ? 1 : 12).slice(i ? 1 : 0)); const left = []; const right = [];
  line.forEach((p, i) => { const t = line[Math.min(line.length - 1, i + 1)].clone().sub(line[Math.max(0, i - 1)]).normalize(); left.push(new THREE.Vector2(p.x - t.y * wide / 2, -(p.y + t.x * wide / 2))); right.push(new THREE.Vector2(p.x + t.y * wide / 2, -(p.y - t.x * wide / 2))); });
  const m = new THREE.Mesh(new THREE.ExtrudeGeometry(new THREE.Shape([...left, ...right.reverse()]), { depth: HIGH, bevelEnabled: false }).rotateX(-Math.PI / 2), paint.clay); m.castShadow = m.receiveShadow = true; m.userData.path = path; return m;
}

// The label that says how a module is given, on a corner of its front.
export function makePrice() {
  const g = new THREE.Group(); const t = sheet(1.1, 0.42, 300); g.add(sharp(1.12, 0.42, 0.06, paint.clay), chip(1.12, 0.05, 0.062, matte(ink.own), 0, -0.2, 0)); bake(g);
  const face = new THREE.Mesh(new THREE.PlaneGeometry(1.1, 0.42), new THREE.MeshBasicMaterial({ map: t.map, transparent: true, toneMapped: false })); face.position.z = 0.035; g.add(face);
  g.userData.draw = text => { const { c, g: x, map } = t; x.clearRect(0, 0, c.width, c.height); x.fillStyle = ink.text; x.textAlign = 'center'; x.textBaseline = 'middle'; fitText(x, text, c.width - 40, 66, 600); x.fillText(text, c.width / 2, c.height / 2 + 3); map.needsUpdate = true; };
  return g;
}

// ---- The direction: models, each beside a module of its own. ----
const put = (m, x = 0, y = 0, z = 0, rx = 0, ry = 0, rz = 0) => { m.position.set(x, y, z); m.rotation.set(rx, ry, rz); return m; };
const ob = (w, h, d, ...at) => put(block(w, h, d, 0.03, paint.clay), ...at);
const dk = (w, h, d, ...at) => put(chip(w, h, d, paint.dark), ...at);
const cy = (r, h, ...at) => { const m = new THREE.Mesh(new THREE.CylinderGeometry(r, r, h, 32), paint.clay); m.castShadow = m.receiveShadow = true; return put(m, ...at); };
const box = (x, y, z, long = 2.4) => [ob(long, 0.95, 0.95, x, y, z), ...Array.from({ length: Math.round(long / 0.2) - 1 }, (_, i) => [-1, 1].map(s => put(chip(0.08, 0.8, 0.04, paint.clay), x - long / 2 + 0.2 + i * 0.2, y, z + s * 0.48))).flat()];
// A lorry, its nose towards +x.
export const makeTruck = () => bake(new THREE.Group().add(
  ob(5, 2.05, 1.8, -1.3, 1.85, 0), ...Array.from({ length: 11 }, (_, i) => [-1, 1].map(s => put(chip(0.04, 1.85, 0.03, paint.shade), -3.55 + i * 0.45, 1.85, s * 0.905))).flat(), ob(6.6, 0.2, 1.2, -0.4, 0.68, 0),
  ob(1.3, 1.5, 1.7, 2.25, 1.55, 0), ob(1.1, 0.5, 1.6, 2.1, 2.5, 0, 0, 0, 0.12), ob(0.5, 0.75, 1.7, 3, 1, 0), dk(0.03, 0.62, 1.4, 2.91, 1.85, 0), ...[-1, 1].flatMap(s => [dk(0.6, 0.5, 0.03, 2.4, 1.85, s * 0.855), ob(0.12, 0.42, 0.1, 2.85, 1.85, s * 1), dk(0.03, 0.12, 0.3, 3.26, 0.95, s * 0.6)]), dk(0.03, 0.26, 0.7, 3.26, 1.05, 0),
  ...[-3.1, -2.2, 0.9, 2.65].flatMap(x => [-0.76, 0.76].flatMap(z => wheel(0.42, x, 0.42, z, 0.28)))));
export function makeModels() {
  const group = (...parts) => { const g = new THREE.Group(); g.add(...parts); return bake(g); };
  const seat = () => [parts[0].clone(), parts[1].clone(), sharp(1.4, 1.2, 0.15, paint.clay, 0, 2.05, DOCK)];
  const joint = (r, h, x, y) => [cy(r, h, x, y, 0, Math.PI / 2), cy(r * 0.5, h + 0.08, x, y, 0, Math.PI / 2)];
  const arm = group(...seat(), cy(0.95, 0.16, 3, 0.08, 0), cy(0.75, 0.4, 3, 0.3, 0), cy(0.5, 0.6, 3, 0.8, 0), ...joint(0.44, 0.7, 3, 1.1), ob(0.42, 2.1, 0.42, 3.35, 2.05, 0, 0, 0, -0.32), ...joint(0.38, 0.64, 3.72, 3.1), ob(2.1, 0.36, 0.36, 4.6, 3.4, 0, 0, 0, 0.32), ...joint(0.28, 0.54, 5.55, 3.7), ob(0.22, 0.9, 0.22, 5.6, 3.1, 0), ob(0.8, 0.12, 0.3, 5.6, 2.65, 0), dk(0.08, 0.42, 0.24, 5.28, 2.4, 0), dk(0.08, 0.42, 0.24, 5.92, 2.4, 0), ob(1.6, 0.5, 1.4, 5.6, 0.25, 0), ob(0.6, 0.6, 0.6, 5.6, 0.8, 0));
  const human = group(...seat(), ob(0.62, 0.66, 0.6, 3, 4.3, 0), dk(0.5, 0.18, 0.04, 3, 4.36, 0.3), cy(0.16, 0.3, 3, 3.9, 0), ob(1.2, 1.2, 0.62, 3, 3.2, 0), ob(0.7, 0.4, 0.5, 3, 2.5, 0), ob(0.9, 0.36, 0.52, 3, 2.2, 0), ...[-1, 1].flatMap(s => [ob(0.4, 0.95, 0.44, 3 + s * 0.27, 1.55, 0), ...joint(0.17, 0.46, 3 + s * 0.27, 1.02).map(m => { m.rotation.set(0, 0, Math.PI / 2); return m; }), ob(0.34, 0.85, 0.38, 3 + s * 0.27, 0.56, 0), ob(0.42, 0.16, 0.76, 3 + s * 0.27, 0.08, 0.12), cy(0.24, 0.3, 3 + s * 0.74, 3.62, 0, 0, 0, Math.PI / 2), ob(0.3, 0.95, 0.34, 3 + s * 0.84, 3.15, 0, 0, 0, s * 0.12)]), ob(0.26, 0.26, 0.95, 2.05, 2.66, 0.45), ob(0.26, 0.26, 0.95, 3.95, 2.66, 0.45), ...box(3, 2.66, 1.3, 1.6).slice(0, 1));
  const crates = []; for (let i = 0; i < 4; i++) for (let j = 0; j < 3 - (i % 2); j++) crates.push(...box(3.5 + i * 2.5, 0.48 + j * 0.97, 2.6));
  const port = group(...seat(), ...[4, 9].flatMap(x => [ob(0.36, 7.4, 0.36, x, 3.7, -1.6), ob(0.36, 7.4, 0.36, x, 3.7, 1.2), ob(0.3, 0.3, 2.8, x, 5.4, -0.2), ob(0.2, 3.1, 0.2, x, 3.9, -0.2, 0.9), ...[-1.6, 1.2].flatMap(z => wheel(0.26, x, 0.2, z, 0.5))]), ob(5.4, 0.44, 0.44, 6.5, 7.3, 1.2), ob(5.4, 0.44, 0.44, 6.5, 7.3, -1.6), ob(0.24, 0.5, 13, 6.1, 7.8, -3.4), ob(0.24, 0.5, 13, 6.9, 7.8, -3.4), ...Array.from({ length: 12 }, (_, i) => ob(0.9, 0.12, 0.12, 6.5, 7.8, 2.6 - i * 1.08)), ob(1.1, 0.8, 1.1, 6.5, 7.1, -5), dk(0.05, 2.8, 0.05, 6.1, 5.4, -5), dk(0.05, 2.8, 0.05, 6.9, 5.4, -5), ...box(6.5, 3.6, -5), ...crates,
    ob(11, 1.2, 3.4, 7, 0.6, -6.6), ob(11.3, 0.2, 3.6, 7, 1.25, -6.6), ob(1.6, 1.9, 2.4, 2.8, 2.3, -6.6), ob(1.3, 0.5, 2.8, 2.9, 3.4, -6.6), dk(0.03, 0.3, 2, 3.61, 2.8, -6.6), cy(0.26, 1, 2.3, 4, -6.6), ...box(9, 1.85, -6), ...box(9, 1.85, -7.2), ...box(11.4, 1.85, -6), ...box(11.4, 1.85, -7.2), ...box(11.4, 2.82, -7.2));
  const lorry = makeTruck(); lorry.position.set(6, 0, 0); const truck = group(...seat(), lorry);
  const market = group(...seat(), ob(5.2, 0.2, 1.6, 4.6, 0.1, 0), ...[1.2, 1.7, 1.4, 2.3, 2, 3].map((h, i) => ob(0.54, h, 0.7, 2.6 + i * 0.78, h / 2 + 0.2, 0)));
  const mill = group(...seat(), ob(3, 0.5, 2.4, 3.9, 0.25, 0), ob(2.4, 0.2, 1.4, 3.9, 0.6, 0.2), ...[-1, 1].map(s => ob(0.36, 3.2, 0.5, 3.9 + s * 1.3, 2, -0.7)), ob(3, 0.5, 0.5, 3.9, 3.4, -0.7), ob(0.7, 1.1, 0.6, 3.6, 3, -0.3), put(new THREE.Mesh(new THREE.ConeGeometry(0.18, 0.5, 20), paint.dark), 3.6, 2.2, -0.3, Math.PI), cy(0.7, 0.8, 3.7, 1.1, 0.1), cy(0.45, 0.3, 3.7, 1.6, 0.1));
  return { mill, arm, human, port, truck, market };
}
export function makeTag(text, plate = false) {
  const t = sheet(6, 0.9, 110); const { g, c, map } = t; g.font = `600 62px ${FONT}`; g.textAlign = 'center'; g.textBaseline = 'middle'; if (plate) { const w = g.measureText(text).width + 56; g.fillStyle = '#ffffff'; g.strokeStyle = ink.line; g.lineWidth = 3; g.beginPath(); g.roundRect((c.width - w) / 2, 4, w, c.height - 8, 16); g.fill(); g.stroke(); } g.fillStyle = ink.text; g.fillText(text, c.width / 2, c.height / 2 + 2); map.needsUpdate = true;
  const s = new THREE.Sprite(new THREE.SpriteMaterial({ map, transparent: true, depthTest: false, toneMapped: false })); s.scale.set(6, 0.9, 1); return s;
}
