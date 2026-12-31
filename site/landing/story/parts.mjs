// The solid things on the stage: modules, the agents that plug into them, belts, the price label,
// and the outlines of what a module may one day run.
import * as THREE from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';

export const lerp = (a, b, t) => a + (b - a) * t;
export const clamp = t => Math.min(1, Math.max(0, t));
export const smooth = (t, a = 0, b = 1) => { const x = clamp((t - a) / (b - a)); return x * x * (3 - 2 * x); };
const FONT = '"IBM Plex Sans", sans-serif';

// The panel's own colours. Blue is what is chosen, orange the visitor's own place; the rest stays quiet.
export const ink = { text: '#14181f', soft: '#565d69', line: '#cdd2da', ground: '#f5f6f8', white: '#ffffff', navy: '#0f2350', blue: '#1f4b99', pale: '#dfe7f5', own: '#f5620f' };
export const matte = (color, roughness = 0.62) => new THREE.MeshStandardMaterial({ color, roughness });
export const paint = { white: matte(ink.white), dark: matte(ink.navy), blue: matte(ink.blue), pale: matte(ink.pale), own: matte(ink.own) };
const hair = new THREE.LineBasicMaterial({ color: ink.text, transparent: true, opacity: 0.3 });

export function block(w, h, d, r, material, x = 0, y = 0, z = 0) {
  const m = new THREE.Mesh(new RoundedBoxGeometry(w, h, d, 2, Math.min(r, w / 2, h / 2, d / 2)), material);
  m.position.set(x, y, z); m.castShadow = m.receiveShadow = true; return m;
}
// A sharp thing: the narrowest bevel that still catches the light, and a hairline on every edge, like the panel's boxes.
const sharp = (w, h, d, material, x = 0, y = 0, z = 0) => {
  const g = new THREE.Group(); const l = new THREE.LineSegments(new THREE.EdgesGeometry(new THREE.BoxGeometry(w + 0.004, h + 0.004, d + 0.004)), hair); l.position.set(x, y, z);
  g.add(block(w, h, d, 0.014, material, x, y, z), l); return g;
};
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

// An agent is a card: its colour, and its name on both faces.
export function makeAgent({ name, color, ink: letters = '#ffffff' }) {
  const g = new THREE.Group(); g.add(sharp(1.5, 1.56, 0.13, matte(color, 0.5), 0, 0.78, 0)); bake(g);
  const t = sheet(1.4, 1.2, 260);
  const face = new THREE.MeshBasicMaterial({ map: t.map, transparent: true, toneMapped: false });
  for (const s of [0, 1]) { const p = new THREE.Mesh(new THREE.PlaneGeometry(1.4, 1.2), face); p.position.set(0, 0.93, s ? -0.07 : 0.07); p.rotation.y = s ? Math.PI : 0; g.add(p); }
  g.userData.draw = (text = name) => {
    const { c, g: x } = t; x.clearRect(0, 0, c.width, c.height); x.fillStyle = letters; x.textBaseline = 'middle'; x.textAlign = 'left';
    const lines = text.length > 9 ? text.split(' ') : [text];
    fitText(x, lines.reduce((a, b) => (a.length > b.length ? a : b)), c.width - 56, lines.length > 1 ? 68 : 80, 600);
    lines.forEach((l, i) => x.fillText(l, 26, 56 + i * 70)); t.map.needsUpdate = true;
  };
  g.userData.draw();
  return g;
}

