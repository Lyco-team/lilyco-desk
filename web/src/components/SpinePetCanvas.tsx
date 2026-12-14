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

interface SpinePetCanvasProps {
  arknightsId: string;
  pulseCount: number;
  customFiles: FileList | null;
  transparent?: boolean;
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

export const SpinePetCanvas: React.FC<SpinePetCanvasProps> = ({
  arknightsId,
  pulseCount,
  customFiles,
  transparent = false,
  onStatusChange,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const pulseRef = useRef(0);
  const [status, setStatus] = useState("Loading Arknights Spine 3.8...");

  const updateStatus = (s: string) => {
    setStatus(s);
    onStatusChange?.(s);
  };

  useEffect(() => {
    if (pulseCount > 0) pulseRef.current = 18;
  }, [pulseCount]);

  useEffect(() => {
    let cancelled = false;
    let rafId = 0;

    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    let skeleton: any = null;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    let state: any = null;
    let runtime: "4.2" | "3.8" = "3.8";
    let scale = 0.56;
    let idleAnim = "Relax";
    let reactAnim = "Interact";
    let currentAnim = "";

    const loadArknights = async (charId: string) => {
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const s38 = (window as unknown as { spine?: any }).spine;
      if (!s38) {
        throw new Error("spine-canvas-3.8.js runtime not loaded");
      }
      const base = `/api/arknights/assets/${encodeURIComponent(charId)}/${encodeURIComponent(charId)}`;
      const [skelRes, atlasRes, img] = await Promise.all([
        fetch(`${base}.skel`),
        fetch(`${base}.atlas`),
        loadImage(`${base}.png`),
      ]);
      if (!skelRes.ok || !atlasRes.ok) {
        throw new Error(`Operator ${charId} not downloaded yet`);
      }
      const buf = new Uint8Array(await skelRes.arrayBuffer());
      const atlasText = await atlasRes.text();
      const atlas = new s38.TextureAtlas(atlasText, () => new s38.canvas.CanvasTexture(img));
      const skData = new s38.SkeletonBinary(
        new s38.AtlasAttachmentLoader(atlas)
      ).readSkeletonData(buf);
      const anims: string[] = skData.animations.map((a: { name: string }) => a.name);
      idleAnim =
        anims.find((a) => /^relax$/i.test(a)) ??
        anims.find((a) => /^idle$/i.test(a)) ??
        anims.find((a) => /relax|idle/i.test(a)) ??
        anims[0] ??
        "Idle";
      reactAnim =
        anims.find((a) => /^interact$/i.test(a)) ??
        anims.find((a) => /^attack$/i.test(a)) ??
        anims.find((a) => /interact|attack|skill|special/i.test(a)) ??
        idleAnim;
      skeleton = new s38.Skeleton(skData);
      skeleton.setToSetupPose();
      const sd = new s38.AnimationStateData(skData);
      sd.defaultMix = 0.14;
      state = new s38.AnimationState(sd);
      state.setAnimation(0, idleAnim, true);
      currentAnim = idleAnim;
      runtime = "3.8";
      scale = transparent ? 0.62 : 0.56;
      updateStatus(`Arknights Spine 3.8 · ${charId} (${idleAnim} / ${reactAnim})`);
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
        const anims: string[] = skData.animations.map((a: { name: string }) => a.name);
        idleAnim = anims.find((a) => /relax|idle/i.test(a)) ?? anims[0] ?? "Idle";
        reactAnim = anims.find((a) => /interact|attack|skill/i.test(a)) ?? idleAnim;
        skeleton = new s38.Skeleton(skData);
        skeleton.setToSetupPose();
        const sd = new s38.AnimationStateData(skData);
        sd.defaultMix = 0.12;
        state = new s38.AnimationState(sd);
        state.setAnimation(0, idleAnim, true);
        currentAnim = idleAnim;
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
        const anims = skData.animations.map((a) => a.name);
        idleAnim = anims.find((a) => /idle/i.test(a)) ?? anims[0] ?? "idle";
        reactAnim = anims.find((a) => /attack|shoot/i.test(a)) ?? idleAnim;
        skeleton = new Skeleton(skData);
        skeleton.setToSetupPose();
        const sd = new AnimationStateData(skData);
        sd.defaultMix = 0.12;
        state = new AnimationState(sd);
        state.setAnimation(0, idleAnim, true);
        currentAnim = idleAnim;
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
        if (!cancelled) updateStatus(`Spine Error: ${String(e)}`);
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

        const targetAnim = pulseRef.current > 0 ? reactAnim : idleAnim;
        if (pulseRef.current > 0) pulseRef.current -= 1;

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
          skeleton.scaleX = scale;
          skeleton.scaleY = scale;
          if (runtime === "4.2") {
            skeleton.updateWorldTransform(Physics.update);
          } else {
            skeleton.updateWorldTransform();
          }

          ctx.save();
          ctx.translate(canvas.width / 2, canvas.height - (transparent ? 36 : 26));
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
        className="h-[230px] w-full max-w-[340px] rounded-xl bg-gradient-to-b from-slate-900/70 to-slate-950/90"
      />
      <span className="mt-1.5 font-mono text-[11px] text-sky-300">{status}</span>
    </div>
  );
};
