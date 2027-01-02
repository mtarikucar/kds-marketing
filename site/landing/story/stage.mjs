// One picture that is alive: a canvas on which a module's model stands, turns a little with the pointer, and gives
// way to the next. It frames a model exactly as the still pictures do, so a canvas can take a picture's place unseen.
import * as THREE from 'three';
import { aim, camera, follow, light, spring, view } from './parts.mjs';
import { makeScene } from './scenes.mjs';

const AWAY = 17;

export function createStage(canvas, { shadow = 2048 } = {}) {
  // A model stands in one scene at a time, so each stage has its own.
  const models = new Map(); const model = id => { if (!models.has(id)) models.set(id, makeScene(id)); return models.get(id); };
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: 'high-performance' });
  const scene = new THREE.Scene(); light(renderer, scene, { shadow }); const cam = camera(4 / 3);
  const turn = spring(); const tilt = spring(); const goal = { turn: 0, tilt: 0 };
  let on = []; let run = 0; let last = 0; let width = 0; let height = 0; let sharp = 1; let slow = 0; let drawn = null;

  const size = () => {
    const w = canvas.clientWidth; const h = canvas.clientHeight; if (!w || !h || (w === width && h === height)) return;
    width = w; height = h; renderer.setPixelRatio(Math.max(0.8, Math.min(devicePixelRatio, 1.75) * sharp)); renderer.setSize(w, h, false); cam.aspect = w / h; cam.updateProjectionMatrix();
  };
  const step = dt => {
    size(); const a = view.turn + follow(turn, goal.turn, dt, 6); const far = view.far * Math.max(1, 4 / 3 / cam.aspect);
    aim(cam, a, view.high + follow(tilt, goal.tilt, dt, 6), far);
    on = on.filter(m => { follow(m.x, m.to, dt, 5.5); const out = m.to && Math.abs(m.x.x - m.to) < 0.4; if (out) m.g.removeFromParent(); return !out; });
    for (const m of on) { m.t += dt; m.g.userData.tick(m.t); m.g.position.set(Math.cos(view.turn) * m.x.x, 0, -Math.sin(view.turn) * m.x.x); m.g.rotation.y = m.x.x * 0.05; }
  };
  const draw = () => { renderer.render(scene, cam); if (drawn) { drawn(); drawn = null; } };
  // A slow graphics card gets fewer pixels, not fewer pictures a second.
  const pace = ms => { slow = slow * 0.95 + (ms > 21 ? 0.05 : 0); if (slow > 0.6 && sharp > 0.5) { sharp *= 0.82; slow = 0; width = 0; } };
  const frame = now => { run = requestAnimationFrame(frame); const dt = last ? Math.min(0.05, (now - last) / 1000) : 0.016; if (last) pace(now - last); last = now; step(dt); draw(); };

  // A lost graphics card: the still picture comes back.
  canvas.addEventListener('webglcontextlost', () => canvas.parentElement?.classList.remove('alive'));

  return {
    /** Puts a module on the stage; `from` 1 or -1 brings it in from that side, 0 puts it there at once. */
    show(id, from = 0) {
      if (!from) { for (const m of on) m.g.removeFromParent(); on = []; }
      for (const m of on) m.to = m.id === id ? 0 : -from * AWAY;
      if (!on.some(m => m.id === id)) { const g = model(id); on.push({ id, g, t: 1.4, x: spring(from * AWAY), to: 0 }); scene.add(g); }
    },
    lean(x, y) { goal.turn = -x * 0.3; goal.tilt = y * 0.12; },
    /** Calls back once the next picture is on the canvas. */
    ready(f) { drawn = f; },
    play() { if (!run) { last = 0; run = requestAnimationFrame(frame); } },
    rest() { cancelAnimationFrame(run); run = 0; },
    /** For a look without a graphics card: time passes undrawn, then one picture is drawn. */
    pass(seconds) { this.rest(); for (let i = 0; i < seconds * 30; i++) step(1 / 30); draw(); },
  };
}
