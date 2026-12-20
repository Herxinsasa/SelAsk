/**
 * @brief Single reusable floating overlay window hosting ActionBar, Bubble, and ToastPill.
 */

import { useEffect, useRef } from "react";
import { tauriIpc } from "@/services/ipc";
import { useOverlayStore } from "@/stores/overlayStore";
import type { OverlayMode } from "@/types/contract";
import { ActionBar } from "@/windows/overlay/ActionBar";
import { Bubble } from "@/windows/overlay/Bubble";
import { PetMenu } from "@/windows/overlay/PetMenu";
import { ToastPill } from "@/windows/overlay/ToastPill";
import "@/windows/overlay/overlay.css";

/** @brief Measures rendered overlay content and synchronizes mode/size/position to Rust before show. */
export function OverlayApp() {
  const view = useOverlayStore((s) => s.view);
  const interactive = useOverlayStore((s) => s.interactive);
  const toastMessage = useOverlayStore((s) => s.toastMessage);
  const toastKind = useOverlayStore((s) => s.toastKind);
  const toastSeq = useOverlayStore((s) => s.toastSeq);
  const petMenuSeq = useOverlayStore((s) => s.petMenuSeq);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const lastSyncRef = useRef<string>("");

  useEffect(() => {
    if (view === "hidden") {
      lastSyncRef.current = "";
      return;
    }
    const mode: OverlayMode =
      view === "action_bar"
        ? "action_bar"
        : view === "toast"
          ? "toast"
          : view === "pet_menu"
            ? "pet_menu"
            : interactive
              ? "bubble_interactive"
              : "bubble_passive";

    let rafId = 0;
    const syncSize = (): void => {
      const el = stageRef.current;
      if (!el) {
        return;
      }
      const rect = el.getBoundingClientRect();
      const logicalWidth = Math.ceil(rect.width);
      const logicalHeight = Math.ceil(rect.height);
      if (logicalWidth <= 0 || logicalHeight <= 0) {
        return;
      }
      const sig =
        mode === "toast"
          ? `toast:${toastSeq}:${logicalWidth}x${logicalHeight}`
          : mode === "pet_menu"
            ? `pet_menu:${petMenuSeq}:${logicalWidth}x${logicalHeight}`
            : `${mode}:${logicalWidth}x${logicalHeight}`;
      if (sig === lastSyncRef.current) {
        return;
      }
      lastSyncRef.current = sig;
      void tauriIpc.overlaySetMode({ mode, logicalWidth, logicalHeight });
    };

    const scheduleSync = (): void => {
      window.cancelAnimationFrame(rafId);
      rafId = window.requestAnimationFrame(syncSize);
    };

    scheduleSync();
    const el = stageRef.current;
    const observer = el ? new ResizeObserver(scheduleSync) : null;
    if (el && observer) {
      observer.observe(el);
    }
    return () => {
      window.cancelAnimationFrame(rafId);
      observer?.disconnect();
    };
  }, [view, interactive, toastSeq, petMenuSeq]);

  if (view === "hidden") {
    return null;
  }

  const stageModifier =
    view === "toast"
      ? "overlay-stage-toast"
      : view === "pet_menu"
        ? "overlay-stage-menu"
        : "";

  return (
    <div ref={stageRef} className={`overlay-stage ${stageModifier}`.trim()}>
      {view === "action_bar" && <ActionBar />}
      {view === "bubble" && <Bubble />}
      {view === "toast" && <ToastPill message={toastMessage} kind={toastKind} />}
      {view === "pet_menu" && <PetMenu key={petMenuSeq} />}
    </div>
  );
}
