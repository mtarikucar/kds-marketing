import { useEffect, useRef, useState } from 'react';
import {
  Box3, Color, DirectionalLight, DoubleSide, EdgesGeometry, HemisphereLight, LineBasicMaterial, LineSegments,
  MathUtils, Mesh, MeshStandardMaterial, PerspectiveCamera, Scene, Vector3, WebGLRenderer, type Object3D,
} from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import { requestBlob } from '@/api/client';
import { designFilePath } from '@/api/designs';

// The page's 3D view: a version's GLB, read from Jeeta with the session, turned and zoomed with
// the pointer. Its own chunk (three.js is large): the page loads it only when a model is shown.

interface Stage {
  /** Puts `model` in the scene in place of the one shown; `keepView` leaves the camera where it is. */
  show(model: Object3D, keepView: boolean): void;
  dispose(): void;
}

function release(model: Object3D): void {
  model.traverse((node) => {
    const drawn = node as Mesh | LineSegments;
    drawn.geometry?.dispose();
    const material = drawn.material;
    for (const m of Array.isArray(material) ? material : material ? [material] : []) m.dispose();
  });
}

/** Throws when the browser gives no WebGL context. */
function createStage(host: HTMLElement): Stage {
  const renderer = new WebGLRenderer({ antialias: true, alpha: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  const canvas = renderer.domElement;
  canvas.className = 'block h-full w-full touch-none';
  host.prepend(canvas);
  const scene = new Scene();
  const camera = new PerspectiveCamera(32, 1, 0.1, 100000);
  const controls = new OrbitControls(camera, canvas);
  controls.enableDamping = true;
  scene.add(new HemisphereLight(0xffffff, 0x8a94a3, 1.15));
  const key = new DirectionalLight(0xffffff, 1.6);
  key.position.set(1.2, 2.2, 1.6);
  const fill = new DirectionalLight(0xffffff, 0.5);
  fill.position.set(-1.5, 0.6, -1.2);
  scene.add(key, fill);

  const draw = () => renderer.render(scene, camera);
  const resize = () => {
    const { clientWidth: w, clientHeight: h } = host;
    if (!w || !h) return;
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    draw();
  };
  const observer = new ResizeObserver(resize);
  observer.observe(host);
  controls.addEventListener('change', draw);
  let frame = 0;
  const loop = () => {
    frame = requestAnimationFrame(loop);
    if (controls.update()) draw();
  };
  loop();
  resize();

  let shown: Object3D | null = null;
  return {
    show(model, keepView) {
      // The edges take the page's text colour, so the part reads in the light and the dark theme.
      const edge = new Color(getComputedStyle(host).color || '#1b2430');
      model.traverse((node) => {
        const mesh = node as Mesh;
        if (!mesh.isMesh) return;
        const old = mesh.material as MeshStandardMaterial;
        mesh.material = new MeshStandardMaterial({
          color: old?.color ?? new Color('#8a9199'), metalness: 0.25, roughness: 0.62, side: DoubleSide,
        });
        (Array.isArray(old) ? old : [old]).forEach((m) => m?.dispose());
        mesh.add(new LineSegments(
          new EdgesGeometry(mesh.geometry, 28),
          new LineBasicMaterial({ color: edge, transparent: true, opacity: 0.55 }),
        ));
      });
      if (shown) {
        scene.remove(shown);
        release(shown);
      }
      shown = model;
      scene.add(model);
      if (!keepView) {
        const box = new Box3().setFromObject(model);
        const centre = box.getCenter(new Vector3());
        // The file is in metres: nothing here assumes a size.
        const radius = Math.max(box.getSize(new Vector3()).length() / 2, 1e-6);
        const distance = (radius / Math.sin(MathUtils.degToRad(camera.fov / 2))) * 1.15;
        camera.position.copy(centre).add(new Vector3(1, 0.72, 1.05).normalize().multiplyScalar(distance));
        camera.near = distance / 200;
        camera.far = distance * 20;
        camera.updateProjectionMatrix();
        controls.target.copy(centre);
        controls.update();
      }
      draw();
    },
    dispose() {
      cancelAnimationFrame(frame);
      observer.disconnect();
      controls.dispose();
      if (shown) release(shown);
      renderer.dispose();
      canvas.remove();
    },
  };
}

function parse(bytes: ArrayBuffer): Promise<Object3D> {
  return new Promise((resolve, reject) => new GLTFLoader().parse(bytes, '', (gltf) => resolve(gltf.scene), reject));
}

export interface ViewerProps {
  /** The GLB file to show. */
  fileId: string;
  /** What the camera belongs to: while it stays the same (a part's next version), the view is kept. */
  viewKey: string;
  label: string;
  hint: string;
  loadingText: string;
  /** Shown in place of the model when it cannot be drawn (no WebGL, an unreadable file). */
  fallback: React.ReactNode;
}

export default function Viewer({ fileId, viewKey, label, hint, loadingText, fallback }: ViewerProps) {
  const host = useRef<HTMLDivElement>(null);
  const stage = useRef<Stage | null>(null);
  const fitted = useRef<string | null>(null);
  const [state, setState] = useState<'loading' | 'ready' | 'failed'>('loading');

  useEffect(() => {
    if (!host.current) return;
    try {
      stage.current = createStage(host.current);
    } catch {
      setState('failed');
      return;
    }
    return () => {
      stage.current?.dispose();
      stage.current = null;
      fitted.current = null;
    };
  }, []);

  useEffect(() => {
    if (!stage.current) return;
    const abort = new AbortController();
    setState((s) => (s === 'ready' ? s : 'loading'));
    requestBlob(designFilePath(fileId), { signal: abort.signal })
      .then((blob) => blob.arrayBuffer())
      .then(parse)
      .then((model) => {
        if (abort.signal.aborted || !stage.current) return;
        stage.current.show(model, fitted.current === viewKey);
        fitted.current = viewKey;
        setState('ready');
      })
      .catch(() => {
        if (!abort.signal.aborted) setState('failed');
      });
    return () => abort.abort();
  }, [fileId, viewKey]);

  return (
    <div className="relative h-full w-full text-foreground">
      <div ref={host} role="img" aria-label={label} className={state === 'failed' ? 'hidden' : 'h-full w-full'} />
      {state === 'loading' && (
        <p role="status" className="absolute inset-0 flex items-center justify-center text-sm text-muted-foreground">{loadingText}</p>
      )}
      {state === 'ready' && (
        <p className="pointer-events-none absolute bottom-2 start-3 text-xs text-muted-foreground">{hint}</p>
      )}
      {state === 'failed' && fallback}
    </div>
  );
}
