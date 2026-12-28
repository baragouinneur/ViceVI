import React, { useEffect, useRef, useState } from "react";
import { Box, Download, Maximize2, RotateCcw, Grid3x3 } from "lucide-react";
import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { useI18n } from "../../i18n";
import type { ModelSummary } from "../../types/vicevi";
import { base64ToBytes, triggerDownloadBase64 } from "../../utils/format";

interface ModelInspectorProps {
  filename: string;
  summary: ModelSummary;
  glbBase64: string;
  expanded?: boolean;
  onRequestExpand?: () => void;
}

export const ModelInspector: React.FC<ModelInspectorProps> = ({
  filename,
  summary,
  glbBase64,
  expanded = false,
  onRequestExpand,
}) => {
  const { t } = useI18n();
  const hostRef = useRef<HTMLDivElement>(null);
  const [wireframe, setWireframe] = useState(false);
  const [showBox, setShowBox] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [resetNonce, setResetNonce] = useState(0);

  const modelRootRef = useRef<THREE.Object3D | null>(null);
  const boxHelperRef = useRef<THREE.BoxHelper | null>(null);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    setLoadError(null);

    const width = host.clientWidth || 300;
    const height = host.clientHeight || 210;

    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    } catch (err) {
      setLoadError(`${t("model.webglUnavailable")} ${String(err)}`);
      return;
    }

    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.setSize(width, height, false);
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 1.15;
    host.innerHTML = "";
    host.appendChild(renderer.domElement);

    const scene = new THREE.Scene();

    const camera = new THREE.PerspectiveCamera(42, width / Math.max(height, 1), 0.05, 500);
    camera.position.set(3.2, 2.2, 4.4);

    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    controls.dampingFactor = 0.08;

    const hemi = new THREE.HemisphereLight(0xf5f5f7, 0x262629, 1.3);
    scene.add(hemi);

    const keyLight = new THREE.DirectionalLight(0xffffff, 2.1);
    keyLight.position.set(5, 8, 6);
    scene.add(keyLight);

    const rimLight = new THREE.DirectionalLight(0xd8e32f, 0.9);
    rimLight.position.set(-5, 3, -6);
    scene.add(rimLight);

    const grid = new THREE.GridHelper(8, 16, 0x44444a, 0x28282c);
    scene.add(grid);

    const loader = new GLTFLoader();
    let disposed = false;
    let rafId = 0;

    try {
      const bytes = base64ToBytes(glbBase64);
      const copy = new Uint8Array(bytes.byteLength);
      copy.set(bytes);
      loader.parse(
        copy.buffer,
        "",
        (gltf) => {
          if (disposed) return;
          const root = gltf.scene;
          modelRootRef.current = root;

          const bounds = new THREE.Box3().setFromObject(root);
          const center = bounds.getCenter(new THREE.Vector3());
          const size = bounds.getSize(new THREE.Vector3());
          const maxDim = Math.max(size.x, size.y, size.z, 0.5);

          root.position.sub(center);
          root.position.y += size.y / 2;

          root.traverse((obj) => {
            if (obj instanceof THREE.Mesh) {
              const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
              for (const m of mats) {
                if ("wireframe" in m) {
                  (m as THREE.MeshStandardMaterial).wireframe = wireframe;
                }
              }
            }
          });

          scene.add(root);

          const helper = new THREE.BoxHelper(root, 0xd8e32f);
          helper.visible = showBox;
          boxHelperRef.current = helper;
          scene.add(helper);

          const dist = maxDim * 1.45;
          camera.position.set(dist * 0.85, dist * 0.55, dist * 1.1);
          controls.target.set(0, size.y * 0.42, 0);
          controls.update();
        },
        (err) => {
          if (!disposed) setLoadError(`${t("model.parseError")} ${String(err)}`);
        }
      );
    } catch (err) {
      setLoadError(`${t("model.invalidData")} ${String(err)}`);
    }

    const ro = new ResizeObserver(() => {
      if (!host || disposed) return;
      const w = host.clientWidth || 300;
      const h = host.clientHeight || 210;
      camera.aspect = w / Math.max(h, 1);
      camera.updateProjectionMatrix();
      renderer.setSize(w, h, false);
    });
    ro.observe(host);

    const tick = () => {
      if (disposed) return;
      rafId = requestAnimationFrame(tick);
      controls.update();
      renderer.render(scene, camera);
    };
    tick();

    return () => {
      disposed = true;
      cancelAnimationFrame(rafId);
      ro.disconnect();
      controls.dispose();
      scene.traverse((obj) => {
        if (obj instanceof THREE.Mesh) {
          obj.geometry.dispose();
          const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
          mats.forEach((m) => m.dispose());
        }
      });
      renderer.dispose();
      modelRootRef.current = null;
      boxHelperRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [glbBase64, resetNonce]);

  useEffect(() => {
    const root = modelRootRef.current;
    if (!root) return;
    root.traverse((obj) => {
      if (obj instanceof THREE.Mesh) {
        const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
        for (const m of mats) {
          if ("wireframe" in m) {
            (m as THREE.MeshStandardMaterial).wireframe = wireframe;
          }
        }
      }
    });
  }, [wireframe]);

  useEffect(() => {
    if (boxHelperRef.current) {
      boxHelperRef.current.visible = showBox;
    }
  }, [showBox]);

  const outGlb = filename.replace(/\.[^.]+$/, "") + ".glb";

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      <div className="preview-frame">
        <div ref={hostRef} className={`model-viewport ${expanded ? "expanded" : ""}`}>
          {loadError && (
            <div className="empty-state" style={{ height: "100%", fontSize: 11.5, color: "var(--amber)" }}>
              {loadError}
            </div>
          )}
        </div>
        <div className="preview-footer">
          <span className="tabular">
            {summary.triangle_count.toLocaleString()} {t("model.tris")} · {summary.vertex_count.toLocaleString()} {t("model.verts")}
          </span>
          <span style={{ color: "var(--accent)" }}>RAGE 9</span>
        </div>
      </div>

      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 6, flexWrap: "wrap" }}>
        <div style={{ display: "inline-flex", gap: 4 }}>
          <button
            type="button"
            className={`btn btn-sm ${wireframe ? "btn-primary" : "btn-secondary"}`}
            onClick={() => setWireframe((v) => !v)}
          >
            <Grid3x3 size={12} /> {t("model.wire")}
          </button>
          <button
            type="button"
            className={`btn btn-sm ${showBox ? "btn-primary" : "btn-secondary"}`}
            onClick={() => setShowBox((v) => !v)}
          >
            <Box size={12} /> {t("model.aabb")}
          </button>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => setResetNonce((n) => n + 1)}
            title={t("model.resetCamera")}
            aria-label={t("model.resetCamera")}
          >
            <RotateCcw size={12} />
          </button>
        </div>

        <div style={{ display: "inline-flex", gap: 4 }}>
          {!expanded && onRequestExpand && (
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              onClick={onRequestExpand}
              title={t("model.expand")}
              aria-label={t("model.expand")}
            >
              <Maximize2 size={12} />
            </button>
          )}
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => triggerDownloadBase64(glbBase64, outGlb, "model/gltf-binary")}
          >
            <Download size={12} /> .glb
          </button>
        </div>
      </div>

      <span className="pill pill-amber" style={{ alignSelf: "flex-start" }}>
        {t("model.readOnlyBadge")} · glTF 2.0
      </span>
    </div>
  );
};
