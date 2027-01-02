// What stands on the shelves of the Store: one small white model for each module, like an architect's, that shows its
// job without a word. Everything is the same matte white; the one blue piece is what the module makes, orange is only
// the visitor's own place. Each model stands on a plate of 7 by 5 and may have one thing that moves.
import * as THREE from 'three';
import { bake, block, cyl, matte, paint, ink } from './parts.mjs';

export const PLATE = { w: 7, d: 5, h: 0.3 };
const { clay, shade, dark, blue, base } = paint;
const at = (m, x = 0, y = 0, z = 0, rx = 0, ry = 0, rz = 0) => { m.position.set(x, y, z); m.rotation.set(rx, ry, rz); return m; };
const b = (w, h, d, x, y, z, m = clay, r = 0.03) => block(w, h, d, r, m, x, y, z); // y is the middle
const on = (w, h, d, x, y, z, m = clay) => b(w, h, d, x, y + h / 2, z, m); // y is where it stands
const group = (...parts) => { const g = new THREE.Group(); g.add(...parts.flat(Infinity)); return g; };
const shadow = m => { m.castShadow = m.receiveShadow = true; return m; };
const cut = (points, depth, m = clay, bevel = 0.02) => shadow(new THREE.Mesh(new THREE.ExtrudeGeometry(new THREE.Shape(points.map(p => new THREE.Vector2(...p))), { depth, bevelEnabled: bevel > 0, bevelSize: bevel, bevelThickness: bevel, bevelSegments: 1 }).translate(0, 0, -depth / 2), m));
const tube = (points, r, m = clay, steps = 60) => shadow(new THREE.Mesh(new THREE.TubeGeometry(new THREE.CatmullRomCurve3(points.map(p => new THREE.Vector3(...p))), steps, r, 14), m));
const rod = (a, c, r, m = clay) => { const from = new THREE.Vector3(...a); const to = new THREE.Vector3(...c); const o = cyl(r, from.distanceTo(to), m); o.position.copy(from).lerp(to, 0.5); o.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), to.sub(from).normalize()); return o; };
const ball = (r, m = clay, ...p) => at(shadow(new THREE.Mesh(new THREE.SphereGeometry(r, 48, 32), m)), ...p);
const ring = (r, t, m = clay, ...p) => at(shadow(new THREE.Mesh(new THREE.TorusGeometry(r, t, 18, 64), m)), ...p);
const turned = (profile, m = clay, ...p) => at(shadow(new THREE.Mesh(new THREE.LatheGeometry(profile.map(q => new THREE.Vector2(...q)), 56), m)), ...p);
const wave = (t, k = 1) => Math.sin(t * k) * 0.5 + 0.5;
const glide = t => { const x = Math.min(1, Math.max(0, t)); return x * x * x * (x * (x * 6 - 15) + 10); };

const letter = (w = 1.1, m = clay, flap = shade) => { const h = w * 0.66; return group(b(w, h, 0.07, 0, 0, 0, m, 0.015), rod([-w / 2 + 0.03, h / 2 - 0.03, 0.045], [0, -h * 0.06, 0.045], 0.014, flap), rod([w / 2 - 0.03, h / 2 - 0.03, 0.045], [0, -h * 0.06, 0.045], 0.014, flap)); };
const parcel = (w, h, d, tape = shade) => group(on(w, h, d, 0, 0, 0), on(w + 0.012, h + 0.012, 0.13, 0, -0.006, 0, tape));
// A plane folded from a sheet, its nose towards +x.
const plane = (m = clay, under = shade) => {
  const g = new THREE.BufferGeometry(); const v = []; const nose = [1.1, 0, 0]; const tail = -0.8;
  const tri = (...p) => v.push(...p.flat(), ...[p[0], p[2], p[1]].flat());
  tri(nose, [tail, 0.12, 0.85], [tail, 0, 0.1]); tri(nose, [tail, 0, -0.1], [tail, 0.12, -0.85]);
  g.setAttribute('position', new THREE.Float32BufferAttribute(v, 3)); g.computeVertexNormals();
  const k = new THREE.BufferGeometry(); const q = []; const keel = (...p) => q.push(...p.flat(), ...[p[0], p[2], p[1]].flat());
  keel(nose, [tail, 0, 0.1], [tail, -0.36, 0]); keel(nose, [tail, -0.36, 0], [tail, 0, -0.1]); k.setAttribute('position', new THREE.Float32BufferAttribute(q, 3)); k.computeVertexNormals();
  return group(shadow(new THREE.Mesh(g, m)), shadow(new THREE.Mesh(k, under)));
};
const gear = (r, teeth, depth, m = clay) => { const p = []; for (let i = 0; i < teeth; i++) for (const [a, k] of [[0, 1], [0.24, 1], [0.34, 1.2], [0.66, 1.2], [0.76, 1]]) { const t = ((i + a) / teeth) * Math.PI * 2; p.push([Math.cos(t) * r * k, Math.sin(t) * r * k]); } return group(cut(p, depth, m), at(cyl(r * 0.42, depth + 0.12, shade), 0, 0, 0, Math.PI / 2), at(cyl(r * 0.24, depth + 0.16, dark), 0, 0, 0, Math.PI / 2)); };

