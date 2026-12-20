/**
 * @brief Always-on-top transparent desktop pet window (`label: "pet"`).
 */

import { useEffect, useRef, useState, type MouseEvent, type PointerEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { PixelPet } from "@/components/PixelPet";
import { tauriIpc } from "@/services/ipc";
import { useAppStore } from "@/stores/appStore";
import { PET_STATE_LABELS } from "@/windows/pet/builtinPets";
import "@/windows/pet/pet.css";

const DRAG_THRESHOLD_PX = 4;
const PET_RENDER_SIZE = 54;

/** @brief Floating pixel pet with hover state swap, back-glow, 4px drag threshold, and native menu. */
export function PetApp() {
  const ready = useAppStore((s) => s.ready);
  const activePetId = useAppStore((s) => s.config?.activePetId ?? "octo");
  const pets = useAppStore((s) => s.pets);
  const petState = useAppStore((s) => s.petState);

  const [hovered, setHovered] = useState(false);
  const downPosRef = useRef<{ x: number; y: number } | null>(null);
  const draggingRef = useRef(false);

  useEffect(() => {
    const clearHover = (): void => {
      setHovered(false);
    };
    window.addEventListener("blur", clearHover);
    document.addEventListener("mouseleave", clearHover);
    return () => {
      window.removeEventListener("blur", clearHover);
      document.removeEventListener("mouseleave", clearHover);
    };
  }, []);

  const openContextMenu = async (): Promise<void> => {
    setHovered(false);
    try {
      await tauriIpc.petShowContextMenu();
    } finally {
      setHovered(false);
    }
  };

  const handlePointerDown = (event: PointerEvent<HTMLButtonElement>): void => {
    if (event.button !== 0) {
      return;
    }
    downPosRef.current = { x: event.clientX, y: event.clientY };
    draggingRef.current = false;
  };

  const handlePointerMove = async (event: PointerEvent<HTMLButtonElement>): Promise<void> => {
    const start = downPosRef.current;
    if (!start || draggingRef.current) {
      return;
    }
    if ((event.buttons & 1) === 0) {
      downPosRef.current = null;
      return;
    }
    const dist = Math.hypot(event.clientX - start.x, event.clientY - start.y);
    if (dist < DRAG_THRESHOLD_PX) {
      return;
    }
    draggingRef.current = true;
    downPosRef.current = null;
    setHovered(false);
    void tauriIpc.drawerHide();
    try {
      const win = getCurrentWindow();
      await win.startDragging();
    } catch {
      // Ignore canceled native window drag.
    } finally {
      try {
        const win = getCurrentWindow();
        const pos = await win.outerPosition();
        await tauriIpc.petSavePosition(pos.x, pos.y);
      } catch {
        // Ignore transient position sync failure.
      }
      draggingRef.current = false;
      setHovered(false);
    }
  };

  const handlePointerUp = async (event: PointerEvent<HTMLButtonElement>): Promise<void> => {
    if (event.button !== 0) {
      return;
    }
    const wasClick = downPosRef.current !== null && !draggingRef.current;
    downPosRef.current = null;
    if (!wasClick) {
      return;
    }
    if (petState === "error") {
      await tauriIpc.petClearError();
    } else {
      await openContextMenu();
    }
  };

  const handleContextMenu = async (event: MouseEvent<HTMLButtonElement>): Promise<void> => {
    event.preventDefault();
    await openContextMenu();
  };

  if (!ready) {
    return null;
  }

  const stateTitle = `SelAsk · ${PET_STATE_LABELS[petState]}`;

  return (
    <div className="pet-root">
      <button
        type="button"
        className={`pet-hit pet-state-${petState} ${hovered ? "is-hovered" : ""}`.trim()}
        title={petState === "error" ? `${stateTitle}（点击清除提示）` : `${stateTitle}（点击打开菜单，拖拽贴边）`}
        aria-label={stateTitle}
        onPointerEnter={() => setHovered(true)}
        onPointerLeave={() => setHovered(false)}
        onMouseLeave={() => setHovered(false)}
        onPointerDown={handlePointerDown}
        onPointerMove={(e) => void handlePointerMove(e)}
        onPointerUp={(e) => void handlePointerUp(e)}
        onPointerCancel={() => {
          downPosRef.current = null;
          draggingRef.current = false;
          setHovered(false);
        }}
        onContextMenu={(e) => void handleContextMenu(e)}
      >
        <PixelPet
          petId={activePetId}
          pets={pets}
          state={petState}
          hovered={hovered}
          size={PET_RENDER_SIZE}
        />
      </button>
    </div>
  );
}
