// The stage: one module, the agents that plug into it, the line it becomes part of, and the field
// beyond. What scrolling sets lives in `set`; plugging, belts and screens run on their own clock.
import * as THREE from 'three';
import { TOP, clamp, drawScreen, lerp, makeAgent, makeBelt, makeGate, makeGhosts, makeModule, makePiece, makeTag, bake, block, paint, smooth } from './parts.mjs';

function softboxes(renderer) {
  const room = new THREE.Scene(); room.background = new THREE.Color('#5b7dbd');
  const light = (w, h, x, y, z, power) => {
    const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: new THREE.Color(power, power, power), side: THREE.DoubleSide }));
    m.position.set(x, y, z); m.lookAt(0, 1, 0); room.add(m);
  };
  light(7, 7, -1, 9, 2, 6); light(2.6, 9, -8, 4, 3.4, 15); light(1.4, 8, 8, 4, 2.5, 7); light(9, 2.5, 0, 3, -9, 2.4);
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(40, 40), new THREE.MeshBasicMaterial({ color: '#1b4389' })); floor.rotation.x = -Math.PI / 2; floor.position.y = -1; room.add(floor);
  const gen = new THREE.PMREMGenerator(renderer); const map = gen.fromScene(room, 0.03).texture; gen.dispose(); return map;
}

const GX = 5.6; const GZ = 5; // the field's grid
const GATE = 0.52; // where on its belt the gate stands
const RZ = 3.5; const SMALL = 0.66; // the rack, and how small an agent stands on it
const PERIOD = 2.4; // one piece of work

