// What every model of the Store is made of: one matte white, soft light, and joining of still pieces.
import * as THREE from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';

// Shape, light and shade do the work. Colour is one piece in each model: blue for what the module makes, orange only
// for the visitor's own place. Openings and wires are graphite.
export const ink = { blue: '#1f4b99', own: '#f5620f' };
export const matte = (color, roughness = 0.85) => new THREE.MeshStandardMaterial({ color, roughness });
export const paint = { clay: matte('#fafafa'), shade: matte('#d9dce0'), base: matte('#8b9199'), dark: matte('#33373e'), blue: matte(ink.blue, 0.7) };

export function block(w, h, d, r, material, x = 0, y = 0, z = 0) {
  const m = new THREE.Mesh(new RoundedBoxGeometry(w, h, d, 1, Math.min(r, w / 2.01, h / 2.01, d / 2.01)), material);
  m.position.set(x, y, z); m.castShadow = m.receiveShadow = true; return m;
}
export function cyl(r, h, material, x = 0, y = 0, z = 0) { const m = new THREE.Mesh(new THREE.CylinderGeometry(r, r, h, 40), material); m.position.set(x, y, z); m.castShadow = m.receiveShadow = true; return m; }

// Joins what never moves apart, one mesh per material, so a model of hundreds of pieces draws in a few calls.
// What is see-through stays by itself (userData.loose).
export function bake(group) {
  group.updateMatrixWorld(true); const back = group.matrixWorld.clone().invert(); const by = new Map(); const old = [];
  group.traverse(o => {
    if (!o.isMesh || o.userData.loose) return;
    const geo = o.geometry.index ? o.geometry.toNonIndexed() : o.geometry.clone(); for (const n of Object.keys(geo.attributes)) if (n !== 'position' && n !== 'normal') geo.deleteAttribute(n);
    geo.applyMatrix4(back.clone().multiply(o.matrixWorld)); if (!by.has(o.material)) by.set(o.material, []); by.get(o.material).push(geo); old.push(o);
  });
  for (const o of old) o.removeFromParent();
  for (const [material, list] of by) { const m = new THREE.Mesh(mergeGeometries(list), material); m.castShadow = m.receiveShadow = true; group.add(m); }
  return group;
}

/** Light from a white room, one soft sun from the left, and a floor that only takes the shade. */
export function light(renderer, scene, { shadow = 2048 } = {}) {
  renderer.toneMapping = THREE.NeutralToneMapping; renderer.shadowMap.enabled = true; renderer.shadowMap.type = THREE.VSMShadowMap;
  const room = new THREE.Scene(); room.background = new THREE.Color('#ffffff');
  const lamp = (w, h, x, y, z, power) => { const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: new THREE.Color(power, power, power), side: THREE.DoubleSide })); m.position.set(x, y, z); m.lookAt(0, 1, 0); room.add(m); };
  lamp(7, 7, -1, 9, 2, 6); lamp(2.6, 9, -8, 4, 3.4, 15); lamp(1.4, 8, 8, 4, 2.5, 7);
  const gen = new THREE.PMREMGenerator(renderer); scene.environment = gen.fromScene(room, 0.03).texture; scene.environmentIntensity = 0.16; gen.dispose();
  scene.add(new THREE.HemisphereLight('#ffffff', '#9aa3b1', 1.15));
  const sun = new THREE.DirectionalLight('#ffffff', 2.1); sun.position.set(-5.5, 13, 7); sun.target.position.set(0, 1, 0); sun.castShadow = true;
  sun.shadow.mapSize.set(shadow, shadow); Object.assign(sun.shadow.camera, { near: 1, far: 36, left: -8, right: 8, top: 8, bottom: -8 }); sun.shadow.radius = 6; sun.shadow.blurSamples = 14; sun.shadow.bias = -0.0004; sun.shadow.normalBias = 0.03;
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(200, 200), new THREE.ShadowMaterial({ color: '#14181f', opacity: 0.2 })); floor.rotation.x = -Math.PI / 2; floor.receiveShadow = true;
  scene.add(sun, sun.target, floor);
}
// Where every model is seen from: the pictures and the canvases have to agree.
export const view = { turn: 0.52, high: 0.44, far: 24.5 };
export function camera(aspect) {
  const c = new THREE.PerspectiveCamera(20, aspect, 1, 200); aim(c, view.turn, view.high, view.far); return c;
}
export function aim(c, turn, high, far, y = 1.66) { c.position.set(Math.sin(turn) * Math.cos(high) * far, y + Math.sin(high) * far, Math.cos(turn) * Math.cos(high) * far); c.lookAt(0, y, 0); }

/** A value on a spring that never overshoots: it follows `to`, soft at both ends, at any frame rate. */
export const spring = (x = 0) => ({ x, v: 0 });
export function follow(s, to, dt, stiff = 8) {
  const k = Math.exp(-stiff * dt); const d = s.x - to; const c = s.v + stiff * d;
  s.x = to + (d + c * dt) * k; s.v = (s.v - stiff * c * dt) * k; return s.x;
}
