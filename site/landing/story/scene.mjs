// The stage: one mug from clay to parcel. Everything is a function of the values in `set`, so that
// scrolling back undoes exactly what scrolling forward did.
import * as THREE from 'three';
import { makeBody, makeGlaze, makeHandle } from './mug.mjs';

const lerp = (a, b, t) => a + (b - a) * t;
const clamp = t => Math.min(1, Math.max(0, t));
const smooth = (t, a = 0, b = 1) => { const x = clamp((t - a) / (b - a)); return x * x * (3 - 2 * x); };

function softboxes(renderer) {
  const room = new THREE.Scene();
  room.background = new THREE.Color('#5b7dbd');
  const light = (w, h, x, y, z, power) => {
    const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: new THREE.Color(power, power, power), side: THREE.DoubleSide }));
    m.position.set(x, y, z); m.lookAt(0, 1, 0); room.add(m);
  };
  light(7, 7, -1, 9, 2, 6);
  light(2.6, 9, -8, 4, 3.4, 15);
  light(1.4, 8, 8, 4, 2.5, 7);
  light(9, 2.5, 0, 3, -9, 2.4);
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(40, 40), new THREE.MeshBasicMaterial({ color: '#1b4389' }));
  floor.rotation.x = -Math.PI / 2; floor.position.y = -1; room.add(floor);
  const gen = new THREE.PMREMGenerator(renderer);
  const map = gen.fromScene(room, 0.03).texture;
  gen.dispose();
  return map;
}

function carton(label) {
  const W = 3.5; const D = 2.7; const H = 2.35; const T = 0.05;
  const g = new THREE.Group();
  const side = new THREE.MeshStandardMaterial({ color: '#c4935c', roughness: 0.88 });
  const inner = new THREE.MeshStandardMaterial({ color: '#a97a49', roughness: 0.95 });
  const panel = (w, h) => { const m = new THREE.Mesh(new THREE.BoxGeometry(w, h, T), [side, side, side, side, side, inner]); m.castShadow = m.receiveShadow = true; return m; };
  const wall = (w, x, z, turn, flapLength) => {
    const p = new THREE.Group(); p.position.set(x, 0, z); p.rotation.y = turn;
    const m = panel(w, H); m.position.y = H / 2; p.add(m);
    const hinge = new THREE.Group(); hinge.position.y = H; p.add(hinge);
    const f = panel(w - 0.03, flapLength); f.position.y = flapLength / 2; hinge.add(f);
    g.add(p); return hinge;
  };
  const front = wall(W, 0, D / 2, 0, D / 2); const back = wall(W, 0, -D / 2, Math.PI, D / 2);
  const right = wall(D, W / 2, 0, Math.PI / 2, D / 2); const left = wall(D, -W / 2, 0, -Math.PI / 2, D / 2);
  const base = new THREE.Mesh(new THREE.BoxGeometry(W, T, D), inner); base.position.y = T / 2; g.add(base);
  const tape = new THREE.Mesh(new THREE.BoxGeometry(W + 0.06, 0.012, 0.42), new THREE.MeshStandardMaterial({ color: '#1f4b99', roughness: 0.35 }));
  tape.position.y = H + 0.085; g.add(tape);
  const ends = [-1, 1].map(s => { const e = new THREE.Mesh(new THREE.BoxGeometry(0.012, 0.55, 0.42), tape.material); e.position.set(s * (W / 2 + 0.034), H - 0.19, 0); g.add(e); return e; });
  const paper = document.createElement('canvas'); paper.width = 640; paper.height = 400;
  const tex = new THREE.CanvasTexture(paper); tex.colorSpace = THREE.SRGBColorSpace; tex.anisotropy = 8;
  const sticker = new THREE.Mesh(new THREE.PlaneGeometry(1.6, 1), new THREE.MeshStandardMaterial({ map: tex, roughness: 0.7 }));
  sticker.position.set(0.62, 1.05, D / 2 + T / 2 + 0.004); g.add(sticker);
  g.userData.close = t => {
    const s = smooth(t, 0, 0.42) ; const f = smooth(t, 0.34, 0.78);
    left.rotation.x = right.rotation.x = lerp(0.62, -Math.PI / 2 - 0.0, s);
    front.rotation.x = lerp(0.72, -Math.PI / 2 + 0.03, f); back.rotation.x = lerp(0.72, -Math.PI / 2 + 0.03, f);
    const k = smooth(t, 0.78, 1); tape.visible = k > 0; tape.scale.x = Math.max(0.001, k); tape.position.x = -(W + 0.06) / 2 * (1 - k);
    ends[0].visible = k > 0.02; ends[1].visible = k > 0.98;
  };
  g.userData.write = lines => {
    const c = paper.getContext('2d'); c.fillStyle = '#fff'; c.fillRect(0, 0, 640, 400); c.fillStyle = '#14181f';
    c.font = '600 58px "IBM Plex Sans", sans-serif'; c.fillText(lines[0], 40, 92);
    c.font = '400 44px "IBM Plex Sans", sans-serif'; c.fillText(lines[1], 40, 160); c.fillText(lines[2], 40, 218);
    let x = 40; let seed = 7; while (x < 590) { seed = (seed * 73 + 41) % 97; const w = 3 + seed % 9; c.fillRect(x, 268, w, 92); x += w + 4 + seed % 6; }
    tex.needsUpdate = true;
  };
  g.userData.write(label);
  g.userData.close(0);
  return g;
}

