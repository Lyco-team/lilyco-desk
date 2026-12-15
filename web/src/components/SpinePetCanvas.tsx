import {
  AnimationState,
  AnimationStateData,
  AtlasAttachmentLoader,
  CanvasTexture,
  Physics,
  Skeleton,
  SkeletonJson,
  SkeletonRenderer,
  TextureAtlas,
} from "@esotericsoftware/spine-canvas";
import React, { useEffect, useRef, useState } from "react";
import { DEFAULT_BEHAVIOR, PetBehaviorConfig } from "../api/client";

export interface PetEventSignal {
  kind: "keystroke" | "click" | "preview";
  anim?: string;
  nonce: number;
}

interface SpinePetCanvasProps {
  arknightsId: string;
  behavior?: PetBehaviorConfig;
  eventSignal: PetEventSignal;
  customFiles: FileList | null;
  transparent?: boolean;
  onAnimationsDiscovered?: (anims: string[]) => void;
  onWalkStep?: (dx: number, facing: 1 | -1) => void;
  onStatusChange?: (s: string) => void;
}

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error(`Failed to load texture ${src}`));
    img.src = src;
  });
}

function pickAnim(available: string[], preferred: string, fallbackRegex: RegExp): string {
  if (available.length === 0) return preferred;
  const exact = available.find((a) => a.toLowerCase() === preferred.toLowerCase());
  if (exact) return exact;
  const byRegex = available.find((a) => fallbackRegex.test(a));
  return byRegex ?? available[0];
}

