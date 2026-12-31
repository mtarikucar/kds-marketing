// The hall: a curved wall of shelves with Jeeta's modules in the middle and room for everyone else's
// around them. One module leaves the shelf, takes an agent, joins a line, becomes the visitor's own and
// goes back up. What scrolling sets lives in `set`; plugging, belts and screens run on their own clock.
import * as THREE from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import icons from '../icons.mjs';
import { TOP, drawScreen, ink, lerp, makeAgent, makeBelt, makeGhosts, makeModule, makePiece, makePrice, makeTag, matte, bake, block, paint, smooth } from './parts.mjs';

function softboxes(renderer) {
  const room = new THREE.Scene(); room.background = new THREE.Color('#ffffff');
  const light = (w, h, x, y, z, power) => {
    const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: new THREE.Color(power, power, power), side: THREE.DoubleSide }));
    m.position.set(x, y, z); m.lookAt(0, 1, 0); room.add(m);
  };
  light(7, 7, -1, 9, 2, 6); light(2.6, 9, -8, 4, 3.4, 15); light(1.4, 8, 8, 4, 2.5, 7); light(9, 2.5, 0, 3, -9, 2.4);
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(40, 40), new THREE.MeshBasicMaterial({ color: '#dfe3e8' })); floor.rotation.x = -Math.PI / 2; floor.position.y = -1; room.add(floor);
  const gen = new THREE.PMREMGenerator(renderer); const map = gen.fromScene(room, 0.03).texture; gen.dispose(); return map;
}

// The wall: columns either side of the middle, rows from the floor; Jeeta's own stand in the middle fifteen.
const R = 34; const CZ = 8; const COL = 3.72 / R; const SIDE = 17; const ROWS = 9; const ROW = 2.72; const MID = 2;
const rowY = r => 0.5 + r * ROW;
const slot = (c, r, out = 0) => { const a = c * COL; const d = R - out; return { x: Math.sin(a) * d, y: rowY(r), z: CZ - Math.cos(a) * d, turn: -a }; };
const bend = geo => { const p = geo.attributes.position; for (let i = 0; i < p.count; i++) { const a = p.getX(i) / R; const d = R - p.getZ(i); p.setXYZ(i, Math.sin(a) * d, p.getY(i), CZ - Math.cos(a) * d); } geo.computeVertexNormals(); return geo; };
// How a module's box is coloured: the case, its letters, the plate under its icon and the icon.
const COATS = { white: [ink.white, ink.text, ink.pale, ink.blue], navy: [ink.navy, '#ffffff', '#ffffff24', '#ffffff'], blue: [ink.blue, '#ffffff', '#ffffff', ink.blue], pale: ['#c9d8f0', ink.text, '#ffffff', ink.blue], own: [ink.own, ink.text, '#ffffff', ink.text] };
const COAT = { ideas: 'white', materials: 'pale', strategy: 'navy', results: 'white', design: 'blue', content: 'blue', social: 'white', inbox: 'navy', sales: 'white', prospects: 'pale', outreach: 'white', ads: 'blue', calls: 'white' };
const GX = 5.4; const RZ = 3.5; const SMALL = 0.66; // between two in a line; the rack, and how small an agent stands on it
const SHADE = 0.2; const PERIOD = 2.4; // one piece of work

