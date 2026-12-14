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
  petId: "hero" | "spineboy";
  pulseCount: number;
  customFiles: FileList | null;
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
  petId,
  pulseCount,
  customFiles,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const pulseRef = useRef(0);
  const [status, setStatus] = useState("Loading Spine 4.2...");

  useEffect(() => {
    if (pulseCount > 0) pulseRef.current = 14;
  }, [pulseCount]);

  useEffect(() => {
    let cancelled = false;
    let rafId = 0;

    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    let skeleton: any = null;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    let state: any = null;
    let runtime: "4.2" | "3.8" = "4.2";
    let scale = petId === "hero" ? 0.42 : 0.24;
    let idleAnim = "idle";
    let reactAnim = petId === "hero" ? "attack" : "shoot";
    let currentAnim = "";

    const loadBuiltIn = async () => {
      const base = `/spine/${petId}`;
      const jsonFile = `${petId}-pro.json`;
      const atlasFile = `${petId}.atlas`;
      const [jRes, aRes, img] = await Promise.all([
        fetch(`${base}/${jsonFile}`),
        fetch(`${base}/${atlasFile}`),
        loadImage(`${base}/${petId}.png`),
      ]);
      const jsonObj = await jRes.json();
      const atlasText = await aRes.text();
      const atlas = new TextureAtlas(atlasText);
      for (const page of atlas.pages) page.setTexture(new CanvasTexture(img));
      const skData = new SkeletonJson(new AtlasAttachmentLoader(atlas)).readSkeletonData(
        jsonObj as string
      );
      skeleton = new Skeleton(skData);
      skeleton.setToSetupPose();
      const sd = new AnimationStateData(skData);
      sd.defaultMix = 0.12;
      state = new AnimationState(sd);
      state.setAnimation(0, idleAnim, true);
      currentAnim = idleAnim;
      runtime = "4.2";
      setStatus(`Spine 4.2 · ${petId.toUpperCase()}`);
    };

    const loadCustom = async (files: FileList) => {
      const list = Array.from(files);
      const skelOrJson = list.find((f) => /\.(skel(\.bytes)?|json)$/i.test(f.name));
      const atlasFile = list.find((f) => /\.atlas(\.txt)?$/i.test(f.name));
      const pngFile = list.find((f) => /\.png$/i.test(f.name));
      if (!skelOrJson || !atlasFile || !pngFile) return loadBuiltIn();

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
        idleAnim = anims.find((a) => /idle/i.test(a)) ?? anims[0] ?? "Idle";
        reactAnim = anims.find((a) => /attack|skill/i.test(a)) ?? idleAnim;
        skeleton = new s38.Skeleton(skData);
        skeleton.setToSetupPose();
        const sd = new s38.AnimationStateData(skData);
        sd.defaultMix = 0.12;
        state = new s38.AnimationState(sd);
        state.setAnimation(0, idleAnim, true);
        currentAnim = idleAnim;
        runtime = "3.8";
        scale = 0.42;
        setStatus(`Spine 3.8 Mod · ${skelOrJson.name}`);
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
        scale = 0.34;
        setStatus(`Spine 4.2 Mod · ${skelOrJson.name}`);
      }
    };

    const boot = async () => {
      try {
        if (customFiles && customFiles.length > 0) {
          await loadCustom(customFiles);
        } else {
          await loadBuiltIn();
        }
      } catch (e) {
        if (!cancelled) setStatus(`Spine Error: ${String(e)}`);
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
      const loop = (now: number) => {
        if (cancelled) return;
        const dt = Math.min(0.05, (now - last) / 1000);
        last = now;

        ctx.clearRect(0, 0, canvas.width, canvas.height);

        // Ground shadow
        ctx.fillStyle = "rgba(15, 23, 42, 0.55)";
        ctx.beginPath();
        ctx.ellipse(canvas.width * 0.5, canvas.height - 18, 46, 10, 0, 0, Math.PI * 2);
        ctx.fill();

        if (skeleton && state) {
          const desired = pulseRef.current > 0 ? reactAnim : idleAnim;
          if (pulseRef.current > 0) pulseRef.current--;
          if (currentAnim !== desired && skeleton.data.findAnimation(desired)) {
            state.setAnimation(0, desired, desired === idleAnim);
            currentAnim = desired;
          }
          state.update(dt);
          state.apply(skeleton);
          if (runtime === "3.8") skeleton.updateWorldTransform();
          else skeleton.updateWorldTransform(Physics.update);

          ctx.save();
          ctx.translate(canvas.width * 0.5, canvas.height - 20);
          ctx.scale(scale, -scale);
          if (runtime === "3.8" && renderer38) renderer38.draw(skeleton);
          else renderer42.draw(skeleton);
          ctx.restore();
        }

        rafId = requestAnimationFrame(loop);
      };
      rafId = requestAnimationFrame(loop);
    };

    void boot();
    return () => {
      cancelled = true;
      cancelAnimationFrame(rafId);
    };
  }, [petId, customFiles]);

  return (
    <div className="relative flex flex-col items-center justify-center overflow-hidden rounded-xl border border-slate-800 bg-gradient-to-b from-slate-900 to-slate-950 p-2">
      <span className="absolute top-2 left-2 rounded bg-slate-950/80 px-2 py-0.5 font-mono text-[10px] text-sky-300">
        {status}
      </span>
      <canvas ref={canvasRef} width={320} height={190} className="h-[175px] w-full max-w-[320px]" />
    </div>
  );
};
