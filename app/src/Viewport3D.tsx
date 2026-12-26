// The 3D Studio's live view (three.js): two views of the scene built by Lara's 3D engine, side by side. On the left
// a free view to look around (drag to turn, right-drag to pan, wheel to zoom), showing the scene camera, its path
// and its keys; on the right the shot through the scene camera. Below, a timeline to play and scrub, with every key
// marked; beside it, where the camera is at that moment. Lara's engine stays the modeller and the final renderer:
// this view only shows what it built, so scrubbing and looking around are instant.
import React, { useEffect, useMemo, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { Icon } from "./icons";

THREE.Object3D.DEFAULT_UP.set(0, 0, 1);

type Key = { t: number; ease: string; [k: string]: any };
type LiveObject = {
  name: string; group?: string | null; mesh: number | null; local: { t: number[]; r: number[]; s: number } | null;
  moved: number[]; rotated: number[]; scaled: number[] | null; visible: boolean; keys: Key[];
  figure?: { pieces: { kind: "capsule" | "egg"; r?: number; radii?: number[]; material: number | null }[]; times: number[]; frames: string };
};
export type Live = {
  duration: number; fps: number; unit: string;
  materials: { name: string; color: number[]; roughness: number; metallic: number; emissive: number[]; alpha: number; transmission: number }[];
  meshes: { pos: string; nrm: string; col: string | null; groups: { material: number; idx: string }[] }[];
  objects: LiveObject[];
  camera: { times: number; samples: string; keys: Key[] };
  key_times: number[];
  lights: { kind: "sun" | "point"; dir?: number[]; pos?: number[]; color: number[]; intensity: number }[];
  ambient: number[];
  backdrop: "transparent" | { top: number[]; bottom: number[] };
  floor: null | { z: number; color?: number[]; shadow?: boolean };
  bounds: { center: number[]; radius: number };
  seconds_to_build?: number;
};

const bytes = (b64: string) => { const s = atob(b64); const u = new Uint8Array(s.length); for (let i = 0; i < s.length; i++) u[i] = s.charCodeAt(i); return u.buffer; };
const f32 = (b64: string) => new Float32Array(bytes(b64));
const u32 = (b64: string) => new Uint32Array(bytes(b64));
const lin = (c: number[]) => new THREE.Color().setRGB(c[0], c[1], c[2], THREE.LinearSRGBColorSpace);

// The same easing and key reading as the engine (scene.rs), so the view moves exactly as the render will.
const ease = (e: string, t: number) => {
  t = Math.min(1, Math.max(0, t));
  if (e === "linear") return t;
  if (e === "in") return t * t * t;
  if (e === "out") return 1 - (1 - t) ** 3;
  return t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2;
};
function atTime(keys: Key[], field: string, t: number): any {
  const ks = keys.filter((k) => field in k);
  if (!ks.length) return undefined;
  if (t <= ks[0].t || ks.length === 1) return ks[0][field];
  for (let i = 0; i + 1 < ks.length; i++) {
    const a = ks[i], b = ks[i + 1];
    if (t <= b.t) {
      const u = ease(b.ease, (t - a.t) / Math.max(1e-9, b.t - a.t));
      const va = a[field], vb = b[field];
      if (typeof va === "number" && typeof vb === "number") return va + (vb - va) * u;
      if (Array.isArray(va) && Array.isArray(vb) && va.length === vb.length) return va.map((x: number, j: number) => x + (vb[j] - x) * u);
      return u < 0.5 ? va : vb;
    }
  }
  return ks[ks.length - 1][field];
}
const vec3 = (v: any, d: number[]) => (typeof v === "number" ? [v, v, v] : Array.isArray(v) ? v : d);

function placement(o: LiveObject, t: number, m: THREE.Matrix4) {
  const mv = vec3(atTime(o.keys, "move", t), o.moved);
  const rot = vec3(atTime(o.keys, "rotate", t), o.rotated);
  const sc = vec3(atTime(o.keys, "scale", t), o.scaled ?? [1, 1, 1]);
  const d = Math.PI / 180;
  m.compose(new THREE.Vector3(mv[0], mv[1], mv[2]), new THREE.Quaternion().setFromEuler(new THREE.Euler(rot[0] * d, rot[1] * d, rot[2] * d, "ZYX")), new THREE.Vector3(sc[0], sc[1], sc[2]));
  const vis = atTime(o.keys, "visible", t);
  return typeof vis === "boolean" ? vis : o.visible;
}

type Built = {
  scene: THREE.Scene; shot: THREE.PerspectiveCamera; helper: THREE.CameraHelper; target: THREE.Mesh;
  parts: { o: LiveObject; node: THREE.Group; pieces?: { mesh: THREE.Mesh; kind: string; len: number }[]; frames?: Float32Array; times?: number[] }[];
  cam: Float32Array; pickable: THREE.Object3D[];
};

function buildScene(live: Live): Built {
  const scene = new THREE.Scene();
  const mats = live.materials.map((m) => {
    const opts: THREE.MeshPhysicalMaterialParameters = { color: lin(m.color), roughness: m.roughness, metalness: m.metallic, emissive: lin(m.emissive), transparent: m.alpha < 1 || m.transmission > 0.3, opacity: m.transmission > 0.3 ? Math.min(m.alpha, 0.45) : m.alpha, side: THREE.DoubleSide };
    return new THREE.MeshPhysicalMaterial(opts);
  });
  const geoms = live.meshes.map((g) => {
    const geo = new THREE.BufferGeometry();
    geo.setAttribute("position", new THREE.BufferAttribute(f32(g.pos), 3));
    geo.setAttribute("normal", new THREE.BufferAttribute(f32(g.nrm), 3));
    if (g.col) geo.setAttribute("color", new THREE.BufferAttribute(f32(g.col), 3));
    const all: number[] = [];
    g.groups.forEach((gr, i) => { const idx = u32(gr.idx); geo.addGroup(all.length, idx.length, i); for (const x of idx) all.push(x); });
    geo.setIndex(all);
    return { geo, mats: g.groups.map((gr) => (g.col ? Object.assign(mats[gr.material].clone(), { vertexColors: true, color: new THREE.Color(1, 1, 1) }) : mats[gr.material] ?? mats[0])) };
  });
  const parts: Built["parts"] = [];
  const pickable: THREE.Object3D[] = [];
  for (const o of live.objects) {
    const node = new THREE.Group();
    node.name = o.name;
    node.matrixAutoUpdate = false;
    scene.add(node);
    if (o.mesh != null && geoms[o.mesh]) {
      const mesh = new THREE.Mesh(geoms[o.mesh].geo, geoms[o.mesh].mats);
      if (o.local) {
        const r = o.local.r, s = o.local.s;
        mesh.matrixAutoUpdate = false;
        mesh.matrix.set(r[0] * s, r[1] * s, r[2] * s, o.local.t[0], r[3] * s, r[4] * s, r[5] * s, o.local.t[1], r[6] * s, r[7] * s, r[8] * s, o.local.t[2], 0, 0, 0, 1);
      }
      mesh.castShadow = mesh.receiveShadow = true;
      mesh.userData.part = o.name;
      node.add(mesh);
      pickable.push(mesh);
      parts.push({ o, node });
    } else if (o.figure) {
      const frames = f32(o.figure.frames);
      const pieces = o.figure.pieces.map((p, i) => {
        const mat = mats[p.material ?? 0] ?? mats[0];
        let geo: THREE.BufferGeometry, len = 0;
        if (p.kind === "capsule") {
          const f = frames.subarray(i * 12, i * 12 + 6);
          len = Math.hypot(f[3] - f[0], f[4] - f[1], f[5] - f[2]);
          geo = new THREE.CapsuleGeometry(p.r!, Math.max(1e-4, len), 4, 12);
        } else {
          geo = new THREE.SphereGeometry(1, 20, 14);
        }
        const mesh = new THREE.Mesh(geo, mat);
        mesh.matrixAutoUpdate = false;
        mesh.castShadow = mesh.receiveShadow = true;
        mesh.userData.part = o.name;
        mesh.userData.radii = p.radii;
        node.add(mesh);
        pickable.push(mesh);
        return { mesh, kind: p.kind, len };
      });
      parts.push({ o, node, pieces, frames, times: o.figure.times });
    }
  }
  // Lights.
  const c = live.bounds.center, rad = Math.max(1, live.bounds.radius);
  scene.add(new THREE.AmbientLight(lin(live.ambient), 1.2));
  scene.add(new THREE.HemisphereLight(0xffffff, 0x404040, 0.35));
  let shadows = 0;
  for (const l of live.lights) {
    if (l.kind === "sun" && l.dir) {
      const d = new THREE.DirectionalLight(lin(l.color), l.intensity * 1.1);
      d.position.set(c[0] + l.dir[0] * rad * 4, c[1] + l.dir[1] * rad * 4, c[2] + l.dir[2] * rad * 4);
      d.target.position.set(c[0], c[1], c[2]);
      scene.add(d, d.target);
      if (shadows++ === 0) {
        d.castShadow = true;
        d.shadow.mapSize.set(2048, 2048);
        const sc = d.shadow.camera as THREE.OrthographicCamera;
        sc.left = sc.bottom = -rad * 1.5; sc.right = sc.top = rad * 1.5; sc.near = 0.1; sc.far = rad * 10;
        d.shadow.bias = -0.0005;
      }
    } else if (l.kind === "point" && l.pos) {
      const p = new THREE.PointLight(lin(l.color), l.intensity * 4, 0, 2);
      p.position.set(l.pos[0], l.pos[1], l.pos[2]);
      scene.add(p);
    }
  }
  // Floor and backdrop.
  if (live.floor && !live.floor.shadow) {
    const f = new THREE.Mesh(new THREE.PlaneGeometry(rad * 40, rad * 40), new THREE.MeshStandardMaterial({ color: lin(live.floor.color ?? [0.8, 0.8, 0.8]), roughness: 0.8 }));
    f.position.set(c[0], c[1], live.floor.z - 0.0005);
    f.receiveShadow = true;
    scene.add(f);
  } else if (live.floor?.shadow) {
    const f = new THREE.Mesh(new THREE.PlaneGeometry(rad * 40, rad * 40), new THREE.ShadowMaterial({ opacity: 0.25 }));
    f.position.set(c[0], c[1], live.floor.z);
    f.receiveShadow = true;
    scene.add(f);
  }
  if (live.backdrop !== "transparent") {
    const cv = document.createElement("canvas");
    cv.width = 2; cv.height = 256;
    const g = cv.getContext("2d")!;
    const grad = g.createLinearGradient(0, 0, 0, 256);
    grad.addColorStop(0, "#" + lin(live.backdrop.top).getHexString());
    grad.addColorStop(1, "#" + lin(live.backdrop.bottom).getHexString());
    g.fillStyle = grad; g.fillRect(0, 0, 2, 256);
    const tex = new THREE.CanvasTexture(cv);
    tex.colorSpace = THREE.SRGBColorSpace;
    scene.background = tex;
  } else {
    scene.background = new THREE.Color(0x30333a);
  }
  // The scene camera, its frustum, path, keys and aim (seen only in the free view: layer 1).
  const shot = new THREE.PerspectiveCamera(35, 16 / 9, 0.01, rad * 200);
  scene.add(shot);
  const helper = new THREE.CameraHelper(shot);
  helper.layers.set(1);
  scene.add(helper);
  const cam = f32(live.camera.samples);
  const path: number[] = [];
  for (let i = 0; i < live.camera.times; i++) path.push(cam[i * 11], cam[i * 11 + 1], cam[i * 11 + 2]);
  const pathGeo = new THREE.BufferGeometry();
  pathGeo.setAttribute("position", new THREE.Float32BufferAttribute(path, 3));
  const line = new THREE.Line(pathGeo, new THREE.LineBasicMaterial({ color: 0xffb020 }));
  line.layers.set(1);
  scene.add(line);
  for (const k of live.camera.keys) {
    const i = Math.min(live.camera.times - 1, Math.round(k.t * live.fps));
    const dot = new THREE.Mesh(new THREE.SphereGeometry(rad * 0.012, 10, 8), new THREE.MeshBasicMaterial({ color: 0xffd060 }));
    dot.position.set(cam[i * 11], cam[i * 11 + 1], cam[i * 11 + 2]);
    dot.layers.set(1);
    scene.add(dot);
  }
  const target = new THREE.Mesh(new THREE.SphereGeometry(rad * 0.01, 10, 8), new THREE.MeshBasicMaterial({ color: 0x40c0ff }));
  target.layers.set(1);
  scene.add(target);
  const grid = new THREE.GridHelper(rad * 8, 40, 0x666a75, 0x3d4048);
  grid.rotation.x = Math.PI / 2;
  grid.position.set(c[0], c[1], (live.floor?.z ?? 0) + 0.001);
  grid.layers.set(1);
  scene.add(grid);
  return { scene, shot, helper, target, parts, cam, pickable };
}

function cameraAt(b: Built, live: Live, t: number) {
  const n = live.camera.times;
  const x = Math.min(n - 1, Math.max(0, t * live.fps));
  const i = Math.floor(x), j = Math.min(n - 1, i + 1), u = x - i;
  const at = (k: number) => b.cam[i * 11 + k] + (b.cam[j * 11 + k] - b.cam[i * 11 + k]) * u;
  return { eye: [at(0), at(1), at(2)], target: [at(3), at(4), at(5)], up: [at(6), at(7), at(8)], fov: at(9), fisheye: at(10) };
}

function pose(b: Built, live: Live, t: number) {
  const m = new THREE.Matrix4();
  for (const p of b.parts) {
    p.node.visible = placement(p.o, t, m);
    p.node.matrix.copy(m);
    p.node.matrixWorldNeedsUpdate = true;
    if (p.pieces && p.frames && p.times) {
      const n = p.times.length;
      const x = n === 1 ? 0 : Math.min(n - 1, Math.max(0, t * live.fps));
      const i = Math.floor(x), j = Math.min(n - 1, i + 1), u = x - i;
      const per = p.pieces.length * 12;
      const at = (k: number) => p.frames![i * per + k] + (p.frames![j * per + k] - p.frames![i * per + k]) * u;
      p.pieces.forEach((pc, q) => {
        const o = q * 12;
        if (pc.kind === "capsule") {
          const a = new THREE.Vector3(at(o), at(o + 1), at(o + 2)), z = new THREE.Vector3(at(o + 3), at(o + 4), at(o + 5));
          const dir = z.clone().sub(a);
          const len = dir.length();
          const q4 = new THREE.Quaternion().setFromUnitVectors(new THREE.Vector3(0, 1, 0), len > 1e-9 ? dir.normalize() : new THREE.Vector3(0, 1, 0));
          pc.mesh.matrix.compose(a.clone().add(z).multiplyScalar(0.5), q4, new THREE.Vector3(1, len / Math.max(1e-4, pc.len), 1));
        } else {
          const r = pc.mesh.userData.radii as number[];
          const rm = new THREE.Matrix4().set(at(o + 3), at(o + 4), at(o + 5), 0, at(o + 6), at(o + 7), at(o + 8), 0, at(o + 9), at(o + 10), at(o + 11), 0, 0, 0, 0, 1);
          pc.mesh.matrix.copy(new THREE.Matrix4().makeTranslation(at(o), at(o + 1), at(o + 2)).multiply(rm).multiply(new THREE.Matrix4().makeScale(r[0], r[1], r[2])));
        }
        pc.mesh.matrixWorldNeedsUpdate = true;
      });
    }
  }
}

const fmt = (t: number, fps = 24) => `${String(Math.floor(t / 60)).padStart(2, "0")}:${(t % 60).toFixed(2).padStart(5, "0")} · frame ${Math.round(t * fps)}`;
const ASPECTS: [string, number][] = [["16:9", 16 / 9], ["9:16", 9 / 16], ["1:1", 1], ["4:5", 4 / 5], ["21:9", 21 / 9]];

export default function Viewport3D({ live, busy, time, setTime, aspect, setAspect, onKeyCamera, onPick }: {
  live: Live | null; busy: boolean; time: number; setTime: (t: number) => void; aspect: string; setAspect: (a: string) => void;
  onKeyCamera: (pos: number[], target: number[], t: number) => void; onPick: (name: string) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const state = useRef<{ renderer?: THREE.WebGLRenderer; free?: THREE.PerspectiveCamera; controls?: OrbitControls; built?: Built; live?: Live; time: number; playing: boolean; last: number; aspect: number; selected?: THREE.BoxHelper; framed?: boolean }>({ time: 0, playing: false, last: 0, aspect: 16 / 9 });
  const [playing, setPlaying] = useState(false);
  const [selected, setSelected] = useState("");
  const [camInfo, setCamInfo] = useState<{ eye: number[]; target: number[]; fov: number; fisheye: number } | null>(null);
  const aspectValue = useMemo(() => ASPECTS.find((a) => a[0] === aspect)?.[1] ?? 16 / 9, [aspect]);
  state.current.aspect = aspectValue;
  state.current.time = time;

  // The renderer and the free view live as long as the page.
  useEffect(() => {
    const el = host.current!;
    const renderer = new THREE.WebGLRenderer({ antialias: true });
    renderer.setPixelRatio(Math.min(2, window.devicePixelRatio));
    renderer.shadowMap.enabled = true;
    renderer.shadowMap.type = THREE.PCFSoftShadowMap;
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.setScissorTest(true);
    el.appendChild(renderer.domElement);
    const free = new THREE.PerspectiveCamera(45, 1, 0.01, 5000);
    free.layers.enable(1);
    free.position.set(6, -8, 5);
    const controls = new OrbitControls(free, renderer.domElement);
    controls.enableDamping = true;
    state.current.renderer = renderer;
    state.current.free = free;
    state.current.controls = controls;
    let raf = 0;
    const frame = (now: number) => {
      raf = requestAnimationFrame(frame);
      const s = state.current;
      const W = el.clientWidth, H = el.clientHeight;
      if (renderer.domElement.width !== Math.floor(W * renderer.getPixelRatio()) || renderer.domElement.height !== Math.floor(H * renderer.getPixelRatio())) renderer.setSize(W, H, false);
      renderer.domElement.style.width = W + "px";
      renderer.domElement.style.height = H + "px";
      const dt = s.last ? (now - s.last) / 1000 : 0;
      s.last = now;
      if (s.playing && s.live) {
        let t = s.time + dt;
        if (t > s.live.duration) t = 0;
        s.time = t;
        setTime(t);
      }
      controls.update();
      renderer.setScissor(0, 0, W, H); renderer.setViewport(0, 0, W, H);
      renderer.setClearColor(0x1b1d22); renderer.clear();
      const b = s.built, live = s.live;
      if (!b || !live) return;
      pose(b, live, s.time);
      const c = cameraAt(b, live, s.time);
      b.shot.position.set(c.eye[0], c.eye[1], c.eye[2]);
      b.shot.up.set(c.up[0], c.up[1], c.up[2]);
      b.shot.lookAt(c.target[0], c.target[1], c.target[2]);
      // The engine's lens angle is across the picture's height, as three.js's.
      b.shot.fov = c.fov;
      b.shot.aspect = s.aspect;
      b.shot.updateProjectionMatrix();
      b.helper.update();
      b.target.position.set(c.target[0], c.target[1], c.target[2]);
      if (s.selected) s.selected.update();
      const half = Math.floor(W / 2);
      // Left: the free view.
      free.aspect = half / H; free.updateProjectionMatrix();
      renderer.setScissor(0, 0, half - 1, H); renderer.setViewport(0, 0, half - 1, H);
      renderer.render(b.scene, free);
      // Right: the shot, letterboxed to the picture's shape.
      let vw = W - half, vh = H;
      if (vw / vh > s.aspect) vw = Math.floor(vh * s.aspect); else vh = Math.floor(vw / s.aspect);
      const vx = half + Math.floor((W - half - vw) / 2), vy = Math.floor((H - vh) / 2);
      renderer.setScissor(half, 0, W - half, H); renderer.setViewport(half, 0, W - half, H);
      renderer.setClearColor(0x0c0d10); renderer.clear();
      renderer.setScissor(vx, vy, vw, vh); renderer.setViewport(vx, vy, vw, vh);
      b.helper.visible = false;
      renderer.render(b.scene, b.shot);
      b.helper.visible = true;
    };
    raf = requestAnimationFrame(frame);
    // Click (without dragging) in the free view picks a part.
    let down: { x: number; y: number } | null = null;
    const onDown = (e: PointerEvent) => { down = { x: e.clientX, y: e.clientY }; };
    const onUp = (e: PointerEvent) => {
      const s = state.current;
      if (!down || Math.hypot(e.clientX - down.x, e.clientY - down.y) > 4 || !s.built) return;
      const r = renderer.domElement.getBoundingClientRect();
      const half = r.width / 2;
      if (e.clientX - r.left > half) return;
      const ndc = new THREE.Vector2(((e.clientX - r.left) / half) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1);
      const ray = new THREE.Raycaster();
      ray.layers.set(0);
      ray.setFromCamera(ndc, free);
      const hit = ray.intersectObjects(s.built.pickable.filter((o) => { let p: THREE.Object3D | null = o; while (p) { if (!p.visible) return false; p = p.parent; } return true; }), false)[0];
      if (s.selected) { s.built.scene.remove(s.selected); s.selected.dispose(); s.selected = undefined; }
      if (hit) {
        const name = hit.object.userData.part as string;
        const node = s.built.parts.find((p) => p.o.name === name)?.node;
        if (node) { const bh = new THREE.BoxHelper(node, 0x4fc3ff); bh.layers.set(1); s.built.scene.add(bh); s.selected = bh; }
        setSelected(name);
        onPick(name);
      } else setSelected("");
    };
    renderer.domElement.addEventListener("pointerdown", onDown);
    renderer.domElement.addEventListener("pointerup", onUp);
    return () => {
      cancelAnimationFrame(raf);
      renderer.domElement.removeEventListener("pointerdown", onDown);
      renderer.domElement.removeEventListener("pointerup", onUp);
      controls.dispose();
      renderer.dispose();
      el.removeChild(renderer.domElement);
    };
  }, []);

  // A new build replaces the scene (the free view stays where it was, once it has framed the first one).
  useEffect(() => {
    const s = state.current;
    if (!live) return;
    s.built?.scene.traverse((o) => { const m = o as THREE.Mesh; if (m.geometry) m.geometry.dispose(); });
    s.built = buildScene(live);
    s.live = live;
    s.selected = undefined;
    setSelected("");
    if (!s.framed && s.free && s.controls) {
      const c = live.bounds.center, r = Math.max(0.5, live.bounds.radius);
      s.free.position.set(c[0] + r * 1.6, c[1] - r * 2.2, c[2] + r * 1.4);
      s.controls.target.set(c[0], c[1], c[2]);
      s.framed = true;
    }
    if (time > live.duration) setTime(0);
  }, [live]);

  useEffect(() => { state.current.playing = playing; }, [playing]);
  useEffect(() => {
    const s = state.current;
    if (!s.built || !s.live) return setCamInfo(null);
    setCamInfo(cameraAt(s.built, s.live, time));
  }, [time, live]);

  const lookThroughShot = () => {
    const s = state.current;
    if (!s.built || !s.live || !s.free || !s.controls) return;
    const c = cameraAt(s.built, s.live, s.time);
    s.free.position.set(c.eye[0], c.eye[1], c.eye[2]);
    s.controls.target.set(c.target[0], c.target[1], c.target[2]);
  };
  const keyHere = () => {
    const s = state.current;
    if (!s.free || !s.controls) return;
    const r = (n: number) => Math.round(n * 1000) / 1000;
    onKeyCamera([r(s.free.position.x), r(s.free.position.y), r(s.free.position.z)], [r(s.controls.target.x), r(s.controls.target.y), r(s.controls.target.z)], Math.round(s.time * 100) / 100);
  };

  const dur = live?.duration ?? 5;
  const fps = 24;
  const step = (d: number) => { setPlaying(false); setTime(Math.min(dur, Math.max(0, Math.round((time + d / fps) * fps) / fps))); };
  const nextKey = (dir: 1 | -1) => {
    const ks = live?.key_times ?? [];
    const k = dir > 0 ? ks.find((x) => x > time + 1e-3) : [...ks].reverse().find((x) => x < time - 1e-3);
    if (k != null) { setPlaying(false); setTime(k); }
  };
  const n3 = (v?: number[]) => (v ? v.map((x) => x.toFixed(2)).join(", ") : "–");

  return (
    <div className="vp3" tabIndex={0} onKeyDown={(e) => {
      if ((e.target as HTMLElement).tagName === "INPUT" || (e.target as HTMLElement).tagName === "SELECT") return;
      if (e.key === " ") { e.preventDefault(); setPlaying(!playing); }
      else if (e.key === "ArrowRight") step(1);
      else if (e.key === "ArrowLeft") step(-1);
      else if (e.key === "ArrowUp") nextKey(1);
      else if (e.key === "ArrowDown") nextKey(-1);
    }}>
      <div className="vp3-bar">
        <span className="vp3-label">Free view </span>
        <span className="spacer" />
        <span className="vp3-label">Camera view</span>
        <select value={aspect} onChange={(e) => setAspect(e.target.value)} title="The shape of the picture">{ASPECTS.map(([a]) => <option key={a}>{a}</option>)}</select>
        {camInfo && camInfo.fisheye > 0 && <span className="dim small" title="Shown in renders only">fish-eye {Math.round(camInfo.fisheye * 100)}%</span>}
      </div>
      <div className="vp3-views" ref={host}>
        {(busy || !live) && <div className="vp3-wait">{busy ? "Building the scene…" : "Build to see it"}</div>}
      </div>
      <div className="vp3-time">
        <button className="mini" title="Previous key (↓)" onClick={() => nextKey(-1)}>⏮</button>
        <button className="mini" title="Back a frame (←)" onClick={() => step(-1)}>◂</button>
        <button className="mini play" title="Play or pause (Space)" onClick={() => setPlaying(!playing)}><Icon name={playing ? "pause" : "play"} size={13} /></button>
        <button className="mini" title="Forward a frame (→)" onClick={() => step(1)}>▸</button>
        <button className="mini" title="Next key (↑)" onClick={() => nextKey(1)}>⏭</button>
        <div className="vp3-track">
          <input type="range" min={0} max={dur} step={1 / fps} value={Math.min(time, dur)} onChange={(e) => { setPlaying(false); setTime(Number(e.target.value)); }} />
          <div className="vp3-keys">{(live?.key_times ?? []).map((k, i) => <span key={i} className="vp3-key" style={{ left: `${(k / dur) * 100}%` }} title={`key at ${k.toFixed(2)} s`} onClick={() => { setPlaying(false); setTime(k); }} />)}</div>
        </div>
        <span className="vp3-clock">{fmt(time, fps)} / {dur.toFixed(2)} s</span>
      </div>
      <div className="vp3-info">
        <div><b>Camera</b> at {time.toFixed(2)} s</div>
        <div className="dim small">position {n3(camInfo?.eye)} · aims at {n3(camInfo?.target)} · lens {camInfo ? camInfo.fov.toFixed(0) : "–"}°</div>
        <span className="spacer" />
        {selected && <span className="small">Selected: <b>{selected}</b></span>}
        <button className="btn" onClick={lookThroughShot} title="Match free view to camera">Free view to camera</button>
        <button className="btn accent" onClick={keyHere} title="Insert a camera keyframe from the free view">Key camera</button>
      </div>
    </div>
  );
}