export function createStage(canvas, { phone, words, agents, pick }) {
  const renderer = new THREE.WebGLRenderer({ canvas, alpha: true, antialias: true, powerPreference: 'high-performance' });
  renderer.toneMapping = THREE.NeutralToneMapping; renderer.toneMappingExposure = 1.02;
  renderer.shadowMap.enabled = true; renderer.shadowMap.type = THREE.VSMShadowMap;
  const scene = new THREE.Scene(); scene.environment = softboxes(renderer); scene.environmentIntensity = 0.72;
  scene.add(new THREE.HemisphereLight('#ffffff', '#9db4de', 0.6));
  const camera = new THREE.PerspectiveCamera(26, 1, 0.5, 300);
  const key = new THREE.DirectionalLight('#fff4e6', 2.1); key.castShadow = true;
  key.shadow.mapSize.set(phone ? 1024 : 2048, phone ? 1024 : 2048); Object.assign(key.shadow.camera, { near: 1, far: 70 });
  key.shadow.radius = 6; key.shadow.blurSamples = phone ? 8 : 14; key.shadow.bias = -0.0004; key.shadow.normalBias = 0.03;
  scene.add(key, key.target);
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(400, 400), new THREE.ShadowMaterial({ color: '#07173a', opacity: 0.42 }));
  floor.rotation.x = -Math.PI / 2; floor.receiveShadow = true; scene.add(floor);

  // The first module and the four agents that can work it.
  const main = makeModule({ open: true }); scene.add(main);
  const rack = new THREE.Group(); scene.add(rack);
  rack.add(block(5.1, 0.24, 0.84, 0.1, paint.shell, 0, 0.12, RZ));
  const slots = agents.map((_, i) => (i - (agents.length - 1) / 2) * 1.2);
  for (const x of slots) rack.add(block(0.9, 0.05, 0.3, 0.02, paint.dark, x, 0.245, RZ));
  bake(rack);
  const carts = agents.map((a, i) => { const g = makeAgent(a); scene.add(g); return { g, a, t: 0, x: slots[i] }; });
  let chosen = pick; let wait = 0;

  // The other five, where the module graph really links them.
  const spots = { ideas: [-1, 0], social: [1, 0], results: [0, -1], inbox: [0, -2], sales: [1, -2] };
  const sitting = { ideas: 2, social: 3, results: 1, inbox: 0, sales: -1 };
  const others = Object.entries(spots).map(([id, [cx, cz]], i) => {
    const g = new THREE.Group(); const m = makeModule(); const who = sitting[id] < 0 ? words.you : agents[sitting[id]]; const a = makeAgent(who); a.position.y = TOP - 0.3; g.add(m, a);
    g.position.set(cx * GX, 0, cz * GZ); scene.add(g);
    return { g, i, id, draw: () => { a.userData.draw(); drawScreen(m.userData.screen, { name: words.modules[id], who: who.name, dot: who.color, count: words.counts[i] }); } };
  });
  const E = 1.5; const F = 1.1; // from a module's middle to its side, and to its front
  const belts = [
    { path: [[E - 0.3, 0], [GX - E + 0.3, 0]], main: true },
    { path: [[-GX + E - 0.3, 0], [-E + 0.3, 0]] },
    { path: [[GX, -F + 0.3], [GX, -GZ], [E - 0.3, -GZ]] },
    { path: [[-E + 0.3, -GZ], [-GX, -GZ], [-GX, -F + 0.3]] },
    { path: [[0, -2 * GZ + F - 0.3], [0, -GZ - F + 0.3]] },
    { path: [[E - 0.3, -2 * GZ], [GX - E + 0.3, -2 * GZ]] },
  ].map((b, n) => {
    const g = makeBelt(b.path); scene.add(g); const { length } = g.userData;
    const pieces = Array.from({ length: Math.max(3, Math.ceil(length / 1.35)) }, (_, i) => { const m = makePiece(i + n); g.add(m); return { m, p: b.main ? -1 : i / Math.ceil(length / 1.35) * length }; });
    return { ...b, g, length, pieces };
  });
  const gate = makeGate(); gate.position.set(lerp(E - 0.3, GX - E + 0.3, GATE) + 0.42, 0, 0); scene.add(gate);

  // The field: empty places, and what may stand on them one day.
  const pads = new THREE.Group(); scene.add(pads);
  {
    const geo = new THREE.BufferGeometry(); const v = []; const taken = new Set(['0,0', ...Object.values(spots).map(s => s.join())]);
    for (let x = -9; x <= 9; x++) for (let z = -14; z <= 3; z++) if (!taken.has(`${x},${z}`)) { const a = x * GX; const b = z * GZ; const s = 0.42; for (const [dx, dz] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) v.push(a, 0.01, b, a + dx * s, 0.01, b + dz * s); }
    geo.setAttribute('position', new THREE.Float32BufferAttribute(v, 3));
    pads.add(new THREE.LineSegments(geo, new THREE.LineBasicMaterial({ color: '#a9c4ff', transparent: true, opacity: 0.6 })));
  }
  const { ghost, ...things } = makeGhosts();
  const places = { mill: [-2.9, 0.9, 5], arm: [-3.4, -1.3, 5.2], human: [-2.5, -3.3, 6], market: [-0.6, -4.6, 6], port: [1.5, -5, 10.2], truck: [2.4, -2.1, 4.6] };
  const far = Object.entries(places).map(([id, [x, z, high]], i) => {
    const g = things[id]; g.position.set(x * GX, 0, z * GZ); const tag = makeTag(words.far[i]); tag.position.set({ port: 6.5, truck: 5.4, market: 3.2 }[id] || 2.6, high, 0); tag.scale.multiplyScalar(1.45); g.add(tag); scene.add(g); return { g, tag, i };
  });

  const set = { at: 0, open: 0, rack: 1, line: 0, gate: 0, alone: 0, far: 0, approved: false };
  let w = 1; let h = 1; let clock = 0; let running = 0; let shown = ''; let done = 0; let seated = -1; let swing = 0; let press = 0;

  // One view per chapter: turn, height angle, distance, look-at x y z, and where on the canvas that sits.
  const views = phone
    ? [[-20, 26, 20, 0, 1.2, 1, 0, 0], [-26, 17, 20, 0, 2.4, 0, 0, 0], [16, 24, 20, 0, 1.3, 1, 0, 0], [34, 40, 50, 0, 0.6, -5, 0, 0], [24, 25, 20, 2.8, 0.9, 0, 0, 0], [-16, 33, 120, 1, 4, -10, 0, 0]]
    : [[-24, 24, 19, 0, 1.2, 1, 0.215, 0.03], [-30, 15, 19, 0, 2.45, 0, 0.045, 0.02], [18, 24, 21.5, 0, 1.25, 1, 0.05, 0.01], [30, 36, 47, 0.3, 0.6, -5, -0.12, 0.13], [20, 24, 18, 2.8, 0.9, 0, -0.12, 0.14], [-17, 25, 106, 0, 2, -9, -0.12, 0.165]];
  const needs = [[8, 5.7], [4.8, 6], [8.6, 5.4], [18.5, 13.5], [8.8, 4.4], [47, 42]];
  const fit = gaps => gaps.forEach(([top, bottom], i) => {
    const tall = 2 * Math.tan(camera.fov * Math.PI / 360);
    views[i][2] = Math.max(needs[i][0] * h / w, needs[i][1] * h / Math.max(60, bottom - top)) / tall;
    views[i][7] = (top + bottom) / 2 / h - 0.5;
  });
  const view = new Array(8).fill(0);

  function look() {
    const i = Math.min(views.length - 2, Math.floor(set.at)); const t = smooth(set.at - i);
    for (let k = 0; k < 8; k++) view[k] = k === 2 ? Math.exp(lerp(Math.log(views[i][2]), Math.log(views[i + 1][2]), t)) : lerp(views[i][k], views[i + 1][k], t);
    const [az, el, reach, x, y, z, fx, fy] = view; const d = reach * (phone ? 1 : Math.max(1, 1.5 * h / w)); const a = (az + swing) * Math.PI / 180; const e = el * Math.PI / 180;
    camera.position.set(x + Math.sin(a) * Math.cos(e) * d, y + Math.sin(e) * d, z + Math.cos(a) * Math.cos(e) * d);
    camera.lookAt(x, y, z); camera.setViewOffset(w, h, -fx * w, -fy * h, w, h);
    const half = lerp(9, 17, smooth(set.at, 2.2, 3)) - lerp(0, 8, smooth(set.at, 3.2, 4)) + lerp(0, 12, smooth(set.at, 4, 5));
    const s = key.shadow.camera; if (Math.abs(s.right - half) > 0.05) { s.left = s.bottom = -half; s.right = s.top = half; s.updateProjectionMatrix(); }
    const tz = Math.max(z, -6); key.target.position.set(x, 0, tz); key.position.set(x - 14, 24, tz + 14);
  }

  function plug(dt) {
    wait = Math.max(0, wait - dt);
    const rise = main.userData.open(set.open);
    const show = set.rack;
    rack.visible = show > 0.01; rack.position.y = lerp(-1.2, 0, show); rack.scale.setScalar(Math.max(0.001, show));
    carts.forEach((c, i) => {
      const goal = i === chosen ? 1 : 0; if (goal ? wait === 0 : true) c.t = goal ? Math.min(1, c.t + dt / 1.25) : Math.max(0, c.t - dt / 1.05);
      const t = c.t; const across = smooth(t, 0.2, 0.72); const down = t > 0.72 ? Math.pow((t - 0.72) / 0.28, 2.2) : 0;
      const lift = smooth(t, 0, 0.36) * (phone ? 1.7 : 2.4) + TOP * across;
      const y = lerp(0.12 + lift, TOP - 0.3 + rise, down);
      c.g.position.set(lerp(c.x, 0, across), down ? y : 0.12 + lift, lerp(RZ, 0, across));
      c.g.rotation.set(0, across * Math.PI * 2, Math.sin(across * Math.PI) * -0.16);
      const size = Math.max(0.001, t > 0.05 ? 1 : show); c.g.scale.setScalar(size * lerp(SMALL, 1, smooth(t, 0, 0.6))); c.g.visible = size > 0.01; if (t <= 0.05) c.g.position.y = lerp(-1.4, 0.12 + lift, show);
      if (goal && t === 1 && seated !== i) { seated = i; press = 1; }
      if (!goal && seated === i && t < 0.86) seated = -1;
    });
    press = Math.max(0, press - dt * 3.4); const squash = 1 - Math.sin(press * Math.PI) * 0.05; main.scale.set(1 + (1 - squash) * 0.5, squash, 1 + (1 - squash) * 0.5);
  }

  function run(dt) {
    if (seated >= 0) running += dt / PERIOD;
    const step = Math.floor(running); const first = belts[0]; const shut = set.gate > 0.4 && !set.approved; const stop = first.length * GATE;
    if (step > done) {
      done = step; const free = first.pieces.find(x => x.p < 0); const last = Math.min(...first.pieces.filter(x => x.p >= 0).map(x => x.p));
      if (free && !(last < 0.75)) free.p = 0;
    }
    const queue = first.pieces.filter(x => x.p >= 0).sort((a, b) => b.p - a.p); let ahead = Infinity;
    for (const x of queue) {
      let p = x.p + dt * 0.62; if (shut && x.p <= stop + 0.02) p = Math.min(p, Math.max(x.p, stop)); p = Math.min(p, Math.max(x.p, ahead - 0.8));
      x.p = p; ahead = p; if (p > first.length) x.p = -1;
    }
    for (const b of belts) for (const x of b.pieces) {
      if (!b.main) x.p = (x.p + dt * 0.62) % b.length;
      x.m.visible = x.p >= 0; if (x.m.visible) b.g.userData.at(x.p, x.m);
    }
    const part = running % 1; const items = words.items; const n = items.length;
    const now = [[items[step % n], part], [items[(step + 1) % n], 0], [items[(step + 2) % n], 0]];
    const a = carts[seated]?.a; const mark = `${step}.${Math.round(part * 40)}.${seated}`;
    if (mark !== shown) { shown = mark; drawScreen(main.userData.screen, { name: words.modules.studio, who: a?.name, dot: a?.color, rows: Object.assign({ items: now }, { empty: words.empty, items: a ? now : now.map(([t], i) => [t, i ? 0 : part]) }) }); }
  }

  function line() {
    others.forEach(o => { const k = smooth(set.line, o.i * 0.09, o.i * 0.09 + 0.42) * (o.id === 'social' ? 1 : 1 - set.alone); o.g.visible = k > 0.001; o.g.scale.setScalar(Math.max(0.001, lerp(0.4, 1, k))); o.g.position.y = lerp(-5, 0, k) + Math.sin(k * Math.PI) * 0.7; });
    belts.forEach((b, i) => { if (b.main) return; const k = smooth(set.line, 0.36 + i * 0.07, 0.66 + i * 0.07) * (1 - set.alone); b.g.visible = k > 0.001; b.g.position.y = lerp(-0.7, 0, k); });
    const k = smooth(set.gate, 0, 0.5); gate.visible = k > 0.001; gate.scale.setScalar(Math.max(0.001, k));
    pads.visible = set.line > 0.01; pads.children[0].material.opacity = (0.22 + 0.4 * set.far) * smooth(set.line, 0, 0.6);
    ghost.line.opacity = 0.85 * smooth(set.far, 0, 0.3); ghost.glass.opacity = 0.1 * smooth(set.far, 0, 0.3);
    far.forEach(f => { const t = smooth(set.far, f.i * 0.1, f.i * 0.1 + 0.4); f.g.visible = t > 0.001; f.g.scale.set(1.2, 1.2 * Math.max(0.001, t), 1.2); f.tag.visible = !phone; f.tag.material.opacity = smooth(t, 0.7, 1); });
  }

  let gateNow = 0;
  const ray = new THREE.Raycaster(); const at = new THREE.Vector2();
  const api = {
    set, renderer, fit,
    choose(i) { if (i !== chosen) { chosen = i; wait = 0.45; } },
    get chosen() { return chosen; },
    turn(v) { swing = v; },
    // Which agent is under the pointer, if any.
    hit(x, y) { at.set(x / w * 2 - 1, 1 - y / h * 2); ray.setFromCamera(at, camera); const f = ray.intersectObjects(carts.map(c => c.g), true)[0]; return f ? carts.findIndex(c => { let o = f.object; while (o) { if (o === c.g) return true; o = o.parent; } return false; }) : -1; },
    letter() { for (const c of carts) c.g.userData.draw(); others.forEach(o => o.draw()); shown = ''; },
    resize(width, height, ratio) { w = width; h = height; renderer.setPixelRatio(ratio); renderer.setSize(w, h, false); camera.aspect = w / h; camera.updateProjectionMatrix(); },
    render(dt) {
      clock += dt; plug(dt); run(dt); line();
      gateNow += ((set.approved ? 1 : 0) - gateNow) * (1 - Math.exp(-dt * 7)); gate.userData.open(gateNow);
      look(); renderer.render(scene, camera);
    },
  };
  api.letter();
  return api;
}