export function createStage(canvas, { phone, words, agents, modules, shelf, pick }) {
  const renderer = new THREE.WebGLRenderer({ canvas, alpha: true, antialias: true, powerPreference: 'high-performance' });
  renderer.toneMapping = THREE.NeutralToneMapping; renderer.toneMappingExposure = 1;
  renderer.shadowMap.enabled = true; renderer.shadowMap.type = THREE.VSMShadowMap;
  const scene = new THREE.Scene(); scene.environment = softboxes(renderer); scene.environmentIntensity = 0.5; scene.fog = new THREE.Fog(ink.ground, 50, 120);
  scene.add(new THREE.HemisphereLight('#ffffff', '#e8ebf0', 1.15));
  const camera = new THREE.PerspectiveCamera(26, 1, 0.5, 400);
  const key = new THREE.DirectionalLight('#fffaf2', 1.8); key.castShadow = true;
  key.shadow.mapSize.set(phone ? 1024 : 2048, phone ? 1024 : 2048); Object.assign(key.shadow.camera, { near: 1, far: 80 });
  key.shadow.radius = 6; key.shadow.blurSamples = phone ? 8 : 14; key.shadow.bias = -0.0004; key.shadow.normalBias = 0.03;
  scene.add(key, key.target);
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(400, 400), new THREE.ShadowMaterial({ color: '#14181f', opacity: SHADE }));
  floor.rotation.x = -Math.PI / 2; floor.receiveShadow = true; scene.add(floor);

  // ---- The wall ----
  const reveal = { value: 0 }; const time = { value: 0 };
  {
    // Shelves are lines; the wall carries the dots of the panel's Flow page.
    const wide = (SIDE * 2 + 1) * 3.72; const planks = [];
    for (let r = 0; r <= ROWS; r++) planks.push(bend(new THREE.BoxGeometry(wide, 0.07, 2.5, 140, 1, 1).translate(0, rowY(r) - 0.036, 0)));
    const plank = new THREE.Mesh(mergeGeometries(planks), matte(ink.navy)); plank.receiveShadow = true;
    const c = document.createElement('canvas'); c.width = c.height = 512; const g = c.getContext('2d'); g.fillStyle = '#ffffff'; g.fillRect(0, 0, 512, 512); g.fillStyle = '#aab3c2';
    for (let i = 0; i < 8; i++) for (let j = 0; j < 6; j++) { g.beginPath(); g.ellipse(i * 64 + 32, (j + 0.5) * 512 / 6, 4.6, 6.3, 0, 0, 7); g.fill(); }
    const dots = new THREE.CanvasTexture(c); dots.colorSpace = THREE.SRGBColorSpace; dots.wrapS = dots.wrapT = THREE.RepeatWrapping; dots.repeat.set(SIDE * 2 + 1, ROWS); dots.anisotropy = 8;
    const back = new THREE.Mesh(bend(new THREE.PlaneGeometry(wide, ROWS * ROW, 140, 1).translate(0, ROWS * ROW / 2 + 0.4, -1.3)), new THREE.MeshStandardMaterial({ color: ink.ground, map: dots, roughness: 0.9 })); back.receiveShadow = true;
    scene.add(plank, back);
  }
  const coats = Object.fromEntries(Object.entries(COATS).map(([k, [color]]) => [k, matte(color)]));
  const taken = new Set(); const items = [];
  shelf.forEach((row, i) => row.forEach((id, j) => {
    const c = j - 2; const r = MID + 1 - i; if (id !== '-') taken.add(`${c},${r}`); if (!id || id === '-') return;
    const g = makeModule({ coat: coats[COAT[id]] }); scene.add(g);
    items.push({ id, c, r, g, out: 0, away: 0, spot: 0, draw(m = g) { const [, letters, plate, mark] = COATS[COAT[id]]; drawScreen(m.userData.screen, { name: modules[id].name, icon: icons[id], by: words.by, ink: letters, plate, mark }); } });
  }));
  const item = id => items.find(i => i.id === id);
  // Every free place is an outline. They appear as a wave from the middle and breathe a little.
  {
    const v = []; const mid = []; const [w, h, d] = [1.45, TOP / 2, 1.05];
    const edges = new THREE.EdgesGeometry(new THREE.BoxGeometry(w * 2, h * 2, d * 2)).attributes.position; const p = new THREE.Vector3(); const up = new THREE.Vector3(0, 1, 0);
    for (let c = -SIDE; c <= SIDE; c++) for (let r = 0; r < ROWS; r++) {
      if (taken.has(`${c},${r}`)) continue;
      const s = slot(c, r); const far = Math.hypot(c * 3.72, (r - MID) * ROW);
      for (let i = 0; i < edges.count; i++) { p.fromBufferAttribute(edges, i).applyAxisAngle(up, s.turn); v.push(s.x + p.x, s.y + h + p.y, s.z + p.z); mid.push(far, (c * 7.13 + r * 3.71) % 6.28); }
    }
    const geo = new THREE.BufferGeometry(); geo.setAttribute('position', new THREE.Float32BufferAttribute(v, 3)); geo.setAttribute('mid', new THREE.Float32BufferAttribute(mid, 2));
    const m = new THREE.LineBasicMaterial({ color: '#5b6b88', transparent: true, opacity: 0.5, depthWrite: false });
    m.onBeforeCompile = s => {
      Object.assign(s.uniforms, { reveal, time });
      s.vertexShader = `attribute vec2 mid; varying vec2 vMid;\n${s.vertexShader}`.replace('#include <begin_vertex>', '#include <begin_vertex>\nvMid = mid;');
      s.fragmentShader = `varying vec2 vMid; uniform float reveal; uniform float time;\n${s.fragmentShader}`.replace('#include <opaque_fragment>', 'float front = reveal - vMid.x; diffuseColor.a *= smoothstep(0., 7., front) * (0.62 + 0.38 * sin(time * 0.9 + vMid.y)) + 0.8 * smoothstep(0., 2., front) * (1. - smoothstep(2., 9., front));\n#include <opaque_fragment>');
    };
    scene.add(new THREE.LineSegments(geo, m));
  }
  // The place in the middle: free, and lit.
  const yours = new THREE.Group();
  const warm = new THREE.LineBasicMaterial({ color: ink.own, toneMapped: false, transparent: true }); const glow = new THREE.MeshBasicMaterial({ color: ink.own, transparent: true, opacity: 0.2, depthWrite: false, toneMapped: false });
  {
    const s = slot(0, MID); yours.position.set(s.x, s.y, s.z);
    for (const grow of [0, 0.02, 0.04]) { const e = new THREE.LineSegments(new THREE.EdgesGeometry(new THREE.BoxGeometry(2.9 + grow, TOP + grow, 2.1 + grow)), warm); e.position.y = TOP / 2; yours.add(e); }
    const fill = new THREE.Mesh(new THREE.BoxGeometry(2.88, TOP - 0.02, 2.08), glow); fill.position.y = TOP / 2; yours.add(fill);
    const tag = makeTag(words.yours); tag.position.set(0, TOP / 2, 1.1); tag.scale.multiplyScalar(0.78); yours.add(tag); yours.userData.tag = tag; scene.add(yours);
  }

  // ---- The one that comes down ----
  const main = makeModule({ open: true }); scene.add(main);
  const price = makePrice(); price.position.set(0.8, 1.02, 1.09); main.add(price); price.userData.draw(words.ways[0]);
  const rack = new THREE.Group(); scene.add(rack);
  rack.add(block(5.1, 0.08, 0.7, 0.01, paint.dark, 0, 0.04, RZ));
  const slots = agents.map((_, i) => (i - (agents.length - 1) / 2) * 1.2);
  const carts = agents.map((a, i) => { const g = makeAgent(a); scene.add(g); return { g, a, t: 0, x: slots[i] }; });
  let agent = 0; let wait = 0; let chosen = pick; let own = ''; let mine = false;

  // The line: up to three more leave their shelves, each with an agent of its own; belts join them.
  const helpers = [2, 1, 3].map(i => { const g = makeAgent(agents[i]); scene.add(g); return g; });
  const belts = Array.from({ length: 3 }, (_, n) => {
    const g = makeBelt(GX - 2.9); scene.add(g); const { length } = g.userData;
    return { g, length, pieces: Array.from({ length: 3 }, (_, i) => { const m = makePiece(); g.add(m); return { m, p: i / 3 * length }; }) };
  });
  let row = [];
  const lineUp = () => { row = modules[chosen].line.filter((_, i) => i % 2 === 0); };
  const spot = k => (k - (row.length - 1) / 2) * GX;

  const { ghost, ...things } = makeGhosts();
  const places = { mill: [-23, -7, 5.4], arm: [-16, 3, 5], human: [-4.5, -8, 6], market: [12, 3, 4.6], port: [7, -9, 10.4], truck: [-1, 8, 4.6] };
  const far = Object.entries(places).map(([id, [x, z, high]], i) => {
    const g = things[id]; g.position.set(x, 0, z); const tag = makeTag(words.far[i], true); tag.position.set({ port: 6.5, truck: 5.4, market: 3.2 }[id] || 2.6, high, 0); tag.scale.multiplyScalar(1.5); tag.material.fog = false; g.add(tag); scene.add(g); return { g, tag, i };
  });
  ghost.line.fog = ghost.glass.fog = false;

  const set = { at: 0, open: 0, line: 0, far: 0, price: 0 };
  let w = 1; let h = 1; let running = 0; let shown = ''; let seated = -1; let swing = 0; let press = 0; let over = null; let born = 0; let aside = 0;

  // One view per chapter: turn, height angle, distance, look-at x y z, and where on the canvas that sits.
  const WY = rowY(MID) + 0.85; const WZ = CZ - R;
  const views = phone
    ? [[-9, 5, 40, 0, WY, WZ, 0, 0], [-16, 17, 20, 0.2, 1.8, 0.8, 0, 0], [40, 34, 50, 0, 0.6, 0, 0, 0], [24, 16, 20, 0, 2.1, 0, 0, 0], [12, 4, 24, 0, WY, WZ, 0, 0], [-14, 27, 120, 0, 9, -8, 0, 0]]
    : [[-15, 4, 46, 0, WY, WZ, 0.242, 0.04], [-28, 14, 22, 0, 1.9, 0.6, -0.032, 0.02], [29, 27, 45, 0, 0.6, 0, -0.1, 0.07], [26, 13, 19.5, 0, 2.2, 0, 0.03, 0.03], [-15, 5, 35, 0, WY, WZ, -0.09, 0.13], [-10, 21, 106, 0, 9, -8, -0.1, 0.11]];
  const needs = [[11.4, 8.6], [6.6, 6.4], [16, 12.5], [5.2, 5.4], [8.4, 6], [66, 40]];
  const fogs = [[46, 105], [24, 70], [46, 92], [22, 66], [27, 80], [105, 250]];
  const fit = gaps => gaps.forEach(([top, bottom], i) => {
    const tall = 2 * Math.tan(camera.fov * Math.PI / 360);
    views[i][2] = Math.max(needs[i][0] * h / w, needs[i][1] * h / Math.max(60, bottom - top)) / tall;
    views[i][7] = (top + bottom) / 2 / h - 0.5;
  });
  const view = new Array(8).fill(0);

  function look() {
    const i = Math.min(views.length - 2, Math.floor(set.at)); const t = smooth(set.at - i);
    for (let k = 0; k < 8; k++) view[k] = k === 2 ? Math.exp(lerp(Math.log(views[i][2]), Math.log(views[i + 1][2]), t)) : lerp(views[i][k], views[i + 1][k], t);
    // A narrow screen shows three columns: it follows the chosen module along the shelf.
    if (phone) view[3] += aside * 3.4 * (1 - smooth(set.at, 0, 0.8));
    const [az, el, reach, x, y, z, fx, fy] = view; const d = reach * (phone ? 1 : Math.max(1, 1.5 * h / w)); const a = (az + swing) * Math.PI / 180; const e = el * Math.PI / 180;
    camera.position.set(x + Math.sin(a) * Math.cos(e) * d, y + Math.sin(e) * d, z + Math.cos(a) * Math.cos(e) * d);
    camera.lookAt(x, y, z); camera.setViewOffset(w, h, -fx * w, -fy * h, w, h);
    const grow = phone ? Math.max(1, d / [45, 20, 41, 19.5, 27, 104][Math.round(set.at)]) : 1;
    scene.fog.near = lerp(fogs[i][0], fogs[i + 1][0], t) * grow; scene.fog.far = lerp(fogs[i][1], fogs[i + 1][1], t) * grow;
    const half = [17, 8, 13, 8, 19, 30].reduce((sum, v, n) => sum + v * Math.max(0, 1 - Math.abs(set.at - n)), 0);
    const s = key.shadow.camera; if (Math.abs(s.right - half) > 0.05) { s.left = s.bottom = -half; s.right = s.top = half; s.updateProjectionMatrix(); }
    key.target.position.set(x, y, z); key.position.set(x - 14, y + 22, z + 22);
  }

  const mix = (g, a, b, t, high = 0) => { g.position.set(lerp(a.x, b.x, t), lerp(a.y, b.y, t) + Math.sin(t * Math.PI) * high, lerp(a.z, b.z, t)); g.rotation.y = lerp(a.turn, b.turn, t); };
  function wall(dt) {
    born += dt; time.value += dt; reveal.value = born * 26; const at = set.at;
    const near = item(chosen); aside += (Math.max(-1, Math.min(1, near.c)) - aside) * (1 - Math.exp(-dt * 4)); const down = smooth(at); const up = smooth(at, 3.05, 4); const turned = smooth(at, 2.1, 2.95);
    // Off the shelf and down to the floor, into its place in the line, around once as the visitor's own, and up again.
    const k = Math.max(0, row.indexOf(chosen)); const x = spot(k) * smooth(at, 1.15, 1.9) * (1 - smooth(at, 2.1, 2.9));
    mix(main, slot(near.c, near.r, 1.5 * near.out), { x, y: 0, z: 0, turn: 0 }, down, 1.4);
    if (at > 3) { const home = slot(0, MID, 0.35 + (1 - smooth(at, 3.7, 4)) * 3); mix(main, { x: 0, y: 0, z: 0, turn: 0 }, home, up, 0.6); }
    main.rotation.y += Math.PI * 2 * (smooth(at, 0.1, 0.9) + turned);
    mine = turned > 0.5; main.visible = at > 0.02;
    main.userData.skin.color.set(COATS[mine ? 'own' : COAT[chosen]][0]);
    const tag = smooth(set.price); price.visible = tag > 0.01 && mine; price.scale.setScalar(Math.max(0.001, tag));
    for (const i of items) {
      const goal = i.id === chosen && at < 0.5 ? 1 : i.id === over ? 0.45 : 0; i.out += (goal - i.out) * (1 - Math.exp(-dt * 7));
      const place = row.indexOf(i.id); const joins = place >= 0 && i.id !== chosen;
      const t = joins ? smooth(set.line, place * 0.1, place * 0.1 + 0.6) : 0;
      mix(i.g, slot(i.c, i.r, 1.5 * i.out), { x: spot(place), y: 0, z: 0, turn: 0 }, t, 2);
      i.g.visible = i.id !== chosen || at <= 0.02 || mine; const show = smooth(born * 1.6 - Math.hypot(i.c, i.r - MID) * 0.22, 0, 0.9); i.g.scale.setScalar(Math.max(0.001, show));
    }
    let n = 0; for (const [place, id] of row.entries()) if (id !== chosen) { const g = helpers[n++]; const t = smooth(set.line, place * 0.1 + 0.5, place * 0.1 + 0.8); g.visible = t > 0.001; g.position.set(spot(place), lerp(7, TOP - 0.3, t), 0); g.scale.setScalar(Math.max(0.001, t)); }
    while (n < 3) helpers[n++].visible = false;
    const free = 1 - smooth(at, 3.75, 3.98); yours.visible = free > 0.01; warm.opacity = free; glow.opacity = free * (0.2 + 0.1 * Math.sin(time.value * 2)); yours.userData.tag.material.opacity = free;
  }

  function plug(dt) {
    wait = Math.max(0, wait - dt); const at = set.at;
    const rise = main.userData.open(set.open);
    const show = smooth(at, 0.45, 0.95) * (1 - smooth(at, 1.1, 1.5));
    rack.visible = show > 0.01; rack.position.y = lerp(-1.2, 0, show); rack.scale.setScalar(Math.max(0.001, show));
    // The chosen agent waits in the rack until its module has landed, and leaves before the module becomes the visitor's.
    const works = at > 0.82 && at < 2.15;
    carts.forEach((c, i) => {
      const goal = i === agent && works && wait === 0; c.t = goal ? Math.min(1, c.t + dt / 1.25) : Math.max(0, c.t - dt / (at > 2 ? 0.5 : 1.05));
      const t = c.t; const across = smooth(t, 0.2, 0.72); const down = t > 0.72 ? Math.pow((t - 0.72) / 0.28, 2.2) : 0;
      const lift = smooth(t, 0, 0.36) * (phone ? 1.7 : 2.4) + TOP * across; const m = main.position;
      c.g.position.set(lerp(c.x, m.x, across), m.y + (down ? lerp(0.08 + lift, TOP - 0.3 + rise, down) : 0.08 + lift), lerp(RZ, m.z, across));
      c.g.rotation.set(0, across * Math.PI * 2, Math.sin(across * Math.PI) * -0.16);
      const size = Math.max(0.001, t > 0.05 ? (at > 2 ? smooth(t, 0.4, 0.8) : 1) : show); c.g.scale.setScalar(size * lerp(SMALL, 1, smooth(t, 0, 0.6))); c.g.visible = size > 0.01; if (t <= 0.05) c.g.position.y = lerp(-1.4, 0.08 + lift, show);
      if (goal && t === 1 && seated !== i) { seated = i; press = 1; }
      if (!goal && seated === i && t < 0.86) seated = -1;
    });
    press = Math.max(0, press - dt * 3.4); const squash = 1 - Math.sin(press * Math.PI) * 0.05; main.scale.set(1 + (1 - squash) * 0.5, squash, 1 + (1 - squash) * 0.5);
  }

  function run(dt) {
    if (seated >= 0) running += dt / PERIOD;
    belts.forEach((b, i) => {
      const k = i < row.length - 1 ? smooth(set.line, 0.45 + i * 0.12, 0.75 + i * 0.12) : 0; b.g.visible = k > 0.001; if (!b.g.visible) return;
      b.g.position.set(spot(i) + GX / 2, lerp(-0.7, 0, k), 0);
      for (const x of b.pieces) { x.p = (x.p + dt * 0.62) % b.length; b.g.userData.at(x.p, x.m); }
    });
    floor.material.opacity = SHADE * (1 - smooth(set.at, 4, 4.6));
    ghost.line.opacity = 0.85 * smooth(set.far, 0, 0.3); ghost.glass.opacity = 0.1 * smooth(set.far, 0, 0.3);
    far.forEach(f => { const t = smooth(set.far, f.i * 0.1, f.i * 0.1 + 0.4); f.g.visible = t > 0.001; f.g.scale.set(1.2, 1.2 * Math.max(0.001, t), 1.2); f.tag.visible = !phone; f.tag.material.opacity = smooth(t, 0.7, 1); });
    letters();
  }
  // What stands on the front of the one that comes down: its label, its work, or the visitor's name for it.
  function letters() {
    const step = Math.floor(running); const part = running % 1; const a = carts[seated]?.a; const label = set.at < 0.5;
    const mark = mine ? `own ${own}` : label ? `label ${chosen}` : `${chosen} ${step}.${Math.round(part * 40)}.${seated}`;
    if (mark === shown) return; shown = mark; const { screen } = main.userData;
    if (mine) return drawScreen(screen, { name: own, by: words.yourBy, ink: COATS.own[1] });
    if (label) return item(chosen).draw(main);
    const { name, work } = modules[chosen]; const n = work.length;
    drawScreen(screen, { name, who: a?.name, dot: a?.color, empty: words.empty, rows: [0, 1, 2].map(i => [work[(step + i) % n], i ? 0 : part]) });
  }

  const ray = new THREE.Raycaster(); const at = new THREE.Vector2();
  const hit = (x, y, list) => { at.set(x / w * 2 - 1, 1 - y / h * 2); ray.setFromCamera(at, camera); const f = ray.intersectObjects(list.map(c => c.g).filter(g => g.visible), true)[0]; let o = f?.object; while (o) { const i = list.findIndex(c => c.g === o); if (i >= 0) return i; o = o.parent; } return -1; };
  const api = {
    set, renderer, fit,
    take(id) { if (id === chosen) return; chosen = id; lineUp(); if (set.at > 0.5) press = 1; },
    seat(i) { if (i !== agent) { agent = i; wait = 0.45; } },
    get agent() { return agent; },
    name(text) { own = text; },
    way(i) { price.userData.draw(words.ways[i]); },
    turn(v) { swing = v; },
    over(id) { over = id; },
    // What is under the pointer: an agent in the rack, a module on the shelf, or the free place.
    cart: (x, y) => hit(x, y, carts),
    module: (x, y) => { const i = hit(x, y, [...items, { g: yours }]); return i < 0 ? null : items[i]?.id ?? 'yours'; },
    letter() { for (const c of carts) c.g.userData.draw(); for (const g of helpers) g.userData.draw(); for (const i of items) i.draw(); shown = ''; },
    resize(width, height, ratio) { w = width; h = height; renderer.setPixelRatio(ratio); renderer.setSize(w, h, false); camera.aspect = w / h; camera.updateProjectionMatrix(); },
    step(dt) { wall(dt); plug(dt); run(dt); look(); },
    draw() { renderer.render(scene, camera); },
  };
  lineUp(); api.letter();
  return api;
}