export const SpinePetCanvas: React.FC<SpinePetCanvasProps> = ({
  arknightsId,
  behavior = DEFAULT_BEHAVIOR,
  eventSignal,
  customFiles,
  transparent = false,
  onAnimationsDiscovered,
  onWalkStep,
  onStatusChange,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const behaviorRef = useRef<PetBehaviorConfig>(behavior);
  const onWalkStepRef = useRef(onWalkStep);
  const onAnimsRef = useRef(onAnimationsDiscovered);
  const onStatusRef = useRef(onStatusChange);

  behaviorRef.current = behavior;
  onWalkStepRef.current = onWalkStep;
  onAnimsRef.current = onAnimationsDiscovered;
  onStatusRef.current = onStatusChange;

  // Live reactive state refs (no effect teardown on every keystroke!)
  const reactionRef = useRef<{ kind: "keystroke" | "click" | "preview"; anim?: string; until: number }>({
    kind: "keystroke",
    until: 0,
  });
  const lastActivityRef = useRef<number>(performance.now());
  const [status, setStatus] = useState("Loading Arknights Spine 3.8...");

  useEffect(() => {
    if (eventSignal.nonce === 0) return;
    const now = performance.now();
    lastActivityRef.current = now;
    // Typing on the keyboard wakes the pet from sleep without interrupting its autonomous walk/idle!
    if (eventSignal.kind === "keystroke") return;
    const durationMs = eventSignal.kind === "preview" ? 2400 : 1400;
    reactionRef.current = {
      kind: eventSignal.kind,
      anim: eventSignal.anim,
      until: now + durationMs,
    };
  }, [eventSignal]);

  useEffect(() => {
    let cancelled = false;
    let rafId = 0;

    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    let skeleton: any = null;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    let state: any = null;
    let runtime: "4.2" | "3.8" = "3.8";
    let scale = transparent ? 0.62 : 0.56;
    let availableAnims: string[] = [];
    let currentAnim = "";

    // Autonomous walk/patrol state machine
    let mode: "idle" | "walk" | "sleep" | "react" = "idle";
    let modeSwitchAt = performance.now() + 4500;
    let facing: 1 | -1 = 1;
    let walkOffsetX = 0;
    let walkAccum = 0;

    const updateStatus = (s: string) => {
      if (!cancelled) {
        setStatus(s);
        onStatusRef.current?.(s);
      }
    };

    // 首启兜底：安装版还没有下载任何干员资源时，用随包的 Spine 4.2 示例角色演示，
    // 而不是在第一屏留一块空白画布 + 报错。
    const loadBundledDemo = async () => {
      const base = "/spine/hero/hero";
      const [jsonRes, atlasRes, img] = await Promise.all([
        fetch(`${base}-pro.json`),
        fetch(`${base}.atlas`),
        loadImage(`${base}.png`),
      ]);
      if (!jsonRes.ok || !atlasRes.ok) {
        throw new Error("bundled Spine demo assets unavailable");
      }
      const jsonObj = await jsonRes.json();
      const atlasText = await atlasRes.text();
      const atlas = new TextureAtlas(atlasText);
      for (const page of atlas.pages) page.setTexture(new CanvasTexture(img));
      const skData = new SkeletonJson(new AtlasAttachmentLoader(atlas)).readSkeletonData(jsonObj);
      availableAnims = skData.animations.map((a) => a.name);
      onAnimsRef.current?.(availableAnims);
      skeleton = new Skeleton(skData);
      skeleton.setToSetupPose();
      const sd = new AnimationStateData(skData);
      sd.defaultMix = 0.14;
      state = new AnimationState(sd);
      currentAnim = pickAnim(availableAnims, behaviorRef.current.hooks.idle, /idle/i);
      state.setAnimation(0, currentAnim, true);
      runtime = "4.2";
      scale = transparent ? 0.48 : 0.52;
      updateStatus(`Bundled Spine 4.2 · hero (${availableAnims.length} animations)`);
    };

    const loadArknights = async (charId: string) => {
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const s38 = (window as unknown as { spine?: any }).spine;
      if (!s38) throw new Error("spine-canvas-3.8.js runtime not loaded");
      const base = `/api/arknights/assets/${encodeURIComponent(charId)}/${encodeURIComponent(charId)}`;
      let skelRes: Response;
      let atlasRes: Response;
      let img: HTMLImageElement;
      try {
        [skelRes, atlasRes, img] = await Promise.all([
          fetch(`${base}.skel`),
          fetch(`${base}.atlas`),
          loadImage(`${base}.png`),
        ]);
      } catch {
        await loadBundledDemo();
        return;
      }
      if (!skelRes.ok || !atlasRes.ok) {
        await loadBundledDemo();
        return;
      }
      const buf = new Uint8Array(await skelRes.arrayBuffer());
      const atlasText = await atlasRes.text();
      const atlas = new s38.TextureAtlas(atlasText, () => new s38.canvas.CanvasTexture(img));
      const skData = new s38.SkeletonBinary(
        new s38.AtlasAttachmentLoader(atlas)
      ).readSkeletonData(buf);
      availableAnims = skData.animations.map((a: { name: string }) => a.name);
      onAnimsRef.current?.(availableAnims);

      skeleton = new s38.Skeleton(skData);
      skeleton.setToSetupPose();
      const sd = new s38.AnimationStateData(skData);
      sd.defaultMix = 0.16;
      state = new s38.AnimationState(sd);

      const initAnim = pickAnim(availableAnims, behaviorRef.current.hooks.idle, /relax|idle/i);
      state.setAnimation(0, initAnim, true);
      currentAnim = initAnim;
      runtime = "3.8";
      scale = transparent ? 0.62 : 0.56;
      updateStatus(`Arknights Spine 3.8 · ${charId} (${availableAnims.length} animations)`);
    };

    const loadCustom = async (files: FileList) => {
      const list = Array.from(files);
      const skelOrJson = list.find((f) => /\.(skel(\.bytes)?|json)$/i.test(f.name));
      const atlasFile = list.find((f) => /\.atlas(\.txt)?$/i.test(f.name));
      const pngFile = list.find((f) => /\.png$/i.test(f.name));
      if (!skelOrJson || !atlasFile || !pngFile) return loadArknights(arknightsId);

      const atlasText = await atlasFile.text();
      const url = URL.createObjectURL(pngFile);
      const img = await loadImage(url).finally(() => URL.revokeObjectURL(url));
      const isSkel = /\.skel(\.bytes)?$/i.test(skelOrJson.name);
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const s38 = (window as unknown as { spine?: any }).spine;

      if (isSkel && s38) {
        const buf = new Uint8Array(await skelOrJson.arrayBuffer());
        const atlas = new s38.TextureAtlas(atlasText, () => new s38.canvas.CanvasTexture(img));
        const skData = new s38.SkeletonBinary(
          new s38.AtlasAttachmentLoader(atlas)
        ).readSkeletonData(buf);
        availableAnims = skData.animations.map((a: { name: string }) => a.name);
        onAnimsRef.current?.(availableAnims);
        skeleton = new s38.Skeleton(skData);
        skeleton.setToSetupPose();
        const sd = new s38.AnimationStateData(skData);
        sd.defaultMix = 0.14;
        state = new s38.AnimationState(sd);
        currentAnim = pickAnim(availableAnims, behaviorRef.current.hooks.idle, /relax|idle/i);
        state.setAnimation(0, currentAnim, true);
        runtime = "3.8";
        scale = 0.56;
        updateStatus(`Spine 3.8 Mod · ${skelOrJson.name}`);
      } else {
        const jsonObj = JSON.parse(await skelOrJson.text());
        const atlas = new TextureAtlas(atlasText);
        for (const page of atlas.pages) page.setTexture(new CanvasTexture(img));
        const skData = new SkeletonJson(new AtlasAttachmentLoader(atlas)).readSkeletonData(
          jsonObj as string
        );
        availableAnims = skData.animations.map((a) => a.name);
        onAnimsRef.current?.(availableAnims);
        skeleton = new Skeleton(skData);
        skeleton.setToSetupPose();
        const sd = new AnimationStateData(skData);
        sd.defaultMix = 0.14;
        state = new AnimationState(sd);
        currentAnim = pickAnim(availableAnims, behaviorRef.current.hooks.idle, /idle/i);
        state.setAnimation(0, currentAnim, true);
        runtime = "4.2";
        scale = 0.36;
        updateStatus(`Spine 4.2 Mod · ${skelOrJson.name}`);
      }
    };

    const boot = async () => {
      try {
        if (customFiles && customFiles.length > 0) {
          await loadCustom(customFiles);
        } else {
          await loadArknights(arknightsId);
        }
      } catch (e) {
        updateStatus(`Spine Error: ${String(e)}`);
        return;
      }

      const canvas = canvasRef.current;
      const ctx = canvas?.getContext("2d");
      if (!canvas || !ctx || cancelled) return;

      const renderer42 = new SkeletonRenderer(ctx);
      renderer42.triangleRendering = true;
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const s38 = (window as unknown as { spine?: any }).spine;
      const renderer38 = s38 ? new s38.canvas.SkeletonRenderer(ctx) : null;
      if (renderer38) renderer38.triangleRendering = true;

      let last = performance.now();

      const tick = (now: number) => {
        if (cancelled) return;
        const dt = Math.min(0.05, (now - last) / 1000);
        last = now;

        const cfg = behaviorRef.current;
        let targetAnim = pickAnim(availableAnims, cfg.hooks.idle, /relax|idle/i);

        // 1. Reaction Hook (highest priority: preview / click / global keystroke)
        if (now < reactionRef.current.until) {
          mode = "react";
          if (reactionRef.current.kind === "preview" && reactionRef.current.anim) {
            targetAnim = pickAnim(availableAnims, reactionRef.current.anim, /interact|relax|idle/i);
          } else if (reactionRef.current.kind === "click") {
            targetAnim = pickAnim(
              availableAnims,
              cfg.hooks.click,
              /special|interact|skill|attack/i
            );
          } else {
            targetAnim = pickAnim(
              availableAnims,
              cfg.hooks.keystroke,
              /interact|attack|special|skill/i
            );
          }
        } else if (
          cfg.sleep_after_secs > 0 &&
          now - lastActivityRef.current > cfg.sleep_after_secs * 1000
        ) {
          // 2. Sleep Hook after idle timeout
          mode = "sleep";
          targetAnim = pickAnim(availableAnims, cfg.hooks.sleep, /sleep|sit|relax|idle/i);
        } else {
          // 3. Autonomous Patrol Walk <-> Idle (Live2DViewerEX style)
          if (mode === "react" || mode === "sleep") {
            mode = "idle";
            modeSwitchAt = now + 3500;
          }
          if (cfg.auto_walk && now >= modeSwitchAt) {
            if (mode === "idle") {
              mode = "walk";
              facing = Math.random() > 0.5 ? 1 : -1;
              modeSwitchAt = now + 3200 + Math.random() * 2800;
            } else {
              mode = "idle";
              modeSwitchAt = now + 4000 + Math.random() * 4000;
            }
          } else if (!cfg.auto_walk && mode === "walk") {
            mode = "idle";
          }

          if (mode === "walk") {
            targetAnim = pickAnim(availableAnims, cfg.hooks.walk, /move|walk|run/i);
            const speedPx = Math.max(0.4, cfg.walk_speed) * 48 * dt;
            if (transparent && onWalkStepRef.current) {
              walkAccum += facing * speedPx;
              if (Math.abs(walkAccum) >= 2) {
                const step = Math.trunc(walkAccum);
                walkAccum -= step;
                onWalkStepRef.current(step, facing);
              }
            } else {
              walkOffsetX += facing * speedPx;
              if (walkOffsetX > 72) {
                walkOffsetX = 72;
                facing = -1;
              } else if (walkOffsetX < -72) {
                walkOffsetX = -72;
                facing = 1;
              }
            }
          }
        }

        if (targetAnim !== currentAnim && state) {
          state.setAnimation(0, targetAnim, true);
          currentAnim = targetAnim;
        }

        ctx.clearRect(0, 0, canvas.width, canvas.height);

        if (skeleton && state) {
          state.update(dt);
          state.apply(skeleton);
          skeleton.x = 0;
          skeleton.y = 0;
          skeleton.scaleX = scale * facing;
          skeleton.scaleY = scale;
          if (runtime === "4.2") {
            skeleton.updateWorldTransform(Physics.update);
          } else {
            skeleton.updateWorldTransform();
          }

          ctx.save();
          ctx.translate(
            canvas.width / 2 + (transparent ? 0 : walkOffsetX),
            canvas.height - (transparent ? 34 : 26)
          );
          ctx.scale(1, -1);
          if (runtime === "4.2") {
            renderer42.draw(skeleton);
          } else if (renderer38) {
            renderer38.draw(skeleton);
          }
          ctx.restore();
        }

        rafId = requestAnimationFrame(tick);
      };

      rafId = requestAnimationFrame(tick);
    };

    void boot();
    return () => {
      cancelled = true;
      if (rafId) cancelAnimationFrame(rafId);
    };
  }, [arknightsId, customFiles, transparent]);

  if (transparent) {
    return (
      <div className="relative flex h-full w-full items-center justify-center bg-transparent select-none">
        <canvas ref={canvasRef} width={320} height={320} className="h-[300px] w-[300px]" />
      </div>
    );
  }

  return (
    <div className="relative flex flex-col items-center">
      <canvas
        ref={canvasRef}
        width={340}
        height={250}
        className="h-[230px] w-full max-w-full rounded-xl bg-gradient-to-b from-slate-900/70 to-slate-950/90 sm:max-w-[340px]"
      />
      <span className="mt-1.5 max-w-full truncate text-center font-mono text-[11px] text-sky-300">{status}</span>
    </div>
  );
};
