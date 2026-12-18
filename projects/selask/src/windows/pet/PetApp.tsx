/**
 * @brief Always-on-top transparent desktop pet window (`label: "pet"`).
 */

import { useRef, useState, type MouseEvent, type PointerEvent } from "react";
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
  const activePetId = useAppStore((s) => s.config?.activePetId ?? "octo");
  const pets = useAppStore((s) => s.pets);
  const petState = useAppStore((s) => s.petState);

  const [hovered, setHovered] = useState(false);
  const downPosRef = useRef<{ x: number; y: number } | null>(null);
  const draggingRef = useRef(false);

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
    void tauriIpc.drawerHide();
    try {
      const win = getCurrentWindow();
      await win.startDragging();
      const pos = await win.outerPosition();
      await tauriIpc.petSavePosition(pos.x, pos.y);
    } catch {
      // Ignore canceled native window drag.
    } finally {
      draggingRef.current = false;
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
      await tauriIpc.petShowContextMenu();
    }
  };

  const handleContextMenu = async (event: MouseEvent<HTMLButtonElement>): Promise<void> => {
    event.preventDefault();
    await tauriIpc.petShowContextMenu();
  };

  const stateTitle = `SelAsk · ${PET_STATE_LABELS[petState]}`;

  return (
    <div className="pet-root">
      <button
        type="button"
        className={`pet-hit pet-state-${petState}`}
        title={petState === "error" ? `${stateTitle}（点击清除提示）` : `${stateTitle}（点击打开菜单，拖拽贴边）`}
        aria-label={stateTitle}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onPointerDown={handlePointerDown}
        onPointerMove={(e) => void handlePointerMove(e)}
        onPointerUp={(e) => void handlePointerUp(e)}
        onPointerCancel={() => {
          downPosRef.current = null;
          draggingRef.current = false;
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
