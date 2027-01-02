import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Bone,
  Box,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  Grid3x3,
  Layers,
  Palette,
  RefreshCw,
  RotateCcw,
  Shield,
  Sliders,
  Sparkles,
  Sun,
  Upload,
  Wrench,
  X,
} from "lucide-react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { viceviApi } from "../api/vicevi";
import { useI18n } from "../i18n";
import type {
  EntryRow,
  PaintRecipe,
  StudioBoneInfo,
  StudioRimInfo,
  StudioTextureLink,
  TextureSourceKind,
  VehicleExportOptions,
  VehicleStudioPayload,
} from "../types/vicevi";
import { base64ToBytes, triggerDownloadBase64 } from "../utils/format";

export type StudioLightingPreset = "showroom" | "neon" | "sunset" | "daylight";
export type StudioRenderMode = "pbr" | "albedo" | "normals" | "wireframe";
type StudioTab = "paint" | "parts" | "wheels" | "materials";

interface VehicleStudioModalProps {
  profileId: string;
  entry?: EntryRow;
  externalSource?: {
    sourcePath: string;
    itemId: string;
    displayName: string;
  };
  initialLod?: number;
  onClose: () => void;
  onLoadBcpackTables?: () => Promise<void>;
  onInspectTexture?: (link: StudioTextureLink) => Promise<void>;
  onReplaceTextureLink?: (link: StudioTextureLink) => Promise<boolean>;
  onToast?: (kind: "success" | "warn" | "error", text: string) => void;
}

interface OriginalMaterialSnapshot {
  material: THREE.Material;
  role: string;
  baseColor: THREE.Color;
  baseMap: THREE.Texture | null;
}

function sourceLabel(
  src: TextureSourceKind,
  t: (k: "studio.srcEmbedded" | "studio.srcCompanion" | "studio.srcTtpf" | "studio.srcFallback") => string
): { label: string; cls: string } {
  switch (src) {
    case "embedded":
      return { label: t("studio.srcEmbedded"), cls: "pill-green" };
    case "companion_ztd":
      return { label: t("studio.srcCompanion"), cls: "pill-green" };
    case "ttpf":
      return { label: t("studio.srcTtpf"), cls: "pill-amber" };
    default:
      return { label: t("studio.srcFallback"), cls: "" };
  }
}