export function createStage(canvas, { phone, label }) {
  const renderer = new THREE.WebGLRenderer({ canvas, alpha: true, antialias: true, powerPreference: 'high-performance' });
  renderer.toneMapping = THREE.NeutralToneMapping;
  renderer.toneMappingExposure = 1.02;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.VSMShadowMap;
  const scene = new THREE.Scene();
  scene.environment = softboxes(renderer);
  scene.environmentIntensity = 0.78;
  scene.add(new THREE.HemisphereLight('#ffffff', '#e8c9a4', 0.75));
  const camera = new THREE.PerspectiveCamera(26, 1, 0.1, 80);

  const key = new THREE.DirectionalLight('#fff4e6', 2.2);
  key.position.set(-5.5, 9, 5.5); key.castShadow = true;
  key.shadow.mapSize.set(phone ? 1024 : 2048, phone ? 1024 : 2048);
  Object.assign(key.shadow.camera, { left: -8, right: 8, top: 7, bottom: -7, near: 1, far: 26 });
  key.shadow.radius = 7; key.shadow.blurSamples = phone ? 10 : 16; key.shadow.bias = -0.0004; key.shadow.normalBias = 0.03;
  scene.add(key);

  const floor = new THREE.Mesh(new THREE.PlaneGeometry(90, 90), new THREE.ShadowMaterial({ color: '#07173a', opacity: 0.42 }));
  floor.rotation.x = -Math.PI / 2; floor.receiveShadow = true; scene.add(floor);

  const wheel = new THREE.Group();
  const plate = new THREE.Mesh(new THREE.CylinderGeometry(1.72, 1.72, 0.14, 128), new THREE.MeshStandardMaterial({ color: '#dfe5f0', roughness: 0.5 }));
  plate.position.y = 0.07; plate.castShadow = plate.receiveShadow = true; wheel.add(plate);
  const rings = new THREE.MeshStandardMaterial({ color: '#c3ccdc', roughness: 0.6 });
  for (const r of [1.3, 1.5]) { const t = new THREE.Mesh(new THREE.TorusGeometry(r, 0.008, 6, 128), rings); t.rotation.x = Math.PI / 2; t.position.y = 0.142; wheel.add(t); }
  scene.add(wheel);

  const glaze = makeGlaze();
  const handle = makeHandle();
  const newMug = () => {
    const g = new THREE.Group(); const body = new THREE.Mesh(makeBody(), glaze); const h = new THREE.Mesh(handle, glaze);
    for (const m of [body, h]) { m.castShadow = true; m.receiveShadow = true; }
    g.add(body, h); g.userData = { body, h }; scene.add(g); return g;
  };
  const one = newMug(); const two = newMug(); two.visible = false;
  const box = carton(label); box.visible = false; scene.add(box);

  // What the page asks for. `at` runs 0..5 over the chapters, the rest are 0..1 within one.
  const set = { form: 0, spin: 0, at: 0, second: 0, pack: 0, close: 0, ship: 0, again: 0 };
  let w = 1; let h = 1;
  // Camera per chapter: direction (degrees round, degrees up), distance, height looked at, and where on screen it stands.
  const views = phone
    ? [[14, 19, 17, 1.05, 0, 0], [0, 7, 17, 1.08, 0, 0], [-14, 16, 17, 1.05, 0, 0], [10, 14, 22, 1.05, 0, 0], [-24, 24, 22, 1.75, 0, 0], [-20, 20, 19, 1.2, 0, 0]]
    : [[14, 17, 11.2, 1.08, 0.225, 0.02], [0, 6, 12.6, 1.08, 0.045, 0.01], [-16, 15, 14.6, 1.1, 0.035, 0.02], [8, 13, 20.5, 1.05, 0.045, 0.02], [-24, 24, 21, 1.5, 0.045, 0.02], [-20, 18, 17, 1.15, 0.045, 0.02]];
  // What each view must show, in scene units: width and height. On a phone the stage is the gap between the words and the card.
  const needs = [[3.9, 3.3], [3.9, 3.1], [3.9, 3.2], [5.2, 2.9], [5.7, 5.3], [5.2, 3.9]];
  const fit = gaps => gaps.forEach(([top, bottom], i) => {
    const tall = 2 * Math.tan(camera.fov * Math.PI / 360);
    views[i][2] = Math.max(needs[i][0] * h / w, needs[i][1] * h / Math.max(60, bottom - top)) / tall;
    views[i][5] = (top + bottom) / 2 / h - 0.5;
  });
  const view = [0, 0, 0, 0, 0, 0];

  function pose() {
    const i = Math.min(views.length - 2, Math.floor(set.at)); const t = smooth(set.at - i);
    for (let k = 0; k < 6; k++) view[k] = lerp(views[i][k], views[i + 1][k], t);
    const [az, el, far, y, fx, fy] = view; const d = far * (phone ? 1 : Math.max(1, 1.5 * h / w)); const a = az * Math.PI / 180; const e = el * Math.PI / 180;
    camera.position.set(Math.sin(a) * Math.cos(e) * d, y + Math.sin(e) * d, Math.cos(a) * Math.cos(e) * d);
    camera.lookAt(0, y, 0);
    camera.setViewOffset(w, h, -fx * w, -fy * h, w, h);

    // The mug, its twin, and the way into the box.
    const again = set.again > 0;
    const form = again ? set.again * 0.72 : set.form;
    const packing = smooth(set.pack);
    const apart = smooth(set.second);
    const place = (g, s, k) => {
      const lift = Math.sin(clamp(k) * Math.PI) * 2.6;
      g.position.set(lerp(s * 1.24 * apart, s * 0.82, smooth(k, 0.3, 0.8)), lerp(0.14 * (1 - apart), 0.07, k) + lift, 0);
      const scale = lerp(1, 0.86, smooth(k, 0.2, 0.7)); g.scale.setScalar(scale);
    };
    place(one, -1, clamp(packing * 1.35)); place(two, 1, clamp(packing * 1.35 - 0.35));
    one.rotation.y = set.spin * (1 - apart) + lerp(0, lerp(2.2, 1.35, smooth(packing, 0, 0.4)), apart); two.rotation.y = lerp(-0.95, 1.75, smooth(packing, 0, 0.5));
    two.position.x += (1 - apart) * 9; two.visible = apart > 0.001 && !again;
    one.userData.body.geometry.userData.form(form);
    const arm = smooth(form, 0.8, 1); one.userData.h.visible = arm > 0.01; one.userData.h.scale.set(lerp(0.55, 1, arm), lerp(0.75, 1, arm), 1);
    one.visible = again || set.close < 0.8; two.visible = two.visible && set.close < 0.8;
    if (again) { one.position.set(0, 0.14, 0); one.scale.setScalar(1); one.rotation.y = set.spin; }

    const table = again ? smooth(set.again, 0, 0.25) : 1 - smooth(set.second, 0, 0.5);
    wheel.visible = table > 0.001; wheel.scale.set(table || 0.001, 1, table || 0.001); wheel.position.y = lerp(-0.15, 0, table); wheel.rotation.y = set.spin;
    if (again) one.scale.setScalar(Math.max(0.001, table));

    box.visible = set.pack > 0 || set.close > 0; if (set.ship >= 1) box.visible = false;
    const land = smooth(set.pack, 0, 0.28);
    box.position.set(set.ship * set.ship * 15, 0, 0); box.scale.setScalar(Math.max(0.001, land));
    box.userData.close(set.close);
  }

  return {
    set, renderer, box, fit,
    glaze: glaze.userData,
    resize(width, height, ratio) { w = width; h = height; renderer.setPixelRatio(ratio); renderer.setSize(w, h, false); camera.aspect = w / h; camera.updateProjectionMatrix(); },
    render() { pose(); renderer.render(scene, camera); },
    // The photograph for the post: the same mug, square, on the paper.
    photo(size) {
      const keep = { ...set }; Object.assign(set, { form: 1, at: 1, second: 0, pack: 0, close: 0, ship: 0, again: 0, spin: -0.55 });
      pose();
      const cam = new THREE.PerspectiveCamera(26, 1, 0.1, 60); cam.position.set(1.2, 2.6, 8.4); cam.lookAt(0.12, 0.98, 0);
      const ratio = renderer.getPixelRatio(); renderer.setPixelRatio(1); renderer.setSize(size, size, false);
      const back = scene.background; scene.background = new THREE.Color('#2a5db8'); renderer.render(scene, cam);
      const out = document.createElement('canvas'); out.width = out.height = size; out.getContext('2d').drawImage(canvas, 0, 0, size, size);
      scene.background = back; Object.assign(set, keep); renderer.setPixelRatio(ratio); renderer.setSize(w, h, false); pose(); renderer.render(scene, camera);
      return out.toDataURL('image/jpeg', 0.88);
    },
  };
}
