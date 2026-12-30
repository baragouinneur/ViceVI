import React, { useEffect, useRef, useState } from "react";
import { Box, Grid3x3, Link2, RotateCcw } from "lucide-react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { useI18n } from "../../i18n";
import type { ModelSummary } from "../../types/vicevi";
import { base64ToBytes } from "../../utils/format";

interface ModelDiffViewerProps {
  originalSummary: ModelSummary;
  originalGlbBase64: string;
  stagedSummary: ModelSummary;
  stagedGlbBase64: string;
}

interface ViewportHandle {
  camera: THREE.PerspectiveCamera;
  controls: OrbitControls;
  scene: THREE.Scene;
  renderer: THREE.WebGLRenderer;
  root: THREE.Object3D | null;
  boxHelper: THREE.BoxHelper | null;
  initialPos: THREE.Vector3;
  initialTarget: THREE.Vector3;
  dispose: () => void;
}

function formatDelta(diff: number): string {
  if (diff > 0) return `+${diff}`;
  return String(diff);
}

function deltaPillClass(diff: number): string {
  if (diff > 0) return "pill pill-green pill-mono";
  if (diff < 0) return "pill pill-red pill-mono";
  return "pill pill-neutral pill-mono";
}

function disposeObjectTree(root: THREE.Object3D) {
  root.traverse((obj) => {
    if (obj instanceof THREE.Mesh) {
      obj.geometry?.dispose();
      const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
      for (const mat of mats) {
        if (!mat) continue;
        for (const val of Object.values(mat)) {
          if (val instanceof THREE.Texture) val.dispose();
        }
        mat.dispose();
      }
    }
  });
}

function mountDiffViewport(
  host: HTMLDivElement,
  glbBase64: string,
  wireframe: boolean,
  showBox: boolean,
  onCameraChange: (pos: THREE.Vector3, target: THREE.Vector3) => void
): ViewportHandle {
  const width = Math.max(240, host.clientWidth || 440);
  const height = Math.max(220, host.clientHeight || 320);

  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: false });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.setSize(width, height);
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.08;
  host.innerHTML = "";
  host.appendChild(renderer.domElement);

  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0x111115);

  const pmrem = new THREE.PMREMGenerator(renderer);
  const envTex = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
  scene.environment = envTex;

  const hemi = new THREE.HemisphereLight(0xf5f5f7, 0x222228, 1.35);
  const key = new THREE.DirectionalLight(0xffffff, 2.1);
  key.position.set(5, 8, 6);
  const rim = new THREE.DirectionalLight(0xd8e32f, 0.95);
  rim.position.set(-5, 4, -6);
  scene.add(hemi, key, rim);

  const grid = new THREE.GridHelper(8, 16, 0x2e2e36, 0x1d1d22);
  scene.add(grid);

  const camera = new THREE.PerspectiveCamera(42, width / height, 0.05, 500);
  camera.position.set(4.5, 2.5, 5.2);

  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = 0.08;
  controls.target.set(0, 0.7, 0);
  controls.update();

  const handle: ViewportHandle = {
    camera,
    controls,
    scene,
    renderer,
    root: null,
    boxHelper: null,
    initialPos: camera.position.clone(),
    initialTarget: controls.target.clone(),
    dispose: () => {},
  };

  let cancelled = false;
  const loader = new GLTFLoader();
  try {
    const bytes = base64ToBytes(glbBase64);
    const copy = new Uint8Array(bytes.byteLength);
    copy.set(bytes);
    loader.parse(
      copy.buffer,
      "",
      (gltf) => {
        if (cancelled) {
          disposeObjectTree(gltf.scene);
          return;
        }
        const root = gltf.scene;
        root.traverse((obj) => {
          if (obj instanceof THREE.Mesh) {
            const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
            for (const mat of mats) {
              if ("wireframe" in mat) {
                (mat as THREE.MeshStandardMaterial).wireframe = wireframe;
              }
            }
          }
        });
        scene.add(root);
        handle.root = root;

        const box = new THREE.Box3().setFromObject(root);
        if (!box.isEmpty()) {
          const center = box.getCenter(new THREE.Vector3());
          const size = box.getSize(new THREE.Vector3());
          const maxDim = Math.max(size.x, size.y, size.z, 0.5);
          const dist = maxDim * 1.95;
          camera.position.set(center.x + dist * 0.72, center.y + dist * 0.42, center.z + dist * 0.78);
          controls.target.copy(center);
          controls.update();
          handle.initialPos.copy(camera.position);
          handle.initialTarget.copy(center);
          const helper = new THREE.BoxHelper(root, 0xd8e32f);
          helper.visible = showBox;
          scene.add(helper);
          handle.boxHelper = helper;
        }
      },
      () => {}
    );
  } catch {
    // Keep empty viewport gracefully if GLB parse fails
  }

  const onCtrlChange = () => {
    onCameraChange(camera.position, controls.target);
  };
  controls.addEventListener("change", onCtrlChange);

  const resizeObserver = new ResizeObserver(() => {
    const w = Math.max(120, host.clientWidth);
    const h = Math.max(120, host.clientHeight);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    renderer.setSize(w, h);
  });
  resizeObserver.observe(host);

  let raf = 0;
  const animate = () => {
    if (cancelled) return;
    raf = requestAnimationFrame(animate);
    controls.update();
    renderer.render(scene, camera);
  };
  raf = requestAnimationFrame(animate);

  handle.dispose = () => {
    cancelled = true;
    cancelAnimationFrame(raf);
    resizeObserver.disconnect();
    controls.removeEventListener("change", onCtrlChange);
    controls.dispose();
    if (handle.root) disposeObjectTree(handle.root);
    if (handle.boxHelper) handle.boxHelper.geometry.dispose();
    envTex.dispose();
    pmrem.dispose();
    renderer.dispose();
    renderer.domElement.remove();
  };

  return handle;
}