export const VehicleStudioModal: React.FC<VehicleStudioModalProps> = ({
  profileId,
  entry,
  externalSource,
  initialLod = 0,
  onClose,
  onLoadBcpackTables,
  onInspectTexture,
  onReplaceTextureLink,
  onToast,
}) => {
  const { t } = useI18n();
  const hostRef = useRef<HTMLDivElement>(null);

  const [payload, setPayload] = useState<VehicleStudioPayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);

  const effectiveDisplayName = entry?.display_name ?? externalSource?.displayName ?? "model.zft";
  const [activeLod, setActiveLod] = useState(initialLod);
  const [useHiVariant, setUseHiVariant] = useState(() =>
    effectiveDisplayName.toLowerCase().includes("_hi")
  );
  const [selectedRim, setSelectedRim] = useState<StudioRimInfo | null>(null);

  const [tab, setTab] = useState<StudioTab>("paint");
  const [lighting, setLighting] = useState<StudioLightingPreset>("showroom");
  const [renderMode, setRenderMode] = useState<StudioRenderMode>("pbr");
  const [showBones, setShowBones] = useState(false);
  const [showCollision, setShowCollision] = useState(entry?.asset_kind === "collision");
  const [showBox, setShowBox] = useState(false);
  const [turntable, setTurntable] = useState(false);
  const [resetNonce, setResetNonce] = useState(0);

  const [paintRecipe, setPaintRecipe] = useState<PaintRecipe>("metallic");
  const [primaryHex, setPrimaryHex] = useState("#d8e32f");
  const [secondaryHex, setSecondaryHex] = useState("#18181b");
  const [pearlHex, setPearlHex] = useState("#ff4fd8");
  const [liveryId, setLiveryId] = useState<string | null>(null);

  const [boneAngles, setBoneAngles] = useState<Record<string, number>>({});
  const [hiddenParts, setHiddenParts] = useState<Set<string>>(new Set());

  const sceneRef = useRef<THREE.Scene | null>(null);
  const rootRef = useRef<THREE.Object3D | null>(null);
  const boneNodesRef = useRef<Map<string, { node: THREE.Object3D; baseQuat: THREE.Quaternion }>>(
    new Map()
  );
  const partNodesRef = useRef<Map<string, THREE.Object3D>>(new Map());
  const meshOrigRef = useRef<Map<THREE.Mesh, OriginalMaterialSnapshot>>(new Map());
  const boneHelperGroupRef = useRef<THREE.Group | null>(null);
  const collisionGroupRef = useRef<THREE.Group | null>(null);
  const boxHelperRef = useRef<THREE.BoxHelper | null>(null);
  const lightsRef = useRef<{
    hemi: THREE.HemisphereLight;
    key: THREE.DirectionalLight;
    rim: THREE.DirectionalLight;
    fill: THREE.DirectionalLight;
  } | null>(null);
  const turntableRef = useRef(turntable);
  turntableRef.current = turntable;
  const generatedTexturesRef = useRef<THREE.Texture[]>([]);

  const fetchStudio = useCallback(
    async (lod: number, hi: boolean, rim: StudioRimInfo | null) => {
      setLoading(true);
      setLoadError(null);
      try {
        if (externalSource) {
          const res = await viceviApi.previewExternalNativeStudio(
            profileId,
            externalSource.sourcePath,
            externalSource.itemId,
            lod
          );
          setPayload(res);
          setActiveLod(res.active_lod);
          setUseHiVariant(res.using_hi_variant);
          if (res.liveries.length > 0) {
            setLiveryId((prev) => prev ?? res.liveries[0].id);
          }
          return;
        }
        if (!entry) {
          throw new Error("No entry or external source specified.");
        }
        const res = await viceviApi.loadVehicleStudio(
          profileId,
          entry.archive_path,
          entry.name64_hex,
          entry.type_id,
          {
            lodIndex: lod,
            useHiVariant: hi,
            rimArchivePath: rim?.archive_path ?? null,
            rimName64Hex: rim?.entry_name64_hex ?? null,
            rimTypeId: rim?.type_id ?? null,
          }
        );
        setPayload(res);
        setActiveLod(res.active_lod);
        setUseHiVariant(res.using_hi_variant);
        if (res.liveries.length > 0) {
          setLiveryId((prev) => prev ?? res.liveries[0].id);
        }
      } catch (err) {
        setLoadError(err instanceof Error ? err.message : String(err));
      } finally {
        setLoading(false);
      }
    },
    [
      profileId,
      entry?.archive_path,
      entry?.name64_hex,
      entry?.type_id,
      externalSource?.sourcePath,
      externalSource?.itemId,
    ]
  );

  useEffect(() => {
    void fetchStudio(activeLod, useHiVariant, selectedRim);
    // Only reload when explicit studio source controls change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    profileId,
    entry?.archive_path,
    entry?.name64_hex,
    entry?.type_id,
    externalSource?.sourcePath,
    externalSource?.itemId,
  ]);

  // Apply lighting preset
  useEffect(() => {
    const lights = lightsRef.current;
    const scene = sceneRef.current;
    if (!lights || !scene) return;
    switch (lighting) {
      case "neon":
        scene.background = new THREE.Color(0x090814);
        lights.hemi.color.setHex(0x6b7cff);
        lights.hemi.groundColor.setHex(0x1b0b26);
        lights.hemi.intensity = 1.05;
        lights.key.color.setHex(0x38f2ff);
        lights.key.intensity = 2.0;
        lights.rim.color.setHex(0xff3ab2);
        lights.rim.intensity = 2.4;
        lights.fill.color.setHex(0x8833ff);
        lights.fill.intensity = 1.1;
        break;
      case "sunset":
        scene.background = new THREE.Color(0x1c1218);
        lights.hemi.color.setHex(0xffb884);
        lights.hemi.groundColor.setHex(0x281524);
        lights.hemi.intensity = 1.2;
        lights.key.color.setHex(0xff9248);
        lights.key.intensity = 2.5;
        lights.rim.color.setHex(0xff4f9a);
        lights.rim.intensity = 1.5;
        lights.fill.color.setHex(0x5577cc);
        lights.fill.intensity = 0.8;
        break;
      case "daylight":
        scene.background = new THREE.Color(0x202730);
        lights.hemi.color.setHex(0xffffff);
        lights.hemi.groundColor.setHex(0x4b5563);
        lights.hemi.intensity = 1.7;
        lights.key.color.setHex(0xfffbeb);
        lights.key.intensity = 2.6;
        lights.rim.color.setHex(0xbae6fd);
        lights.rim.intensity = 1.0;
        lights.fill.color.setHex(0xe2e8f0);
        lights.fill.intensity = 1.0;
        break;
      default:
        scene.background = new THREE.Color(0x111115);
        lights.hemi.color.setHex(0xf5f5f7);
        lights.hemi.groundColor.setHex(0x222228);
        lights.hemi.intensity = 1.35;
        lights.key.color.setHex(0xffffff);
        lights.key.intensity = 2.2;
        lights.rim.color.setHex(0xd8e32f);
        lights.rim.intensity = 1.0;
        lights.fill.color.setHex(0x94a3b8);
        lights.fill.intensity = 0.7;
        break;
    }
  }, [lighting]);

  // Apply live paint recipe / livery / render mode
  const applyVisualMaterials = useCallback(() => {
    const origMap = meshOrigRef.current;
    if (origMap.size === 0) return;

    // Dispose any prior generated canvas textures.
    for (const tex of generatedTexturesRef.current) {
      tex.dispose();
    }
    generatedTexturesRef.current = [];

    const pColor = new THREE.Color(primaryHex);
    const sColor = new THREE.Color(secondaryHex);
    const pearlColor = new THREE.Color(pearlHex);

    const buildLiveryTexture = (onReady: (tex: THREE.CanvasTexture) => void) => {
      const liv =
        payload?.liveries.find((l) => l.id === liveryId) ?? payload?.liveries[0] ?? null;
      if (!liv) return;
      const img = new Image();
      img.onload = () => {
        const canvas = document.createElement("canvas");
        canvas.width = Math.max(img.width, 128);
        canvas.height = Math.max(img.height, 128);
        const ctx = canvas.getContext("2d");
        if (!ctx) return;
        ctx.fillStyle = primaryHex;
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
        const tex = new THREE.CanvasTexture(canvas);
        tex.colorSpace = THREE.SRGBColorSpace;
        tex.flipY = false;
        tex.needsUpdate = true;
        generatedTexturesRef.current.push(tex);
        onReady(tex);
      };
      img.src = `data:image/png;base64,${liv.png_base64}`;
    };

    origMap.forEach((snap, mesh) => {
      if (renderMode === "normals") {
        mesh.material = new THREE.MeshNormalMaterial({ flatShading: false });
        return;
      }
      if (renderMode === "albedo") {
        const isPaint = snap.role === "paint";
        mesh.material = new THREE.MeshBasicMaterial({
          color: isPaint ? pColor : snap.baseColor,
          map: snap.baseMap,
        });
        return;
      }

      const wire = renderMode === "wireframe";
      if (snap.role === "paint" || snap.role === "paint_secondary") {
        const mat = new THREE.MeshPhysicalMaterial({
          color:
            snap.role === "paint_secondary" && paintRecipe === "two_tone"
              ? sColor
              : pColor,
          map: paintRecipe === "livery" ? null : snap.baseMap,
          wireframe: wire,
        });
        if (paintRecipe === "metallic" || paintRecipe === "two_tone") {
          mat.metalness = 0.72;
          mat.roughness = 0.22;
          mat.clearcoat = 0.85;
          mat.clearcoatRoughness = 0.12;
        } else if (paintRecipe === "matte") {
          mat.metalness = 0.05;
          mat.roughness = 0.82;
          mat.clearcoat = 0.0;
        } else if (paintRecipe === "pearlescent") {
          mat.metalness = 0.78;
          mat.roughness = 0.18;
          mat.clearcoat = 1.0;
          mat.clearcoatRoughness = 0.08;
          mat.sheen = 0.9;
          mat.sheenColor = pearlColor;
        } else if (paintRecipe === "chrome") {
          mat.metalness = 1.0;
          mat.roughness = 0.05;
          mat.clearcoat = 1.0;
          mat.clearcoatRoughness = 0.04;
        } else if (paintRecipe === "livery") {
          mat.metalness = 0.55;
          mat.roughness = 0.26;
          mat.clearcoat = 0.7;
          mat.color.setHex(0xffffff);
          buildLiveryTexture((tex) => {
            mat.map = tex;
            mat.needsUpdate = true;
          });
        }
        mesh.material = mat;
      } else {
        const cloned = snap.material.clone();
        if ("wireframe" in cloned) {
          (cloned as THREE.MeshStandardMaterial).wireframe = wire;
        }
        mesh.material = cloned;
      }
    });
  }, [renderMode, paintRecipe, primaryHex, secondaryHex, pearlHex, liveryId, payload?.liveries]);

  // Apply live bone angles
  const applyBonePoses = useCallback(
    (angles: Record<string, number>, bones: StudioBoneInfo[]) => {
      for (const b of bones) {
        const rec = boneNodesRef.current.get(b.name);
        if (!rec || !b.articulation_axis) continue;
        const deg = angles[b.name] ?? 0;
        const axis =
          b.articulation_axis === "x"
            ? new THREE.Vector3(1, 0, 0)
            : b.articulation_axis === "y"
              ? new THREE.Vector3(0, 1, 0)
              : new THREE.Vector3(0, 0, 1);
        const delta = new THREE.Quaternion().setFromAxisAngle(
          axis,
          THREE.MathUtils.degToRad(deg)
        );
        rec.node.quaternion.copy(rec.baseQuat).multiply(delta);
      }
    },
    []
  );

  // Apply live part visibility
  const applyPartVisibility = useCallback((hidden: Set<string>) => {
    partNodesRef.current.forEach((node, partId) => {
      node.visible = !hidden.has(partId);
    });
  }, []);

  // Build Three.js scene when GLB updates
  useEffect(() => {
    const host = hostRef.current;
    if (!host || !payload) return;

    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true });
    } catch (err) {
      setLoadError(`${t("model.webglUnavailable")} ${String(err)}`);
      return;
    }

    const width = host.clientWidth || 720;
    const height = host.clientHeight || 480;
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.setSize(width, height, false);
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 1.15;
    host.innerHTML = "";
    host.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    scene.background = new THREE.Color(0x111115);
    sceneRef.current = scene;

    let envRT: THREE.WebGLRenderTarget | null = null;
    try {
      const pmrem = new THREE.PMREMGenerator(renderer);
      const room = new RoomEnvironment();
      envRT = pmrem.fromScene(room, 0.04);
      scene.environment = envRT.texture;
      room.dispose();
      pmrem.dispose();
    } catch {
      // Fallback to direct lights when PMREM is unavailable.
    }

    const camera = new THREE.PerspectiveCamera(40, width / Math.max(height, 1), 0.05, 500);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    controls.dampingFactor = 0.08;

    const hemi = new THREE.HemisphereLight(0xf5f5f7, 0x222228, 1.35);
    const key = new THREE.DirectionalLight(0xffffff, 2.2);
    key.position.set(6, 9, 7);
    const rim = new THREE.DirectionalLight(0xd8e32f, 1.0);
    rim.position.set(-6, 4, -6);
    const fill = new THREE.DirectionalLight(0x94a3b8, 0.7);
    fill.position.set(-5, 3, 6);
    scene.add(hemi, key, rim, fill);
    lightsRef.current = { hemi, key, rim, fill };

    const grid = new THREE.GridHelper(12, 24, 0x44444a, 0x242429);
    scene.add(grid);

    const loader = new GLTFLoader();
    let disposed = false;
    let rafId = 0;

    try {
      const bytes = base64ToBytes(payload.glb_base64);
      const copy = new Uint8Array(bytes.byteLength);
      copy.set(bytes);
      loader.parse(
        copy.buffer,
        "",
        (gltf) => {
          if (disposed) return;
          const root = gltf.scene;
          rootRef.current = root;
          boneNodesRef.current.clear();
          partNodesRef.current.clear();
          meshOrigRef.current.clear();

          root.traverse((obj) => {
            if (obj.name.startsWith("bone::")) {
              const bname = obj.name.slice("bone::".length);
              boneNodesRef.current.set(bname, { node: obj, baseQuat: obj.quaternion.clone() });
            }
            const ud = obj.userData as { partId?: string };
            if (ud?.partId) {
              partNodesRef.current.set(ud.partId, obj);
            }
            if (obj instanceof THREE.Mesh) {
              const m = Array.isArray(obj.material) ? obj.material[0] : obj.material;
              const std = m as THREE.MeshStandardMaterial;
              const role =
                ((m.userData as { role?: string } | undefined)?.role) ??
                (m.name.includes("paint_secondary")
                  ? "paint_secondary"
                  : m.name.includes("paint")
                    ? "paint"
                    : m.name.includes("glass")
                      ? "glass"
                      : m.name.includes("wheel")
                        ? "wheel"
                        : m.name.includes("emissive")
                          ? "emissive"
                          : "standard");
              meshOrigRef.current.set(obj, {
                material: m,
                role,
                baseColor: std.color ? std.color.clone() : new THREE.Color(0xc8cbd2),
                baseMap: std.map ?? null,
              });
            }
          });

          const bounds = new THREE.Box3().setFromObject(root);
          const center = bounds.getCenter(new THREE.Vector3());
          const size = bounds.getSize(new THREE.Vector3());
          const maxDim = Math.max(size.x, size.y, size.z, 0.5);
          root.position.sub(center);
          root.position.y += size.y / 2;
          scene.add(root);

          // Collision wireframe overlay attached to root AFTER Box3 framing
          const colGroup = new THREE.Group();
          colGroup.visible = showCollision;
          if (payload.collision && payload.collision.wireframe_segments.length >= 6) {
            const segs = payload.collision.wireframe_segments;
            const posArr = new Float32Array(segs);
            const colArr = new Float32Array(segs.length);
            const srcColors = payload.collision.wireframe_colors;
            if (srcColors && srcColors.length === segs.length) {
              colArr.set(srcColors);
            } else {
              for (let i = 0; i < segs.length; i += 3) {
                colArr[i] = 0.22;
                colArr[i + 1] = 0.85;
                colArr[i + 2] = 0.96;
              }
            }
            const colGeo = new THREE.BufferGeometry();
            colGeo.setAttribute("position", new THREE.BufferAttribute(posArr, 3));
            colGeo.setAttribute("color", new THREE.BufferAttribute(colArr, 3));
            const colMat = new THREE.LineBasicMaterial({
              vertexColors: true,
              transparent: true,
              opacity: 0.9,
            });
            const colLines = new THREE.LineSegments(colGeo, colMat);
            colLines.renderOrder = 95;
            colGroup.add(colLines);
          }
          collisionGroupRef.current = colGroup;
          root.add(colGroup);

          // Bone overlay (spheres + parent-child links)
          const boneGroup = new THREE.Group();
          boneGroup.visible = showBones;
          const markerGeo = new THREE.SphereGeometry(0.045, 8, 8);
          const markerMat = new THREE.MeshBasicMaterial({ color: 0xd8e32f, depthTest: false });
          const lineMat = new THREE.LineBasicMaterial({ color: 0x22d3ee, depthTest: false });
          root.updateMatrixWorld(true);
          const boneByIdx = new Map<number, THREE.Vector3>();
          for (const b of payload.bones) {
            const rec = boneNodesRef.current.get(b.name);
            if (!rec) continue;
            const wp = new THREE.Vector3();
            rec.node.getWorldPosition(wp);
            boneByIdx.set(b.index, wp);
            const dot = new THREE.Mesh(markerGeo, markerMat);
            dot.position.copy(wp);
            dot.renderOrder = 99;
            boneGroup.add(dot);
          }
          for (const b of payload.bones) {
            if (b.parent === null) continue;
            const p0 = boneByIdx.get(b.parent);
            const p1 = boneByIdx.get(b.index);
            if (!p0 || !p1) continue;
            const lg = new THREE.BufferGeometry().setFromPoints([p0, p1]);
            const ln = new THREE.Line(lg, lineMat);
            ln.renderOrder = 98;
            boneGroup.add(ln);
          }
          boneHelperGroupRef.current = boneGroup;
          scene.add(boneGroup);

          const boxHelper = new THREE.BoxHelper(root, 0xd8e32f);
          boxHelper.visible = showBox;
          boxHelperRef.current = boxHelper;
          scene.add(boxHelper);

          const dist = maxDim * 1.4;
          camera.position.set(dist * 0.9, dist * 0.5, dist * 1.05);
          controls.target.set(0, size.y * 0.42, 0);
          controls.update();

          applyBonePoses(boneAngles, payload.bones);
          applyPartVisibility(hiddenParts);
          applyVisualMaterials();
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
      const w = host.clientWidth || 720;
      const h = host.clientHeight || 480;
      camera.aspect = w / Math.max(h, 1);
      camera.updateProjectionMatrix();
      renderer.setSize(w, h, false);
    });
    ro.observe(host);

    const tick = () => {
      if (disposed) return;
      rafId = requestAnimationFrame(tick);
      if (turntableRef.current && rootRef.current) {
        rootRef.current.rotation.y += 0.008;
      }
      controls.update();
      renderer.render(scene, camera);
    };
    tick();

    return () => {
      disposed = true;
      cancelAnimationFrame(rafId);
      ro.disconnect();
      controls.dispose();
      for (const tex of generatedTexturesRef.current) {
        tex.dispose();
      }
      generatedTexturesRef.current = [];
      scene.traverse((obj) => {
        if (
          obj instanceof THREE.Mesh ||
          obj instanceof THREE.Line ||
          obj instanceof THREE.LineSegments
        ) {
          obj.geometry.dispose();
          const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
          mats.forEach((m) => m.dispose());
        }
      });
      envRT?.dispose();
      renderer.dispose();
      sceneRef.current = null;
      rootRef.current = null;
      boneHelperGroupRef.current = null;
      collisionGroupRef.current = null;
      boxHelperRef.current = null;
      lightsRef.current = null;
      boneNodesRef.current.clear();
      partNodesRef.current.clear();
      meshOrigRef.current.clear();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [payload, resetNonce]);

  useEffect(() => {
    applyVisualMaterials();
  }, [applyVisualMaterials]);

  useEffect(() => {
    if (payload) applyBonePoses(boneAngles, payload.bones);
  }, [boneAngles, payload, applyBonePoses]);

  useEffect(() => {
    applyPartVisibility(hiddenParts);
  }, [hiddenParts, applyPartVisibility]);

  useEffect(() => {
    if (boneHelperGroupRef.current) boneHelperGroupRef.current.visible = showBones;
  }, [showBones]);

  useEffect(() => {
    if (collisionGroupRef.current) collisionGroupRef.current.visible = showCollision;
  }, [showCollision]);

  useEffect(() => {
    if (boxHelperRef.current) boxHelperRef.current.visible = showBox;
  }, [showBox]);

  const articulatedBones = useMemo(
    () => (payload?.bones ?? []).filter((b) => b.articulation_axis !== null),
    [payload?.bones]
  );

  const handleQuickPose = (action: "doors" | "hood" | "trunk" | "all" | "reset") => {
    if (!payload) return;
    if (action === "reset") {
      setBoneAngles({});
      return;
    }
    setBoneAngles((prev) => {
      const next = { ...prev };
      for (const b of articulatedBones) {
        if (
          action === "all" ||
          (action === "doors" && b.category === "door") ||
          (action === "hood" && b.category === "hood") ||
          (action === "trunk" && b.category === "trunk")
        ) {
          const target = Math.abs(b.max_angle_deg) >= Math.abs(b.min_angle_deg) ? b.max_angle_deg : b.min_angle_deg;
          const isOpen = Math.abs(prev[b.name] ?? 0) > 1;
          next[b.name] = action === "all" ? target : isOpen ? 0 : target;
        }
      }
      return next;
    });
  };

  const handleExport = async (mode: "raw" | "assembled") => {
    if (!payload) return;
    setExporting(true);
    try {
      const opts: VehicleExportOptions = {
        mode,
        lod_index: activeLod,
        use_hi_variant: useHiVariant,
        bone_angles_deg: boneAngles,
        hidden_parts: Array.from(hiddenParts),
        paint_recipe: paintRecipe,
        primary_hex: primaryHex,
        secondary_hex: secondaryHex,
        pearlescent_hex: pearlHex,
        livery_id: liveryId,
        rim_override: selectedRim
          ? {
              id: selectedRim.id,
              name: selectedRim.name,
              archive_path: selectedRim.archive_path,
              entry_name64_hex: selectedRim.entry_name64_hex,
              type_id: selectedRim.type_id,
            }
          : null,
      };
      if (externalSource || !entry) {
        if (!payload?.glb_base64) {
          throw new Error("No preview GLB loaded.");
        }
        const base = effectiveDisplayName.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, "") ?? "model";
        const filename = `${base}_${mode}.glb`;
        triggerDownloadBase64(payload.glb_base64, filename, "model/gltf-binary");
        onToast?.("success", `${t("studio.exportDone")} ${filename}`);
        return;
      }
      const exported = await viceviApi.exportVehicleGlb(
        profileId,
        entry.archive_path,
        entry.name64_hex,
        entry.type_id,
        opts
      );
      triggerDownloadBase64(exported.data_base64, exported.filename, exported.mime);
      onToast?.("success", `${t("studio.exportDone")} ${exported.filename}`);
    } catch (err) {
      onToast?.("error", String(err));
    } finally {
      setExporting(false);
    }
  };

  const handleLoadBcpack = async () => {
    if (!onLoadBcpackTables) return;
    await onLoadBcpackTables();
    await fetchStudio(activeLod, useHiVariant, selectedRim);
  };

  const extFromName = effectiveDisplayName.includes(".")
    ? effectiveDisplayName.split(".").pop()
    : undefined;
  const extBadge = (
    entry?.extension ??
    extFromName ??
    (entry?.asset_kind === "fragment" ? "zft" : "zdr")
  ).toUpperCase();

  return (
    <div
      className="modal-backdrop"
      style={externalSource ? { zIndex: 1100 } : undefined}
      role="dialog"
      aria-modal="true"
      aria-label={payload?.is_vehicle ? t("model.openGarage") : t("model.openStudio")}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="modal-card modal-studio">
        {/* Top Studio Bar */}
        <div className="studio-topbar">
          <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0, flexWrap: "wrap" }}>
            {payload?.is_vehicle ? <Wrench size={15} color="var(--accent)" /> : <Box size={15} color="var(--accent)" />}
            <strong className="truncate" style={{ maxWidth: 260 }}>
              {effectiveDisplayName}
            </strong>
            <span className="pill pill-mono">{extBadge}</span>
            {externalSource && (
              <span className="pill pill-accent pill-mono">{t("nativeImport.externalPreviewBadge")}</span>
            )}
            {payload?.is_vehicle && <span className="pill pill-green pill-mono">{t("studio.vehicleBadge")}</span>}
            {payload && (
              <span className="mono tabular" style={{ fontSize: 11, color: "var(--muted)" }}>
                {payload.summary.triangle_count.toLocaleString()} {t("model.tris")} ·{" "}
                {payload.summary.vertex_count.toLocaleString()} {t("model.verts")} ·{" "}
                {payload.bones.length} {t("model.bones")} · {payload.materials.length} {t("model.materials")}
              </span>
            )}
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
            {payload && payload.available_lods.length > 0 && (
              <div className="segmented" role="group" aria-label={t("model.lod")}>
                {payload.available_lods.map((lod) => (
                  <button
                    key={lod}
                    type="button"
                    className={`segmented-btn ${activeLod === lod ? "active" : ""}`}
                    onClick={() => {
                      setActiveLod(lod);
                      void fetchStudio(lod, useHiVariant, selectedRim);
                    }}
                  >
                    <span>
                      {t("model.lod")}
                      {lod}
                    </span>
                  </button>
                ))}
              </div>
            )}

            {payload?.has_hi_variant && (
              <button
                type="button"
                className={`btn btn-sm ${useHiVariant ? "btn-primary" : "btn-secondary"}`}
                onClick={() => {
                  const next = !useHiVariant;
                  setUseHiVariant(next);
                  void fetchStudio(activeLod, next, selectedRim);
                }}
              >
                <Sparkles size={12} /> {t("studio.hiVariant")}
              </button>
            )}

            <button
              type="button"
              className="btn btn-secondary btn-sm"
              disabled={exporting || !payload}
              onClick={() => void handleExport("raw")}
            >
              <Download size={12} /> {t("studio.exportRaw")}
            </button>
            <button
              type="button"
              className="btn btn-primary btn-sm"
              disabled={exporting || !payload}
              onClick={() => void handleExport("assembled")}
            >
              <Download size={12} /> {t("studio.exportAssembled")}
            </button>
            <button
              type="button"
              className="btn-icon"
              onClick={onClose}
              aria-label={t("common.close")}
            >
              <X size={16} />
            </button>
          </div>
        </div>

        {/* Non-blocking BCPack banner */}
        {payload?.bcpack_missing && (
          <div className="studio-bcpack-banner">
            <span style={{ display: "inline-flex", alignItems: "center", gap: 6 }}>
              <AlertTriangle size={13} />
              <span>{t("studio.bcpackBanner")}</span>
            </span>
            {onLoadBcpackTables && (
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => void handleLoadBcpack()}
              >
                {t("model.loadBcpack")}
              </button>
            )}
          </div>
        )}

        {/* Main split: Viewport + 4-tab Inspector Drawer */}
        <div className="studio-body">
          <div className="studio-viewport-wrap">
            <div ref={hostRef} className="studio-viewport">
              {loading && (
                <div className="empty-state" style={{ height: "100%" }}>
                  <span className="mono">{t("studio.loading")}</span>
                </div>
              )}
              {!loading && loadError && (
                <div className="empty-state" style={{ height: "100%", color: "var(--amber)" }}>
                  <span style={{ maxWidth: 420, textAlign: "center", fontSize: 12 }}>{loadError}</span>
                </div>
              )}
            </div>

            {/* Floating viewport toolbars */}
            <div className="studio-floating-bar studio-floating-top">
              {(
                [
                  ["showroom", t("studio.lightingShowroom")],
                  ["neon", t("studio.lightingNeon")],
                  ["sunset", t("studio.lightingSunset")],
                  ["daylight", t("studio.lightingDaylight")],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  className={`btn btn-sm ${lighting === id ? "btn-primary" : "btn-secondary"}`}
                  onClick={() => setLighting(id)}
                >
                  <Sun size={11} /> {label}
                </button>
              ))}
            </div>

            <div className="studio-floating-bar studio-floating-bottom">
              {(
                [
                  ["pbr", t("studio.modePbr")],
                  ["albedo", t("studio.modeAlbedo")],
                  ["normals", t("studio.modeNormals")],
                  ["wireframe", t("studio.modeWire")],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  className={`btn btn-sm ${renderMode === id ? "btn-primary" : "btn-secondary"}`}
                  onClick={() => setRenderMode(id)}
                >
                  {id === "wireframe" ? <Grid3x3 size={11} /> : <Layers size={11} />} {label}
                </button>
              ))}
              <button
                type="button"
                className={`btn btn-sm ${showBones ? "btn-primary" : "btn-secondary"}`}
                onClick={() => setShowBones((v) => !v)}
              >
                <Bone size={11} /> {t("studio.toggleBones")}
              </button>
              <button
                type="button"
                className={`btn btn-sm ${showCollision ? "btn-primary" : "btn-secondary"}`}
                disabled={!payload?.collision}
                title={payload?.collision ? undefined : t("studio.noCollisionFound")}
                onClick={() => setShowCollision((v) => !v)}
              >
                <Shield size={11} /> {t("studio.toggleCollision")}
                {payload?.collision ? ` (${payload.collision.shape_count})` : ""}
              </button>
              <button
                type="button"
                className={`btn btn-sm ${showBox ? "btn-primary" : "btn-secondary"}`}
                onClick={() => setShowBox((v) => !v)}
              >
                <Box size={11} /> {t("model.aabb")}
              </button>
              <button
                type="button"
                className={`btn btn-sm ${turntable ? "btn-primary" : "btn-secondary"}`}
                onClick={() => setTurntable((v) => !v)}
              >
                <RefreshCw size={11} /> {t("studio.toggleTurntable")}
              </button>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => setResetNonce((n) => n + 1)}
                title={t("model.resetCamera")}
                aria-label={t("model.resetCamera")}
              >
                <RotateCcw size={11} />
              </button>
            </div>
          </div>

          <aside className="studio-drawer">
            <div className="segmented" role="tablist" style={{ width: "100%" }}>
              {(
                [
                  ["paint", t("studio.tabPaint"), Palette],
                  ["parts", t("studio.tabParts"), Sliders],
                  ["wheels", t("studio.tabWheels"), Wrench],
                  ["materials", t("studio.tabMaterials"), Layers],
                ] as const
              ).map(([id, label, Icon]) => (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-selected={tab === id}
                  className={`segmented-btn ${tab === id ? "active" : ""}`}
                  onClick={() => setTab(id)}
                  style={{ flex: 1, justifyContent: "center" }}
                >
                  <Icon size={11} />
                  <span>{label}</span>
                </button>
              ))}
            </div>

            <div className="studio-drawer-scroll">
              {tab === "paint" && (
                <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
                  <div>
                    <div className="studio-section-label">{t("studio.paintRecipe")}</div>
                    <div className="studio-chip-grid">
                      {(
                        [
                          ["metallic", t("studio.recipeMetallic")],
                          ["matte", t("studio.recipeMatte")],
                          ["pearlescent", t("studio.recipePearlescent")],
                          ["chrome", t("studio.recipeChrome")],
                          ["two_tone", t("studio.recipeTwoTone")],
                          ["livery", t("studio.recipeLivery")],
                        ] as const
                      ).map(([id, label]) => (
                        <button
                          key={id}
                          type="button"
                          className={`btn btn-sm ${paintRecipe === id ? "btn-primary" : "btn-secondary"}`}
                          onClick={() => setPaintRecipe(id)}
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="studio-color-row">
                    <label>
                      <span>{t("studio.primaryColor")}</span>
                      <input
                        type="color"
                        value={primaryHex}
                        onChange={(e) => setPrimaryHex(e.target.value)}
                      />
                    </label>
                    <label>
                      <span>{t("studio.secondaryColor")}</span>
                      <input
                        type="color"
                        value={secondaryHex}
                        onChange={(e) => setSecondaryHex(e.target.value)}
                      />
                    </label>
                    <label>
                      <span>{t("studio.pearlColor")}</span>
                      <input
                        type="color"
                        value={pearlHex}
                        onChange={(e) => setPearlHex(e.target.value)}
                      />
                    </label>
                  </div>

                  <div>
                    <div className="studio-section-label">{t("studio.liveries")}</div>
                    {payload && payload.liveries.length > 0 ? (
                      <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                        {payload.liveries.map((liv) => (
                          <button
                            key={liv.id}
                            type="button"
                            className={`studio-livery-card ${liveryId === liv.id && paintRecipe === "livery" ? "active" : ""}`}
                            onClick={() => {
                              setLiveryId(liv.id);
                              setPaintRecipe("livery");
                            }}
                          >
                            <img
                              src={`data:image/png;base64,${liv.png_base64}`}
                              alt={liv.name}
                              className="studio-livery-thumb"
                            />
                            <span className="mono truncate" style={{ fontSize: 11 }}>
                              {liv.name}
                            </span>
                          </button>
                        ))}
                      </div>
                    ) : (
                      <span style={{ fontSize: 11.5, color: "var(--muted)" }}>
                        {t("studio.noLiveries")}
                      </span>
                    )}
                  </div>
                </div>
              )}

              {tab === "parts" && (
                <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
                  <div>
                    <div className="studio-section-label">{t("studio.quickPose")}</div>
                    <div className="studio-chip-grid">
                      <button type="button" className="btn btn-secondary btn-sm" onClick={() => handleQuickPose("doors")}>
                        {t("studio.openDoors")}
                      </button>
                      <button type="button" className="btn btn-secondary btn-sm" onClick={() => handleQuickPose("hood")}>
                        {t("studio.openHood")}
                      </button>
                      <button type="button" className="btn btn-secondary btn-sm" onClick={() => handleQuickPose("trunk")}>
                        {t("studio.openTrunk")}
                      </button>
                      <button type="button" className="btn btn-secondary btn-sm" onClick={() => handleQuickPose("all")}>
                        {t("studio.openAll")}
                      </button>
                      <button type="button" className="btn btn-secondary btn-sm" onClick={() => handleQuickPose("reset")}>
                        {t("studio.resetPose")}
                      </button>
                    </div>
                  </div>

                  {articulatedBones.length > 0 && (
                    <div>
                      <div className="studio-section-label">{t("studio.boneControls")}</div>
                      <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                        {articulatedBones.map((b) => {
                          const lo = Math.min(b.min_angle_deg, b.max_angle_deg);
                          const hi = Math.max(b.min_angle_deg, b.max_angle_deg);
                          const val = boneAngles[b.name] ?? 0;
                          return (
                            <label key={b.name} className="studio-slider-row">
                              <span style={{ display: "flex", justifyContent: "space-between", fontSize: 11 }}>
                                <span className="mono">{b.name}</span>
                                <span className="mono tabular" style={{ color: "var(--accent)" }}>
                                  {Math.round(val)}°
                                </span>
                              </span>
                              <input
                                type="range"
                                min={lo}
                                max={hi}
                                step={1}
                                value={val}
                                onChange={(e) =>
                                  setBoneAngles((prev) => ({
                                    ...prev,
                                    [b.name]: Number(e.target.value),
                                  }))
                                }
                              />
                            </label>
                          );
                        })}
                      </div>
                    </div>
                  )}

                  <div>
                    <div className="studio-section-label">{t("studio.partsVisibility")}</div>
                    <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                      {(payload?.parts ?? []).map((p) => {
                        const hidden = hiddenParts.has(p.id);
                        return (
                          <button
                            key={p.id}
                            type="button"
                            className={`studio-part-row ${hidden ? "is-hidden" : ""}`}
                            onClick={() =>
                              setHiddenParts((prev) => {
                                const next = new Set(prev);
                                if (next.has(p.id)) next.delete(p.id);
                                else next.add(p.id);
                                return next;
                              })
                            }
                          >
                            <span style={{ display: "inline-flex", alignItems: "center", gap: 6, minWidth: 0 }}>
                              {hidden ? <EyeOff size={12} color="var(--subtle)" /> : <Eye size={12} color="var(--green)" />}
                              <span className="mono truncate" style={{ fontSize: 11.5 }}>
                                {p.name}
                              </span>
                            </span>
                            <span className="mono tabular" style={{ fontSize: 10.5, color: "var(--muted)" }}>
                              {p.triangle_count}
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                </div>
              )}

              {tab === "wheels" && (
                <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                  <button
                    type="button"
                    className={`studio-part-row ${selectedRim === null ? "is-active" : ""}`}
                    onClick={() => {
                      setSelectedRim(null);
                      void fetchStudio(activeLod, useHiVariant, null);
                    }}
                  >
                    <span className="mono" style={{ fontSize: 11.5 }}>
                      {t("studio.stockWheels")}
                    </span>
                  </button>
                  {(payload?.available_rims ?? []).map((rim) => (
                    <button
                      key={`${rim.archive_path}:${rim.entry_name64_hex}`}
                      type="button"
                      className={`studio-part-row ${selectedRim?.entry_name64_hex === rim.entry_name64_hex ? "is-active" : ""}`}
                      onClick={() => {
                        setSelectedRim(rim);
                        void fetchStudio(activeLod, useHiVariant, rim);
                      }}
                    >
                      <span className="mono truncate" style={{ fontSize: 11.5 }}>
                        {rim.name}
                      </span>
                      <span className="pill pill-mono" style={{ fontSize: 9.5 }}>
                        {rim.archive_path.split("/").pop()}
                      </span>
                    </button>
                  ))}
                  {payload && payload.available_rims.length === 0 && (
                    <span style={{ fontSize: 11.5, color: "var(--muted)" }}>
                      {t("studio.noRimsFound")}
                    </span>
                  )}
                </div>
              )}

              {tab === "materials" && payload && (
                <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                  <div>
                    <div className="studio-section-label">{t("studio.textureSources")}</div>
                    <div style={{ display: "flex", flexWrap: "wrap", gap: 5 }}>
                      <span className="pill pill-mono">
                        {t("studio.srcEmbedded")}: {payload.texture_sources.embedded}
                      </span>
                      <span className="pill pill-green pill-mono">
                        {t("studio.srcCompanion")}: {payload.texture_sources.companion_ztd}
                      </span>
                      <span className="pill pill-amber pill-mono">
                        {t("studio.srcTtpf")}: {payload.texture_sources.ttpf}
                      </span>
                      <span className="pill pill-mono">
                        {t("studio.srcFallback")}: {payload.texture_sources.fallback}
                      </span>
                    </div>
                  </div>
                  <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                    {payload.materials.map((m) => {
                      const ds = sourceLabel(m.diffuse_source, t);
                      const ns = sourceLabel(m.normal_source, t);
                      const rs = sourceLabel(m.roughness_source, t);
                      const slotLinks = [
                        { key: "diffuse", label: t("studio.srcDiffuse"), meta: ds, link: m.diffuse_link },
                        { key: "normal", label: t("studio.srcNormal"), meta: ns, link: m.normal_link },
                        { key: "roughness", label: t("studio.srcRoughness"), meta: rs, link: m.roughness_link },
                      ];
                      const hasAnyLink = slotLinks.some((s) => Boolean(s.link));
                      return (
                        <div key={m.index} className="studio-mat-card">
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6 }}>
                            <span className="mono truncate" style={{ fontSize: 11, fontWeight: 600 }}>
                              {m.diffuse_name ?? m.name}
                            </span>
                            <span className="pill pill-mono" style={{ fontSize: 9.5 }}>
                              {m.role}
                            </span>
                          </div>
                          {hasAnyLink ? (
                            <div style={{ display: "flex", flexDirection: "column", gap: 4, marginTop: 6 }}>
                              {slotLinks.map(({ key, label, meta, link }) =>
                                link ? (
                                  <div key={key} className="studio-mat-slot-row">
                                    <span className={`pill pill-mono ${meta.cls}`} style={{ fontSize: 9.5, flexShrink: 0 }}>
                                      {label}
                                    </span>
                                    <span className="mono truncate" style={{ fontSize: 10.5, color: "var(--text)", flex: 1 }}>
                                      {link.texture_name}
                                    </span>
                                    <div className="studio-mat-actions">
                                      {onInspectTexture && link.archive_path && link.entry_name64_hex && (
                                        <button
                                          type="button"
                                          className="btn-icon btn-icon-sm"
                                          title={t("studio.inspectTexture")}
                                          aria-label={t("studio.inspectTexture")}
                                          onClick={() => void onInspectTexture(link)}
                                        >
                                          <ExternalLink size={11} />
                                        </button>
                                      )}
                                      {link.editable && onReplaceTextureLink && (
                                        <button
                                          type="button"
                                          className="btn-icon btn-icon-sm"
                                          title={t("studio.replaceTexture")}
                                          aria-label={t("studio.replaceTexture")}
                                          onClick={() => {
                                            void onReplaceTextureLink(link).then((ok) => {
                                              if (ok) void fetchStudio(activeLod, useHiVariant, selectedRim);
                                            });
                                          }}
                                        >
                                          <Upload size={11} />
                                        </button>
                                      )}
                                    </div>
                                  </div>
                                ) : (
                                  <div key={key} className="studio-mat-slot-row">
                                    <span className={`pill pill-mono ${meta.cls}`} style={{ fontSize: 9.5 }}>
                                      {label}: {meta.label}
                                    </span>
                                  </div>
                                )
                              )}
                            </div>
                          ) : (
                            <div style={{ display: "flex", flexWrap: "wrap", gap: 4, marginTop: 4 }}>
                              <span className={`pill pill-mono ${ds.cls}`} style={{ fontSize: 9.5 }}>
                                {t("studio.srcDiffuse")}: {ds.label}
                              </span>
                              <span className={`pill pill-mono ${ns.cls}`} style={{ fontSize: 9.5 }}>
                                {t("studio.srcNormal")}: {ns.label}
                              </span>
                              <span className={`pill pill-mono ${rs.cls}`} style={{ fontSize: 9.5 }}>
                                {t("studio.srcRoughness")}: {rs.label}
                              </span>
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>

            <div className="studio-drawer-footer">
              <span style={{ fontSize: 10.5, color: "var(--muted)" }}>
                {t("studio.exportOnlyNote")}
              </span>
            </div>
          </aside>
        </div>
      </div>
    </div>
  );
};