// A module: one plain box with a slot on top. Its front is its label, or the work it is doing. Open, it
// shows what is inside: the functions as a plate of squares, the records as cards.
export const TOP = 1.5;
const W = 2.9; const D = 2.1;
export function makeModule({ open = false, coat } = {}) {
  const g = new THREE.Group(); const skin = coat || matte(ink.white);
  g.add(sharp(W, 1.3, D, skin, 0, 0.65, 0));
  if (open) bake(g);
  const lid = new THREE.Group(); g.add(lid);
  lid.add(sharp(W, 0.17, D, skin, 0, TOP - 0.085, 0), block(1.6, 0.012, 0.17, 0.004, paint.dark, 0, TOP + 0.002, 0));
  g.add(block(W - 0.06, 0.1, D - 0.06, 0.004, paint.dark, 0, 1.3, 0));
  bake(open ? lid : g);
  const tray = new THREE.Group(); const records = new THREE.Group();
  if (open) {
    tray.add(sharp(W - 0.2, 0.06, D - 0.2, paint.pale));
    for (let i = 0; i < 4; i++) for (let j = 0; j < 3; j++) tray.add(sharp(0.5, 0.08, 0.5, i * 3 + j === 4 ? paint.blue : paint.white, -0.96 + i * 0.64, 0.07, -0.62 + j * 0.62));
    for (let i = 0; i < 5; i++) records.add(sharp(2.3, 0.86, 0.03, paint.white, 0, 0, -0.72 + i * 0.36));
    g.add(bake(tray), bake(records));
  }
  const t = sheet(W, 1.3, 330);
  const screen = new THREE.Mesh(new THREE.PlaneGeometry(W, 1.3), new THREE.MeshBasicMaterial({ map: t.map, toneMapped: false, transparent: true }));
  screen.position.set(0, 0.65, D / 2 + 0.008); g.add(screen);
  g.userData = {
    lid, screen: t, skin,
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
export function drawScreen({ c, g, map }, { name, icon, by, who, dot, rows, empty, ink: letters = ink.text, plate = ink.pale, mark = ink.blue }) {
  const w = c.width; const h = c.height; const box = (x, y, bw, bh, r, fill) => { g.fillStyle = fill; g.beginPath(); g.roundRect(x, y, bw, bh, r); g.fill(); };
  g.clearRect(0, 0, w, h); g.textBaseline = 'middle'; g.textAlign = 'left';
  if (!rows) {
    if (icon) { box(56, 56, 168, 168, 22, plate); g.strokeStyle = mark; drawIcon(g, icon, 90, 90, 100); }
    g.fillStyle = letters; fitText(g, name, w - 110, 108, 600); g.fillText(name, 54, 298);
    g.globalAlpha = 0.72; fitText(g, by, 600, 66, 500); g.fillText(by, icon ? 254 : 56, icon ? 142 : 104); g.globalAlpha = 1;
  } else {
    box(36, 36, w - 72, h - 72, 18, '#ffffff');
    g.fillStyle = ink.text; g.font = `600 52px ${FONT}`; g.fillText(name, 66, 88);
    g.textAlign = 'right'; g.font = `500 40px ${FONT}`; g.fillStyle = who ? ink.text : '#9a4a07'; g.fillText(who || empty, w - 66, 90);
    if (who) box(w - 66 - g.measureText(who).width - 44, 76, 26, 26, 6, dot);
    g.textAlign = 'left';
    rows.forEach(([text, part], i) => {
      const y = 134 + i * 82; box(60, y, w - 120, 70, 10, '#eef0f3');
      if (part > 0) box(60, y, Math.max(24, (w - 120) * Math.min(1, part)), 70, 10, part >= 1 ? '#c5e8d8' : '#bfd0ee');
      g.fillStyle = ink.text; fitText(g, text, w - 170, 40, 500); g.fillText(text, 84, y + 37);
    });
  }
  map.needsUpdate = true;
}

// What joins two modules: a flat strip on the floor. What it carries is a function of distance.
export function makeBelt(length) {
  const g = new THREE.Group(); g.add(sharp(length, 0.05, 0.84, paint.blue, 0, 0.025, 0)); bake(g);
  g.userData = { length, at(p, object) { object.position.set(p - length / 2, 0.09, 0); } };
  return g;
}
export function makePiece() { return bake(new THREE.Group().add(sharp(0.6, 0.06, 0.6, paint.white), block(0.3, 0.02, 0.07, 0.004, paint.blue, -0.08, 0.035, -0.12), block(0.42, 0.02, 0.04, 0.004, paint.pale, -0.02, 0.035, 0.06))); }

// The label that says how a module is given, on a corner of its front.
export function makePrice() {
  const g = new THREE.Group(); const t = sheet(1.1, 0.42, 300); g.add(sharp(1.12, 0.42, 0.04, paint.dark)); bake(g);
  const face = new THREE.Mesh(new THREE.PlaneGeometry(1.1, 0.42), new THREE.MeshBasicMaterial({ map: t.map, transparent: true, toneMapped: false })); face.position.z = 0.03; g.add(face);
  g.userData.draw = text => { const { c, g: x, map } = t; x.clearRect(0, 0, c.width, c.height); x.fillStyle = '#ffffff'; x.textAlign = 'center'; x.textBaseline = 'middle'; fitText(x, text, c.width - 40, 66, 600); x.fillText(text, c.width / 2, c.height / 2 + 3); map.needsUpdate = true; };
  return g;
}

// ---- The direction: drawn, not built. ----
const glass = new THREE.MeshBasicMaterial({ color: ink.blue, transparent: true, opacity: 0.05, depthWrite: false });
const line = new THREE.LineBasicMaterial({ color: ink.blue, transparent: true, opacity: 0.85 });
const ghost = { glass, line };
const outline = (geo, x = 0, y = 0, z = 0, rx = 0, ry = 0, rz = 0) => {
  const g = new THREE.Group(); g.add(new THREE.Mesh(geo, glass), new THREE.LineSegments(new THREE.EdgesGeometry(geo, 24), line)); g.position.set(x, y, z); g.rotation.set(rx, ry, rz); return g;
};
const ob = (w, h, d, ...at) => outline(new THREE.BoxGeometry(w, h, d), ...at);
const cy = (r, h, ...at) => outline(new THREE.CylinderGeometry(r, r, h, 20), ...at);
export function makeGhosts() {
  const group = (...parts) => { const g = new THREE.Group(); g.add(...parts); return bake(g); };
  const seat = () => [ob(2.9, 1.5, 2.1, 0, 0.75, 0), ob(1.4, 1.2, 0.44, 0, 2.1, 0)];
  const arm = group(...seat(), cy(0.75, 0.4, 3, 0.2, 0), cy(0.5, 0.6, 3, 0.7, 0), ob(0.42, 2.4, 0.42, 3.35, 1.95, 0, 0, 0, -0.32), cy(0.36, 0.6, 3.72, 3.1, 0, Math.PI / 2), ob(2.1, 0.36, 0.36, 4.6, 3.4, 0, 0, 0, 0.32), cy(0.26, 0.5, 5.55, 3.7, 0, Math.PI / 2), ob(0.22, 0.9, 0.22, 5.6, 3.1, 0), ob(0.7, 0.1, 0.24, 5.6, 2.65, 0), ob(0.08, 0.4, 0.24, 5.3, 2.4, 0), ob(0.08, 0.4, 0.24, 5.9, 2.4, 0));
  const human = group(...seat(), ob(0.62, 0.66, 0.6, 3, 4.3, 0), ob(0.44, 0.16, 0.06, 3, 4.36, 0.32), ob(1.2, 1.4, 0.62, 3, 3.1, 0), ob(0.9, 0.36, 0.52, 3, 2.2, 0), ...[-1, 1].flatMap(s => [ob(0.4, 1.05, 0.44, 3 + s * 0.27, 1.5, 0), ob(0.36, 0.9, 0.4, 3 + s * 0.27, 0.55, 0), ob(0.42, 0.14, 0.72, 3 + s * 0.27, 0.07, 0.12), ob(0.3, 1, 0.34, 3 + s * 0.82, 3.2, 0, 0, 0, s * 0.14)]), ob(0.26, 0.26, 0.95, 2.05, 2.66, 0.45), ob(0.26, 0.26, 0.95, 3.95, 2.66, 0.45));
  const crates = []; for (let i = 0; i < 4; i++) for (let j = 0; j < 3 - (i % 2); j++) crates.push(ob(2.3, 0.95, 0.95, 3.5 + i * 2.5, 0.5 + j, 2.6));
  const port = group(...seat(), ...[4, 9].flatMap(x => [ob(0.34, 7.4, 0.34, x, 3.7, -1.6), ob(0.34, 7.4, 0.34, x, 3.7, 1.2), ob(0.3, 0.3, 2.8, x, 5.4, -0.2)]), ob(5.4, 0.44, 0.44, 6.5, 7.3, 1.2), ob(5.4, 0.44, 0.44, 6.5, 7.3, -1.6), ob(0.6, 0.5, 13, 6.5, 7.8, -3.4), ob(1.1, 0.8, 1.1, 6.5, 7.1, -5), ob(0.06, 2.8, 0.06, 6.1, 5.4, -5), ob(0.06, 2.8, 0.06, 6.9, 5.4, -5), ob(2.3, 0.95, 0.95, 6.5, 3.6, -5), ...crates, ob(11, 1.5, 3.4, 7, 0.75, -6.6), ob(1.6, 1.9, 2.4, 2.8, 2.4, -6.6), ob(2.3, 0.95, 0.95, 9, 2, -6), ob(2.3, 0.95, 0.95, 11, 2, -6));
  const truck = group(...seat(), ob(4.6, 2, 1.8, 5, 1.6, 0), ob(1.35, 1.6, 1.7, 8.2, 1.35, 0), ob(0.05, 0.7, 1.4, 8.9, 1.7, 0), ...[3.4, 4.2, 6.6, 8.3].flatMap(x => [cy(0.42, 0.3, x, 0.42, 0.75, Math.PI / 2), cy(0.42, 0.3, x, 0.42, -0.75, Math.PI / 2)]));
  const market = group(...seat(), ...[[1.2, 0.8], [1.6, 1], [1.1, 1.7], [1.8, 1.9], [1.3, 2.8], [1.9, 3]].flatMap(([h, y], i) => [ob(0.44, h, 0.44, 2.6 + i * 0.78, y + 0.3, 0), ob(0.03, h + 1, 0.03, 2.6 + i * 0.78, y + 0.3, 0)]));
  const mill = group(...seat(), ob(3, 0.3, 2.4, 3.9, 0.5, 0), ...[-1, 1].map(s => ob(0.3, 3.2, 0.3, 3.9 + s * 1.3, 2, -0.7)), ob(2.9, 0.4, 0.4, 3.9, 3.4, -0.7), ob(0.6, 0.9, 0.6, 3.6, 3, -0.3), outline(new THREE.ConeGeometry(0.2, 0.5, 12), 3.6, 2.3, -0.3, Math.PI), cy(0.7, 0.8, 3.7, 1.05, 0));
  return { mill, arm, human, port, truck, market, ghost };
}
export function makeTag(text, plate = false) {
  const t = sheet(6, 0.9, 110); const { g, c, map } = t; g.font = `600 62px ${FONT}`; g.textAlign = 'center'; g.textBaseline = 'middle'; if (plate) { const w = g.measureText(text).width + 56; g.fillStyle = '#ffffff'; g.strokeStyle = ink.line; g.lineWidth = 3; g.beginPath(); g.roundRect((c.width - w) / 2, 4, w, c.height - 8, 16); g.fill(); g.stroke(); } g.fillStyle = ink.text; g.fillText(text, c.width / 2, c.height / 2 + 2); map.needsUpdate = true;
  const s = new THREE.Sprite(new THREE.SpriteMaterial({ map, transparent: true, depthTest: false, toneMapped: false })); s.scale.set(6, 0.9, 1); return s;
}