export const ModelDiffViewer: React.FC<ModelDiffViewerProps> = ({
  originalSummary,
  originalGlbBase64,
  stagedSummary,
  stagedGlbBase64,
}) => {
  const { t } = useI18n();
  const leftHostRef = useRef<HTMLDivElement>(null);
  const rightHostRef = useRef<HTMLDivElement>(null);
  const leftHandleRef = useRef<ViewportHandle | null>(null);
  const rightHandleRef = useRef<ViewportHandle | null>(null);
  const syncingRef = useRef(false);

  const [syncCamera, setSyncCamera] = useState(true);
  const [wireframe, setWireframe] = useState(false);
  const [showBox, setShowBox] = useState(false);
  const [webglError, setWebglError] = useState<string | null>(null);

  const syncRef = useRef(syncCamera);
  syncRef.current = syncCamera;

  const dTris = stagedSummary.triangle_count - originalSummary.triangle_count;
  const dVerts = stagedSummary.vertex_count - originalSummary.vertex_count;
  const dBones = (stagedSummary.bone_count ?? 0) - (originalSummary.bone_count ?? 0);
  const dMats = (stagedSummary.material_count ?? 0) - (originalSummary.material_count ?? 0);
  const dLods = (stagedSummary.lod_count ?? 0) - (originalSummary.lod_count ?? 0);

  useEffect(() => {
    const leftHost = leftHostRef.current;
    const rightHost = rightHostRef.current;
    if (!leftHost || !rightHost) return;

    try {
      const left = mountDiffViewport(leftHost, originalGlbBase64, false, false, (pos, target) => {
        if (!syncRef.current || syncingRef.current || !rightHandleRef.current) return;
        syncingRef.current = true;
        rightHandleRef.current.camera.position.copy(pos);
        rightHandleRef.current.controls.target.copy(target);
        rightHandleRef.current.controls.update();
        syncingRef.current = false;
      });
      const right = mountDiffViewport(rightHost, stagedGlbBase64, false, false, (pos, target) => {
        if (!syncRef.current || syncingRef.current || !leftHandleRef.current) return;
        syncingRef.current = true;
        leftHandleRef.current.camera.position.copy(pos);
        leftHandleRef.current.controls.target.copy(target);
        leftHandleRef.current.controls.update();
        syncingRef.current = false;
      });
      leftHandleRef.current = left;
      rightHandleRef.current = right;
      setWebglError(null);
      return () => {
        left.dispose();
        right.dispose();
        leftHandleRef.current = null;
        rightHandleRef.current = null;
      };
    } catch (err) {
      setWebglError(err instanceof Error ? err.message : String(err));
      return undefined;
    }
  }, [originalGlbBase64, stagedGlbBase64]);

  useEffect(() => {
    for (const h of [leftHandleRef.current, rightHandleRef.current]) {
      if (!h?.root) continue;
      h.root.traverse((obj) => {
        if (obj instanceof THREE.Mesh) {
          const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
          for (const mat of mats) {
            if ("wireframe" in mat) {
              (mat as THREE.MeshStandardMaterial).wireframe = wireframe;
            }
          }
        }
      });
    }
  }, [wireframe]);

  useEffect(() => {
    for (const h of [leftHandleRef.current, rightHandleRef.current]) {
      if (h?.boxHelper) h.boxHelper.visible = showBox;
    }
  }, [showBox]);

  const handleReset = () => {
    syncingRef.current = true;
    for (const h of [leftHandleRef.current, rightHandleRef.current]) {
      if (!h) continue;
      h.camera.position.copy(h.initialPos);
      h.controls.target.copy(h.initialTarget);
      h.controls.update();
    }
    syncingRef.current = false;
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      <div className="model-diff-deltas">
        <span className={deltaPillClass(dTris)}>
          Δ tris {formatDelta(dTris)} ({originalSummary.triangle_count} → {stagedSummary.triangle_count})
        </span>
        <span className={deltaPillClass(dVerts)}>
          Δ verts {formatDelta(dVerts)} ({originalSummary.vertex_count} → {stagedSummary.vertex_count})
        </span>
        <span className={deltaPillClass(dBones)}>
          Δ bones {formatDelta(dBones)} ({originalSummary.bone_count ?? 0} → {stagedSummary.bone_count ?? 0})
        </span>
        <span className={deltaPillClass(dMats)}>
          Δ mats {formatDelta(dMats)} ({originalSummary.material_count ?? 0} → {stagedSummary.material_count ?? 0})
        </span>
        <span className={deltaPillClass(dLods)}>
          Δ LODs {formatDelta(dLods)} ({originalSummary.lod_count ?? 0} → {stagedSummary.lod_count ?? 0})
        </span>
      </div>

      <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
        <button
          type="button"
          className={`btn btn-sm ${syncCamera ? "btn-primary" : "btn-secondary"}`}
          onClick={() => setSyncCamera((v) => !v)}
        >
          <Link2 size={12} />
          <span>{t("diff.syncCamera")}</span>
        </button>
        <button
          type="button"
          className={`btn btn-sm ${wireframe ? "btn-primary" : "btn-secondary"}`}
          onClick={() => setWireframe((v) => !v)}
        >
          <Grid3x3 size={12} />
          <span>{t("diff.wireframe")}</span>
        </button>
        <button
          type="button"
          className={`btn btn-sm ${showBox ? "btn-primary" : "btn-secondary"}`}
          onClick={() => setShowBox((v) => !v)}
        >
          <Box size={12} />
          <span>{t("diff.aabb")}</span>
        </button>
        <button type="button" className="btn btn-sm btn-secondary" onClick={handleReset}>
          <RotateCcw size={12} />
          <span>{t("diff.resetView")}</span>
        </button>
      </div>

      {webglError && (
        <div className="alert-banner alert-amber" style={{ fontSize: 12 }}>
          {t("diff.webglUnavailable")}
        </div>
      )}

      <div className="model-diff-grid">
        <div className="preview-frame">
          <div className="preview-footer" style={{ borderTop: "none", borderBottom: "1px solid var(--border)" }}>
            <strong>{t("diff.original")}</strong>
            <span className="mono">{originalSummary.triangle_count} tris · {originalSummary.vertex_count} verts</span>
          </div>
          <div ref={leftHostRef} className="model-diff-viewport" aria-label={t("diff.original")} />
        </div>

        <div className="preview-frame">
          <div className="preview-footer" style={{ borderTop: "none", borderBottom: "1px solid var(--border)" }}>
            <strong style={{ color: "var(--accent)" }}>{t("diff.staged")}</strong>
            <span className="mono">{stagedSummary.triangle_count} tris · {stagedSummary.vertex_count} verts</span>
          </div>
          <div ref={rightHostRef} className="model-diff-viewport" aria-label={t("diff.staged")} />
        </div>
      </div>
    </div>
  );
};