// Each returns what stands still and, if something moves, the moving piece with its clock: t is in seconds.
const make = {
  // A sorting wall: letters in their places, one on its way to the counter.
  inbox() {
    const g = []; const cols = 6; const rows = 4; const w = 0.92; const h = 0.72; const x0 = -(cols * w) / 2; const z = -0.9;
    g.push(on(cols * w + 0.2, rows * h + 0.2, 0.1, 0, 0.5, z - 0.5, shade), on(cols * w + 0.24, 0.5, 1.2, 0, 0, z));
    for (let c = 0; c <= cols; c++) g.push(on(0.08, rows * h, 1, x0 + c * w, 0.5, z)); for (let r = 0; r <= rows; r++) g.push(b(cols * w + 0.24, 0.08, 1.04, 0, 0.5 + r * h, z));
    const full = '110111 101101 011011 110110'.split(' ');
    full.forEach((row, r) => [...row].forEach((v, c) => { if (v === '1') for (let i = 0; i < 1 + ((c * 3 + r * 5) % 3); i++) g.push(at(letter(0.72), x0 + (c + 0.5) * w + i * 0.03, 0.8 + r * h + i * 0.02, z + 0.2 + i * 0.12, -0.12)); }));
    g.push(on(3.2, 0.9, 0.9, -1.2, 0, 1.35), on(3.4, 0.1, 1.1, -1.2, 0.9, 1.35)); for (let i = 0; i < 5; i++) g.push(at(letter(0.9), -2.1 + (i % 2) * 0.05, 1.04 + i * 0.075, 1.35, -Math.PI / 2, 0, (i % 3 - 1) * 0.09));
    const one = letter(1.5, blue, clay);
    return { still: g, moving: one, tick: t => at(one, 1.55, 1.75 + wave(t, 1.3) * 0.16, 1.25, -0.2, -0.28 + Math.sin(t * 0.7) * 0.12, 0.08) };
  },
  // A photo studio: paper sweep, camera, lamp, and the product on its stand.
  content() {
    const sweep = []; for (let i = 0; i <= 14; i++) { const a = (i / 14) * Math.PI / 2; sweep.push([-1.1 - Math.sin(a) * 0.9 + 0.9 - 0.9, 0.95 - Math.cos(a) * 0.9]); }
    const paper = at(cut([[1.3, 0.02], ...sweep, [-2, 3.5], [-2.06, 3.5], [-2.06, 0], [1.3, 0]], 3.9, clay, 0), -0.9, 0, 0.05, 0, -Math.PI / 2);
    const legs = (x, z, top, s = 0.5) => [0, 1, 2].map(i => { const a = (i / 3) * Math.PI * 2 + 0.5; return rod([x, top, z], [x + Math.cos(a) * s, 0.02, z + Math.sin(a) * s], 0.045); });
    const lamp = (x, z, turn) => [legs(x, z, 1.5, 0.5), rod([x, 1.3, z], [x, 2.7, z], 0.05), at(group(b(1.15, 0.85, 0.3, 0, 0, 0), b(1.0, 0.7, 0.04, 0, 0, 0.16, shade)), x, 2.85, z, 0.35, turn, 0, 'YXZ')];
    const camera = at(group(b(0.9, 0.62, 0.5, 0, 0, 0), b(0.4, 0.16, 0.34, 0, 0.38, 0), at(cyl(0.25, 0.42, clay), 0, 0, -0.44, Math.PI / 2), at(cyl(0.2, 0.05, dark), 0, 0, -0.66, Math.PI / 2), b(0.5, 0.34, 0.03, 0, 0, 0.26, dark)), 0.95, 1.72, 1.75, 0, 0.47);
    const mug = group(turned([[0, 0], [0.4, 0], [0.44, 0.05], [0.44, 0.9], [0.38, 0.9], [0.38, 0.1], [0, 0.1]], blue), at(ring(0.24, 0.06, blue), 0.48, 0.46, 0));
    return { still: [paper, cyl(0.62, 0.7, clay, -0.9, 0.37, -0.35), legs(0.95, 1.75, 1.42, 0.62), camera, lamp(1.9, -0.6, -0.9), lamp(-2.9, 1.1, 0.9 + Math.PI / 2 - 0.4), at(group(b(1, 0.62, 0.09, 0, 0.31, 0), at(b(1.02, 0.15, 0.09, 0.5, 0, 0, dark), -0.5, 0.72, 0, 0, 0, 0.28)), 2.5, 0.03, 1.5, -0.25, -0.35)], moving: mug, tick: t => at(mug, -0.9, 0.72, -0.35, 0, t * 0.5) };
  },
  // A month on the wall; the crane sets the next post on its day.
  social() {
    const g = []; const cols = 7; const rows = 4; const s = 0.74; const x0 = -((cols - 1) * s) / 2 - 0.35; const y0 = 0.72;
    g.push(on(cols * s + 0.3, 3.95, 0.22, -0.35, 0, -0.85), on(cols * s + 0.3, 0.5, 0.32, -0.35, 3.45, -0.85, shade)); for (let i = 0; i < 4; i++) g.push(ring(0.17, 0.04, dark, -2.1 + i * 1.17, 3.98, -0.85, 0, Math.PI / 2));
    for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) { if (r === 1 && c === 4) { g.push(b(s - 0.1, s - 0.1, 0.04, x0 + c * s, y0 + r * s * 0.94, -0.73, shade, 0.01)); continue; } const up = (c * 5 + r * 3) % 4 === 0 ? 0.2 : 0.07; g.push(b(s - 0.1, s * 0.94 - 0.1, up, x0 + c * s, y0 + r * s * 0.94, -0.74 + up / 2, clay, 0.015)); }
    g.push(on(1.5, 0.28, 1.5, 2.55, 0, 1.2), on(0.36, 4.1, 0.36, 2.55, 0.28, 1.2), on(0.66, 0.6, 0.66, 2.55, 2.9, 1.2)); for (let i = 0; i < 8; i++) g.push(rod([2.37, 0.5 + i * 0.3, 1.39], [2.73, 0.8 + i * 0.3, 1.39], 0.025, shade));
    const x = x0 + 4 * s; g.push(b(3.3, 0.22, 0.22, 1.9, 4.35, 0.62), at(b(2.4, 0.2, 0.2, 0, 0, 0), 1.7, 4.35, 0.9, 0, 0.5)); g.length -= 2;
    g.push(rod([3.2, 4.38, 1.85], [x - 0.35, 4.38, -0.55], 0.1), on(0.5, 0.45, 0.5, 3.1, 4.0, 1.75));
    const tile = group(b(s - 0.08, s - 0.1, 0.16, 0, 0, 0, blue, 0.015), rod([0, 0.3, 0], [0, 3, 0], 0.014, dark));
    return { still: g, moving: tile, tick: t => { const k = glide((Math.sin(t * 0.7) + 0.75) * 0.75); at(tile, x, lerp(2.5, y0 + s * 0.94, k), -0.5); tile.children[1].scale.y = 1; tile.children[1].position.y = 1.65; const top = 4.36 - tile.position.y; tile.children[1].scale.y = (top - 0.3) / 2.7; tile.children[1].position.y = 0.3 + (top - 0.3) / 2; } };
  },
  // A town, and a glass over the house worth a visit.
  prospects() {
    const g = []; const house = (x, z, w, h, d, m = clay, roof = true) => [on(w, h, d, x, 0, z, m), roof ? at(cut([[-w / 2 - 0.05, 0], [w / 2 + 0.05, 0], [0, w * 0.45]], d + 0.08, m, 0), x, h, z) : on(w * 0.5, 0.14, d * 0.5, x, h, z, shade), m === clay ? [-1, 1].map(s => b(w * 0.18, h * 0.24, 0.02, x + s * w * 0.22, h * 0.6, z + d / 2 + 0.005, base, 0.001)) : []];
    const plan = [[-2.9, -1.7, 0.8, 1.9, 0], [-1.9, -1.7, 0.9, 1.2, 1], [-0.8, -1.7, 0.8, 2.4, 0], [0.3, -1.7, 0.9, 1.0, 1], [1.5, -1.7, 1.0, 2.9, 0], [2.7, -1.7, 0.8, 1.5, 1], [-2.9, -0.1, 0.9, 1.0, 1], [-1.75, -0.1, 0.8, 1.6, 0], [1.75, -0.1, 0.8, 0.9, 1], [2.8, -0.1, 0.8, 1.9, 0], [-2.8, 1.6, 0.8, 1.3, 0], [-1.7, 1.6, 0.9, 0.8, 1], [-0.5, 1.6, 0.8, 0.75, 1], [2.9, 1.6, 0.7, 0.8, 1]];
    for (const [x, z, w, h, r] of plan) g.push(house(x, z, w, h, 0.9, clay, r)); g.push(house(0, -0.1, 0.95, 1, 0.9, blue));
    for (const [x, z] of [[-0.85, 0.5], [0.85, 0.6], [1.2, 1.7], [0.6, -0.9], [-2.3, 0.8]]) g.push(cyl(0.035, 0.3, clay, x, 0.15, z), ball(0.2, clay, x, 0.45, z));
    const pane = new THREE.Mesh(new THREE.CircleGeometry(1, 64), new THREE.MeshStandardMaterial({ color: '#dfe9fa', transparent: true, opacity: 0.35, roughness: 0.1, depthWrite: false, side: THREE.DoubleSide })); pane.userData.loose = true;
    const glass = group(ring(1.06, 0.12), pane, at(cyl(0.11, 0.3, dark), 0, -1.28, 0), at(cyl(0.16, 1.5, clay), 0, -2.1, 0));
    return { still: g, moving: glass, tick: t => at(glass, 0.35 + Math.sin(t * 0.5) * 0.28, 2.35 + Math.sin(t * 1.1) * 0.06, 1.2, -0.5, 0.1, 0.72 + Math.sin(t * 0.5) * 0.06) };
  },
  // A hoarding over the street, its lamps, and the speaker beside it.
  ads() {
    const horn = at(group(at(turned([[0.14, 0], [0.18, 0.5], [0.34, 1.0], [0.72, 1.4], [0.66, 1.4], [0.26, 0.98]], clay), 0, 0, 0, 0, 0, -Math.PI / 2), at(cyl(0.22, 0.5, dark), -0.2, 0, 0, 0, 0, Math.PI / 2), on(0.14, 0.6, 0.14, 0.1, -0.7, 0)), 1.75, 1.62, 1.35, 0, -0.5, 0.12);
    const g = [...[-1.9, 1.0].map(x => on(0.26, 1.5, 0.26, x, 0, -0.7)), ...[-1.9, 1.0].map(x => rod([x, 1.4, -0.75], [x, 0.05, -1.7], 0.07)), b(5.2, 2.75, 0.24, -0.45, 2.78, -0.7), b(4.85, 2.4, 0.06, -0.45, 2.78, -0.56, blue, 0.01), b(5.2, 0.08, 0.6, -0.45, 1.34, -0.35, shade)];
    for (const x of [-2.1, -0.45, 1.2]) g.push(rod([x, 1.36, -0.15], [x, 1.5, 0.12], 0.03, dark), at(b(0.5, 0.12, 0.2, 0, 0, 0), x, 1.56, 0.14, -0.6));
    g.push(at(cut([[-0.42, -0.5], [0.5, 0], [-0.42, 0.5]], 0.1, clay), -1.5, 2.78, -0.48), b(1.7, 0.22, 0.08, 0.55, 3.2, -0.5), b(1.3, 0.16, 0.08, 0.35, 2.8, -0.5), b(0.8, 0.32, 0.1, 0.1, 2.3, -0.5));
    g.push(on(1.0, 0.92, 1.0, 1.75, 0, 1.35), horn); for (const [x, z, h] of [[-2.6, 1.2, 0.6], [-1.9, 1.5, 0.66], [-1.0, 1.15, 0.58], [-0.1, 1.6, 0.64]]) g.push(turned([[0, 0], [0.2, 0], [0.15, h * 0.9], [0, h]], clay, x, 0, z), ball(0.15, clay, x, h + 0.13, z));
    const rings = group([0, 1, 2].map(i => ring(0.5 + i * 0.26, 0.035, blue, 0, 0, 0, 0, Math.PI / 2)));
    return { still: g, moving: rings, tick: t => { at(rings, 1.75 + Math.cos(0.5) * 1.5, 1.85, 1.35 + Math.sin(0.5) * 1.5, 0, -0.5, 0.12); rings.children.forEach((r, i) => { const k = ((t * 0.5 + i / 3) % 1); r.position.x = k * 0.9; r.scale.setScalar((0.9 + k * 0.5) / (1 + i * 0.5)); r.visible = true; }); } };
  },
  // Parcels on the belt, and the gate they leave through.
  sales() {
    const g = [on(6.4, 0.16, 1.5, 0, 0.72, 0.5), ...[-0.3, 1.3].map(z => on(6.5, 0.26, 0.1, 0, 0.72, z))]; for (let i = 0; i < 17; i++) g.push(at(cyl(0.11, 1.4, shade), -3.05 + i * 0.38, 0.86, 0.5, Math.PI / 2)); for (const x of [-2.7, 0, 2.7]) for (const z of [-0.25, 1.25]) g.push(on(0.14, 0.72, 0.14, x, 0, z));
    g.push(on(0.34, 2.5, 0.4, 0.95, 0, -0.55), on(0.34, 2.5, 0.4, 0.95, 0, 1.55), on(0.5, 0.5, 2.5, 0.95, 2.4, 0.5), b(0.04, 0.2, 1.2, 1.22, 2.65, 0.5, blue, 0.005)); for (let i = 0; i < 7; i++) g.push(b(0.04, 0.42, 0.2, 0.95, 2.2, -0.16 + i * 0.22, shade, 0.005));
    const stack = [[-2.7, 0, 0.95, 0.8], [-1.7, 0, 0.8, 0.95], [-2.65, 0.8, 0.8, 0.6], [-0.75, 0, 0.9, 0.6], [2.3, 0, 1.0, 0.9], [2.35, 0.9, 0.75, 0.6]]; for (const [x, y, w, h] of stack) g.push(at(parcel(w, h, 0.9), x, y, -1.55));
    const row = group([0, 1, 2, 3].map(i => parcel([0.85, 1.0, 0.75, 0.9][i], [0.7, 0.55, 0.8, 0.6][i], 0.85, i === 1 ? blue : shade)));
    return { still: g, moving: row, tick: t => row.children.forEach((p, i) => { const k = ((t * 0.07 + i / 4 + 0.02) % 1); at(p, -3 + k * 6, 0.98, 0.5); p.scale.setScalar(glide(Math.min(k, 1 - k) * 14)); }) };
  },
  // A lamp big enough to work under, and the notes it has lit.
  ideas() {
    const bulb = turned([[0.02, 4.3], [0.5, 4.22], [0.95, 3.95], [1.24, 3.5], [1.3, 3.05], [1.18, 2.55], [0.9, 2.1], [0.66, 1.75], [0.58, 1.45], [0, 1.45]].reverse(), new THREE.MeshStandardMaterial({ color: '#ffffff', transparent: true, opacity: 0.42, roughness: 0.25, depthWrite: false, side: THREE.DoubleSide })); bulb.castShadow = false; bulb.userData.loose = true;
    const wire = tube([[-0.18, 1.5, 0], [-0.26, 2.4, 0], [-0.5, 2.95, 0], [-0.28, 3.3, 0], [-0.1, 2.9, 0], [0, 3.35, 0], [0.1, 2.9, 0], [0.28, 3.3, 0], [0.5, 2.95, 0], [0.26, 2.4, 0], [0.18, 1.5, 0]], 0.065, blue, 120);
    const g = [cyl(0.34, 0.2, dark, 0, 0.42, -0.3), cyl(1.25, 0.32, clay, 0, 0.16, -0.3), ...[0, 1, 2, 3].map(i => at(ring(0.53, 0.085), 0, 0.64 + i * 0.22, -0.3, Math.PI / 2 + 0.05)), cyl(0.5, 0.95, shade, 0, 0.98, -0.3)];
    const note = (x, z, h, turn, m = clay) => [on(0.5, 0.1, 0.5, x, 0, z), rod([x, 0.1, z], [x, h, z], 0.035), at(group(b(1.05, 0.8, 0.06, 0, 0, 0, m, 0.01), b(0.7, 0.07, 0.02, -0.08, 0.16, 0.04, shade, 0.002), b(0.5, 0.07, 0.02, -0.18, -0.02, 0.04, shade, 0.002)), x, h + 0.35, z, 0, turn)];
    g.push(note(-2.5, 0.5, 1.5, 0.35), note(-1.75, 1.6, 0.6, 0.2), note(2.5, 0.2, 1.9, -0.35), note(1.75, 1.55, 0.75, -0.2), note(-2.4, -1.4, 2.5, 0.35), note(2.3, -1.6, 0.9, -0.3));
    const lit = group(wire, bulb); return { still: g, moving: lit, tick: t => at(lit, 0, 0, -0.3, 0, Math.sin(t * 0.5) * 0.5) };
  },
  // Columns you can walk up, the last one the best.
  results() {
    const g = []; const h = [0.7, 1.1, 0.9, 1.6, 2.1, 3.1]; h.forEach((v, i) => g.push(on(0.72, v, 1.5, -2.55 + i * 0.95, 0.0, -0.5, i === 5 ? blue : clay), i < 5 ? on(0.72, 0.02, 1.5, -2.55 + i * 0.95, v, -0.5, shade) : []));
    for (let i = 0; i < 5; i++) g.push(b(6.2, 0.025, 0.03, -0.1, 0.7 + i * 0.75, -1.7, shade, 0.001)); g.push(on(6.3, 4.1, 0.1, -0.1, 0, -1.78));
    const top = h.map((v, i) => [-2.55 + i * 0.95, v + 0.55, 0.45]); for (let i = 0; i < 5; i++) g.push(rod(top[i], top[i + 1], 0.045, dark)); for (const p of top) g.push(ball(0.12, clay, ...p), rod(p, [p[0], 0.02, p[2]], 0.014, shade));
    g.push(on(2.2, 0.08, 1.2, -1.9, 0, 1.65), at(ring(0.42, 0.13, clay), 0.1, 0.56, 1.6, 0, 0.3), at(cyl(0.3, 0.1, shade), 0.1, 0.56, 1.6, Math.PI / 2, 0, -0.3)); g.length -= 2; for (let i = 0; i < 4; i++) g.push(b(1.7 - (i % 2) * 0.5, 0.03, 0.1, -2 - (i % 2) * 0.25, 0.1, 1.3 + i * 0.22, shade, 0.001));
    const flag = group(rod([0, 0, 0], [0, 1.05, 0], 0.035), at(cut([[0, 0], [0.62, 0.2], [0, 0.42]], 0.04, clay, 0), 0.02, 0.6, 0)); return { still: g, moving: flag, tick: t => at(flag, 2.2, 3.1, -0.5, 0, -0.25 + Math.sin(t * 1.4) * 0.22) };
  },
  // Letters that fly: a flock of folded planes leaves its ramp.
  outreach() {
    const g = [at(cut([[-1.7, 0], [1.5, 0], [1.5, 1.3]], 2.2, clay), -1.5, 0, 0.3)]; for (let i = 0; i < 6; i++) g.push(at(b(0.06, 0.02, 1.9, 0, 0, 0, shade, 0.001), -2.75 + i * 0.5, 0.2 + i * 0.203, 0.3, 0, 0, 0.386));
    for (const z of [-0.85, 1.45]) g.push(rod([-3.1, 0.35, z], [0, 1.65, z], 0.035), ...[0, 1, 2, 3].map(i => rod([-3 + i, i * 0.41, z], [-3 + i, 0.4 + i * 0.42, z], 0.03)));
    g.push(at(plane(), -2.1, 0.78, 0.35, 0, 0, 0.39), on(1, 0.7, 0.8, 2.6, 0, 1.6), at(letter(0.8), 2.6, 0.76, 1.6, -Math.PI / 2, 0, 0.1), at(letter(0.8), 2.6, 0.84, 1.6, -Math.PI / 2, 0, -0.1));
    const fly = group([[1.9, 3.6, -0.4, 1.5, blue], [0.2, 2.9, 0.9, 1.05, clay], [0.3, 3.7, -1.5, 1.05, clay], [-1.3, 2.5, -0.9, 0.85, clay], [-1.5, 3.3, 0.7, 0.8, clay]].map(([x, y, z, s, m]) => { const p = plane(m, m === blue ? clay : shade); p.scale.setScalar(s); p.userData.home = [x, y, z]; return p; }));
    return { still: g, moving: fly, tick: t => fly.children.forEach((p, i) => { const [x, y, z] = p.userData.home; at(p, x + Math.sin(t * 0.6 + i) * 0.16, y + Math.sin(t * 1.1 + i * 1.7) * 0.12, z, Math.sin(t * 0.8 + i * 1.3) * 0.16 + 0.15, 0.25, 0.3 + Math.sin(t * 1.1 + i * 1.7 + 1) * 0.05); }) };
  },
  // The store room of pictures: frames on the rail, a film reel, drawers below.
  materials() {
    const frame = (w, h, m, hills = true) => group(b(w, h, 0.09, 0, 0, 0, clay, 0.01), b(w - 0.18, h - 0.18, 0.03, 0, 0, 0.04, m, 0.002), hills ? [at(cut([[-w * 0.36, 0], [-w * 0.1, h * 0.36], [w * 0.08, h * 0.14], [w * 0.2, h * 0.28], [w * 0.38, 0]], 0.05, clay, 0), 0, -h * 0.36, 0.07), at(cyl(h * 0.09, 0.05, clay), w * 0.22, h * 0.22, 0.07, Math.PI / 2)] : []);
    const g = [on(6.2, 0.95, 1.1, 0, 0, -1.3)]; for (let c = 0; c < 5; c++) for (let r = 0; r < 2; r++) g.push(b(1.14, 0.36, 0.06, -2.44 + c * 1.22, 0.27 + r * 0.42, -0.74), b(0.3, 0.05, 0.05, -2.44 + c * 1.22, 0.34 + r * 0.42, -0.69, base, 0.005));
    g.push(at(frame(2.3, 1.7, blue), -1.75, 1.85, -1.25, -0.1), at(frame(1.3, 1.7, shade), 0.35, 1.85, -1.3, -0.1), at(frame(1.6, 1.15, shade), 2.1, 1.57, -1.25, -0.1), at(frame(1.2, 0.9, shade), 2.0, 2.65, -1.4, -0.1)); g.length -= 1;
    g.push(at(frame(1.5, 1.1, shade), -2.3, 0.56, 0.75, -0.22, 0.3), at(frame(1.2, 1.5, shade), -0.95, 0.76, 0.45, -0.22, 0.15)); for (let i = 0; i < 6; i++) g.push(at(b(1.15, 0.045, 0.85, 0, 0, 0, clay, 0.005), -0.6 + (i % 2) * 0.05, 0.03 + i * 0.05, 1.65, 0, (i % 3) * 0.1));
    const holes = [0, 1, 2, 3, 4].map(i => { const a = (i / 5) * Math.PI * 2; return at(cyl(0.22, 0.38, dark), Math.cos(a) * 0.56, Math.sin(a) * 0.56, 0, Math.PI / 2); });
    const reel = group(at(cyl(1.02, 0.07, clay), 0, 0, 0.14, Math.PI / 2), at(cyl(1.02, 0.07, clay), 0, 0, -0.14, Math.PI / 2), at(cyl(0.88, 0.24, shade), 0, 0, 0, Math.PI / 2), holes, at(cyl(0.14, 0.4, clay), 0, 0, 0, Math.PI / 2)); g.push(on(1.2, 0.14, 0.7, 1.85, 0, 0.9));
    return { still: g, moving: reel, tick: t => at(reel, 1.85, 1.12, 0.9, 0, -0.45, -t * 0.35) };
  },
  // The book everyone reads from, on its stairs.
  strategy() {
    const g = [on(6, 0.28, 3.8, 0, 0, 0), on(5.2, 0.28, 3.1, 0, 0.28, -0.1)]; const leaf = (s, k = 0) => { const p = []; for (let i = 0; i <= 12; i++) { const x = i / 12; p.push([s * x * 2.15, 0.26 * Math.sin(Math.min(1, x * 1.35) * Math.PI * 0.72) + 0.07 - x * 0.04 + k]); } return [...p, [s * 2.15, -0.28], [0, -0.28]]; };
    const book = at(group([-1, 1].map(s => [cut(leaf(s), 2.5, clay, 0), at(b(2.36, 0.09, 2.76, 0, 0, 0, blue, 0.01), s * 1.16, -0.32, 0)]), [-1, 1].flatMap(s => Array.from({ length: 6 }, (_, i) => at(b(i === 5 ? 0.9 : 1.45, 0.02, 0.09, 0, 0, 0, base, 0.001), s * (1.14 - (i === 5 ? 0.25 * 1 : 0)), 0.335, -0.85 + i * 0.3, 0, 0, s * -0.07))), at(b(0.24, 0.03, 2.75, 0, 0, 0, blue, 0.004), 0.28, 0.25, 0.2, 0, 0, 0.35), at(b(0.24, 0.5, 0.03, 0, 0, 0, blue, 0.004), 0.28, 0.02, 1.57)), 0, 1.62, -0.25, 0.5);
    g.push(at(cut([[-1.3, 0], [1.1, 0], [1.1, 0.35], [-1.3, 1.7]], 2.9, clay), 0, 0.56, -0.25, 0, -Math.PI / 2, 0), book);
    const pile = (x, z, n, turn = 0) => Array.from({ length: n }, (_, i) => at(group(b(0.95, 0.2, 0.68, 0, 0, 0), b(0.9, 0.14, 0.7, 0.04, 0, 0, shade, 0.002)), x, 0.13 + i * 0.215, z, 0, turn + (i % 3 - 1) * 0.14)); g.push(at(group(pile(0, 0, 5, 0.2)), 2.85, 0.28, 0.9), at(group(pile(0, 0, 3, -0.2)), -2.85, 0.28, 1.0));
    const page = cut([[0, 0], [0.7, 0.14], [1.4, 0.1], [2, 0], [2, 0.02], [1.4, 0.12], [0.7, 0.16], [0, 0.02]], 2.4, clay, 0);
    const turn = group(page); return { still: g, moving: turn, tick: t => { const k = glide(((t * 0.22) % 1) * 1.6 - 0.2); turn.position.set(0, 1.76, -0.25); turn.rotation.set(0.5, 0, 0); page.rotation.z = lerp(0.12, Math.PI - 0.12, k); } };
  },
  // A machine that makes the part on the drawing.
  design() {
    const g = [on(4.3, 0.32, 3.1, -0.75, 0, -0.3), on(3.3, 0.1, 2.3, -0.75, 0.32, -0.3, shade)]; for (const s of [-1, 1]) g.push(on(0.28, 3.7, 0.34, -0.75 + s * 1.95, 0.3, -0.75), at(cyl(0.05, 3.4, dark), -0.75 + s * 1.65, 2, -0.75)); g.push(on(4.3, 0.32, 0.42, -0.75, 3.85, -0.75), on(1, 0.45, 0.5, -0.75, 4.15, -0.75));
    const part = at(gear(0.82, 12, 0.5, blue), -0.75, 0.7, -0.3, -Math.PI / 2); g.push(part);
    g.push(at(group(b(1.9, 0.05, 2.5, 0, 0, 0, clay, 0.005), at(ring(0.5, 0.022, blue), 0, 0.03, -0.45, Math.PI / 2), at(ring(0.2, 0.018, blue), 0, 0.03, -0.45, Math.PI / 2), b(1.4, 0.02, 0.03, 0, 0.035, 0.35, base, 0.001), b(0.03, 0.02, 0.5, -0.5, 0.035, 0.1, base, 0.001), b(0.03, 0.02, 0.5, 0.5, 0.035, 0.1, base, 0.001), b(1.0, 0.02, 0.1, -0.15, 0.035, 0.75, shade, 0.001), b(0.7, 0.02, 0.1, -0.3, 0.035, 0.95, shade, 0.001)), 2.45, 0.75, 0.55, 0.42), at(cut([[-1, 0], [1.05, 0], [1.05, 0.2], [-1, 1.1]], 1.6, clay), 2.45, 0, 0.55, 0, Math.PI / 2));
    g.push(at(gear(0.36, 9, 0.22), -2.2, 0.15, 1.75, -Math.PI / 2, 0, 0.3), at(gear(0.48, 10, 0.22), -1.2, 0.15, 1.8, -Math.PI / 2));
    const head = group(b(4.05, 0.24, 0.24, 0, 0, 0), group(b(0.7, 0.72, 0.6, 0, 0, 0.12), b(0.5, 0.2, 0.02, 0, 0.12, 0.43, dark), turned([[0.02, -0.72], [0.16, -0.5], [0.2, -0.36], [0, -0.36]], dark, 0, 0, 0.3)));
    return { still: g, moving: head, tick: t => { at(head, -0.75, 1.78 + Math.sin(t * 0.35) * 0.08, -0.62); head.children[1].position.x = Math.sin(t * 1.1) * 0.75; } };
  },
  // The receiver, off the hook.
  calls() {
    const g = [at(cut([[-1.7, 0], [1.7, 0], [1.25, 1.35], [-1.25, 1.35]], 2.6, clay, 0.05), -0.5, 0, 0)]; const key = (c, r) => at(b(0.44, 0.16, 0.44, 0, 0, 0, clay, 0.04), c, 0, r);
    const pad = at(group(b(2.1, 0.08, 2.0, 0, 0, 0, shade, 0.02), Array.from({ length: 9 }, (_, i) => at(key(0, 0), -0.62 + (i % 3) * 0.62, 0.1, -0.6 + Math.floor(i / 3) * 0.6))), -0.5, 1.45, 0.1); g.push(pad); for (const s of [-1, 1]) g.push(on(0.5, 0.45, 0.35, -0.5 + s * 0.95, 1.38, -1.05));
    const coil = []; for (let i = 0; i <= 260; i++) { const k = i / 260; const a = k * 26 * Math.PI; const x = lerp(1.0, 2.7, k); const y = 0.24 + Math.sin(k * Math.PI) * 0.05 + k * k * 1.15; coil.push([x + Math.cos(a) * 0.05, y + Math.cos(a) * 0.14, 1.0 + Math.sin(a) * 0.15 + k * 0.1]); } g.push(tube(coil, 0.035, dark, 520));
    const cup = (y, s) => [at(cyl(0.58, 0.34, clay), 0.34, y, 0, 0, 0, Math.PI / 2), at(cyl(0.46, 0.06, blue), 0.54, y, 0, 0, 0, Math.PI / 2), at(b(0.5, 0.6, 0.66, 0, 0, 0, clay, 0.12), 0.0, y - s * 0.1, 0)];
    const hand = group(tube([[0, -1.25, 0], [-0.24, -0.85, 0], [-0.36, 0, 0], [-0.24, 0.85, 0], [0, 1.25, 0]], 0.3), cup(1.3, 1), cup(-1.3, -1)); hand.scale.setScalar(0.92);
    return { still: g, moving: hand, tick: t => at(hand, 2.45, 2.75 + Math.sin(t * 1.2) * 0.07, 0.9, 0, -0.55, -0.3 + Math.sin(t * 0.9) * 0.05) };
  },
  // The visitor's own place: nothing on it yet but its outline.
  yours() {
    const own = matte(ink.own); const g = []; const [w, h, d] = [4.2, 3, 3]; const dash = (a, c) => { const from = new THREE.Vector3(...a); const to = new THREE.Vector3(...c); const n = Math.round(from.distanceTo(to) / 0.42); for (let i = 0; i < n; i++) g.push(rod(from.clone().lerp(to, (i + 0.18) / n).toArray(), from.clone().lerp(to, (i + 0.82) / n).toArray(), 0.045, own)); };
    for (const x of [-w / 2, w / 2]) { for (const z of [-d / 2, d / 2]) dash([x, 0.08, z], [x, h, z]); for (const y of [0.08, h]) dash([x, y, -d / 2], [x, y, d / 2]); } for (const y of [0.08, h]) for (const z of [-d / 2, d / 2]) dash([-w / 2, y, z], [w / 2, y, z]);
    const plus = group(b(1.1, 0.24, 0.24, 0, 0, 0, own), b(0.24, 1.1, 0.24, 0, 0, 0, own)); return { still: g, moving: plus, tick: t => at(plus, 0, 1.5, 0, 0, t * 0.6) };
  },
};
function lerp(a, c, k) { return a + (c - a) * k; }

export const names = Object.keys(make);
/** The model of a module on its plate. `tick(t)` moves what moves. */
export function makeScene(id) {
  const { still, moving, tick } = make[id](); const g = new THREE.Group(); const body = bake(group(still)); body.position.y = PLATE.h; g.add(body, on(PLATE.w, PLATE.h, PLATE.d, 0, 0, 0));
  if (moving) { moving.position.y = 0; const lift = new THREE.Group(); lift.position.y = PLATE.h; lift.add(moving); g.add(lift); }
  g.userData.tick = tick || (() => {}); g.userData.tick(1.4); return g;
}
