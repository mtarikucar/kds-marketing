// The solid things on the stage: modules, the agents that plug into them, belts, the price tag,
// and the outlines of what a module may one day run.
import * as THREE from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';

export const lerp = (a, b, t) => a + (b - a) * t;
export const clamp = t => Math.min(1, Math.max(0, t));
export const smooth = (t, a = 0, b = 1) => { const x = clamp((t - a) / (b - a)); return x * x * (3 - 2 * x); };
const FONT = '"IBM Plex Sans", sans-serif';

const matte = (color, roughness = 0.42) => new THREE.MeshPhysicalMaterial({ color, roughness, clearcoat: 0.35, clearcoatRoughness: 0.3 });
export const paint = { shell: matte('#eceff5'), lid: matte('#f7f8fb'), dark: matte('#17233d', 0.5), key: matte('#ffffff', 0.35), blue: matte('#3f74d6', 0.35), gold: new THREE.MeshStandardMaterial({ color: '#e3b04b', roughness: 0.3, metalness: 0.9 }), belt: matte('#22345c', 0.75), rail: matte('#cfd7e6', 0.4), amber: matte('#f0a92e', 0.4) };

export function block(w, h, d, r, material, x = 0, y = 0, z = 0) {
  const m = new THREE.Mesh(new RoundedBoxGeometry(w, h, d, Math.max(w, h, d) > 1 ? 4 : 1, Math.min(r, w / 2, h / 2, d / 2)), material);
  m.position.set(x, y, z); m.castShadow = m.receiveShadow = true; return m;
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

// An agent is a cartridge: its name on both faces, contacts below.
export function makeAgent({ name, color, ink = '#ffffff' }) {
  const g = new THREE.Group();
  const skin = new THREE.MeshPhysicalMaterial({ color, roughness: 0.3, clearcoat: 1, clearcoatRoughness: 0.08 });
  g.add(block(1.5, 1.32, 0.46, 0.14, skin, 0, 0.96, 0));
  g.add(block(1.16, 0.4, 0.28, 0.04, paint.dark, 0, 0.18, 0));
  for (let i = 0; i < 6; i++) for (const s of [-1, 1]) g.add(block(0.1, 0.26, 0.02, 0.008, paint.gold, -0.425 + i * 0.17, 0.15, s * 0.142));
  bake(g);
  const t = sheet(1.4, 1.2, 260);
  const face = new THREE.MeshBasicMaterial({ map: t.map, transparent: true, toneMapped: false });
  for (const s of [0, 1]) { const p = new THREE.Mesh(new THREE.PlaneGeometry(1.4, 1.2), face); p.position.set(0, 0.96, s ? -0.234 : 0.234); p.rotation.y = s ? Math.PI : 0; g.add(p); }
  g.userData.draw = (text = name) => {
    const { c, g: x } = t; x.clearRect(0, 0, c.width, c.height); x.fillStyle = ink; x.strokeStyle = ink; x.textBaseline = 'middle'; x.textAlign = 'center';
    const lines = text.length > 9 ? text.split(' ') : [text];
    const longest = lines.reduce((a, b) => (a.length > b.length ? a : b));
    fitText(x, longest, c.width - 56, lines.length > 1 ? 68 : 84, 600);
    lines.forEach((l, i) => x.fillText(l, c.width / 2, c.height * 0.52 + (i - (lines.length - 1) / 2) * 72));
    x.globalAlpha = 0.55; x.lineWidth = 5; x.lineCap = 'round';
    for (const y of [36, 54]) { x.beginPath(); x.moveTo(c.width / 2 - 46, y); x.lineTo(c.width / 2 + 46, y); x.stroke(); }
    x.globalAlpha = 1; t.map.needsUpdate = true;
  };
  g.userData.draw();
  return g;
}

// A module: a case with the records in it, a tray of functions, a lid with the socket, a screen.
export const TOP = 1.62;
export function makeModule({ open = false, still = false } = {}) {
  const g = new THREE.Group(); const W = 2.9; const D = 2.1; const skin = open ? { shell: matte('#eceff5'), lid: matte('#f7f8fb') } : paint;
  g.add(block(W + 0.24, 0.16, D + 0.24, 0.07, paint.dark, 0, 0.08, 0));
  g.add(block(W, 1.16, D, 0.16, skin.shell, 0, 0.72, 0));
  for (const s of [-1, 1]) g.add(block(0.05, 0.62, 1.1, 0.025, paint.dark, s * W / 2, 0.5, 0));
  g.add(block(1.1, 0.62, 0.05, 0.025, paint.dark, 0, 0.5, -D / 2));
  if (!still) bake(g);
  const lid = new THREE.Group(); g.add(lid);
  lid.add(block(W, 0.34, D, 0.15, skin.lid, 0, TOP - 0.17, 0));
  lid.add(block(1.72, 0.07, 0.7, 0.035, paint.blue, 0, TOP, 0), block(1.3, 0.05, 0.4, 0.02, paint.dark, 0, TOP + 0.03, 0)); bake(still ? g : lid);
  const tray = new THREE.Group(); const records = new THREE.Group();
  if (open) {
    tray.add(block(W - 0.24, 0.14, D - 0.24, 0.06, paint.blue, 0, 0, 0));
    for (let i = 0; i < 5; i++) for (let j = 0; j < 3; j++) tray.add(block(0.4, 0.16, 0.42, 0.06, (i * 3 + j) % 7 === 3 ? paint.amber : paint.key, -0.96 + i * 0.48, 0.13, -0.54 + j * 0.54));
    for (let i = 0; i < 7; i++) { const card = block(2.1, 0.8, 0.07, 0.03, i % 3 === 1 ? paint.blue : paint.key, 0, 0, -0.72 + i * 0.24); card.rotation.x = -0.12; records.add(card); }
    g.add(bake(tray), bake(records));
  }
  const t = sheet(2.46, 0.98, 360);
  const screen = new THREE.Mesh(new THREE.PlaneGeometry(2.46, 0.98), new THREE.MeshBasicMaterial({ map: t.map, toneMapped: false, transparent: true }));
  screen.position.set(0, 0.76, D / 2 + 0.006); g.add(screen);
  g.userData = {
    lid, screen: t, skin,
    open(k) {
      const a = smooth(k, 0, 0.55); const b = smooth(k, 0.2, 0.8);
      lid.position.y = a * 2.15; tray.visible = records.visible = k > 0.001;
      tray.position.y = 1.2 + b * 1.05; records.position.y = 0.86 + smooth(k, 0.35, 1) * 0.5;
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
// The front of a module: on the shelf its name and maker, at work what it is doing.
export function drawScreen({ c, g, map }, { name, icon, by, who, dot, rows, empty, ground = '#10203f', ink = '#ffffff' }) {
  const w = c.width; const h = c.height;
  g.clearRect(0, 0, w, h); g.fillStyle = ground; g.beginPath(); g.roundRect(0, 0, w, h, 34); g.fill();
  g.textBaseline = 'middle'; g.textAlign = 'left'; g.fillStyle = g.strokeStyle = ink;
  if (!rows) {
    if (icon) drawIcon(g, icon, 44, 48, 116);
    const x = icon ? 196 : 48;
    fitText(g, name, w - x - 40, 118, 600); g.fillText(name, x, 112);
    g.globalAlpha = 0.72; fitText(g, by, w - 100, 58, 500);
    if (dot) { g.save(); g.globalAlpha = 1; g.fillStyle = dot; g.beginPath(); g.arc(66, 256, 20, 0, 7); g.fill(); g.restore(); }
    g.fillText(by, dot ? 104 : 48, 259); g.globalAlpha = 1;
  } else {
    g.font = `600 56px ${FONT}`; g.fillText(name, 40, 56);
    g.textAlign = 'right'; g.font = `500 42px ${FONT}`; g.fillStyle = who ? '#fff' : '#ffc466'; g.fillText(who || empty, w - 40, 58);
    if (who) { const x = w - 40 - g.measureText(who).width - 30; g.fillStyle = dot; g.beginPath(); g.arc(x, 57, 14, 0, 7); g.fill(); g.strokeStyle = '#ffffffaa'; g.lineWidth = 3; g.stroke(); }
    g.textAlign = 'left';
    rows.forEach(([text, part], i) => {
      const y = 134 + i * 78; g.fillStyle = '#ffffff14'; g.beginPath(); g.roundRect(28, y - 32, w - 56, 66, 14); g.fill();
      if (part > 0) { g.fillStyle = part >= 1 ? '#17936b' : '#3f74d6'; g.beginPath(); g.roundRect(28, y - 32, Math.max(28, (w - 56) * Math.min(1, part)), 66, 14); g.fill(); }
      g.fillStyle = '#fff'; fitText(g, text, w - 120, 40, 500); g.fillText(text, 52, y + 2);
    });
  }
  map.needsUpdate = true;
}

// A belt follows straight runs between points on the floor; what it carries is a function of distance.
export function makeBelt(points, y = 0.3) {
  const g = new THREE.Group(); const runs = []; let length = 0;
  for (let i = 1; i < points.length; i++) {
    const [ax, az] = points[i - 1]; const [bx, bz] = points[i]; const l = Math.hypot(bx - ax, bz - az); const turn = Math.atan2(bx - ax, bz - az);
    runs.push({ ax, az, bx, bz, l, turn, from: length }); length += l;
    const run = new THREE.Group(); run.position.set((ax + bx) / 2, 0, (az + bz) / 2); run.rotation.y = turn;
    run.add(block(0.86, 0.1, l + 0.86, 0.05, paint.belt, 0, y - 0.05, 0));
    for (const s of [-1, 1]) run.add(block(0.07, 0.2, l + (points.length > 2 ? 0 : 0.86), 0.03, paint.rail, s * 0.46, y - 0.04, 0));
    run.add(block(0.5, y - 0.1, l * 0.86, 0.04, paint.dark, 0, (y - 0.1) / 2, 0));
    g.add(run);
  }
  bake(g);
  g.userData = { length, at(p, object) { const r = runs.findLast(q => p >= q.from) || runs[0]; const k = (p - r.from) / r.l; object.position.set(lerp(r.ax, r.bx, k), y + 0.05, lerp(r.az, r.bz, k)); object.rotation.y = r.turn; } };
  return g;
}

const work = [paint.key, paint.blue, paint.amber].map(m => m);
export function makePiece(i) {
  const g = new THREE.Group();
  g.add(block(0.56, 0.1, 0.68, 0.045, paint.key, 0, 0, 0), block(0.4, 0.03, 0.26, 0.012, work[1 + (i % 2)], 0, 0.06, 0.12), block(0.4, 0.03, 0.05, 0.012, paint.rail, 0, 0.055, -0.09), block(0.26, 0.03, 0.05, 0.012, paint.rail, -0.07, 0.055, -0.19));
  return bake(g);
}

// The tag that says how a module is given, on a string from its side.
export function makePrice() {
  const g = new THREE.Group(); const t = sheet(1.5, 0.72, 260); const body = matte('#f2b233', 0.4);
  g.add(block(1.62, 0.84, 0.06, 0.1, body, 0, -0.62, 0));
  const face = new THREE.Mesh(new THREE.PlaneGeometry(1.5, 0.72), new THREE.MeshBasicMaterial({ map: t.map, transparent: true, toneMapped: false })); face.position.set(0, -0.62, 0.035);
  const cord = block(0.03, 0.34, 0.03, 0.01, paint.key, 0, -0.08, 0);
  g.add(face, cord);
  g.userData.draw = text => { const { c, g: x, map } = t; x.clearRect(0, 0, c.width, c.height); x.fillStyle = '#1c2434'; x.textAlign = 'center'; x.textBaseline = 'middle'; fitText(x, text, c.width - 40, 84, 600); x.fillText(text, c.width / 2, c.height / 2 + 4); map.needsUpdate = true; };
  return g;
}

// ---- The direction: drawn, not built. ----
const glass = new THREE.MeshBasicMaterial({ color: '#9fc0ff', transparent: true, opacity: 0.1, depthWrite: false });
const line = new THREE.LineBasicMaterial({ color: '#d5e4ff', transparent: true, opacity: 0.85 });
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
export function makeTag(text) {
  const t = sheet(6, 0.9, 110); const { g, c, map } = t; g.font = `600 62px ${FONT}`; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillStyle = '#fff'; g.fillText(text, c.width / 2, c.height / 2); map.needsUpdate = true;
  const s = new THREE.Sprite(new THREE.SpriteMaterial({ map, transparent: true, depthTest: false, toneMapped: false })); s.scale.set(6, 0.9, 1); return s;
}
