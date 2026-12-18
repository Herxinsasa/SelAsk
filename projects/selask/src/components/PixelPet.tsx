/**
 * @brief Renders either a built-in 16x16 pixel-art pet SVG or a custom pet pack via `<img>`.
 */

import { useEffect, useMemo, useState } from "react";
import type { PetState, PetSummary } from "@/types/contract";
import { getBuiltinPet, isBuiltinPetId, PET_PALETTE } from "@/windows/pet/builtinPets";

const DEFAULT_FPS = 5;
const GRID_SIZE = 16;

interface PixelPetProps {
  petId: string;
  pets?: PetSummary[];
  state: PetState;
  hovered?: boolean;
  size: number;
  className?: string;
}

interface PixelCell {
  key: string;
  x: number;
  y: number;
  fill: string;
}

function buildCells(grid: readonly string[]): PixelCell[] {
  const cells: PixelCell[] = [];
  for (let y = 0; y < grid.length; y += 1) {
    const row = grid[y] ?? "";
    for (let x = 0; x < row.length; x += 1) {
      const ch = row[x] ?? ".";
      const fill = PET_PALETTE[ch];
      if (fill) {
        cells.push({ key: `${x}-${y}`, x, y, fill });
      }
    }
  }
  return cells;
}

/** @brief Pixel-crisp pet sprite renderer (external SVGs strictly rendered through `<img>`). */
export function PixelPet({
  petId,
  pets = [],
  state,
  hovered = false,
  size,
  className = "",
}: PixelPetProps) {
  const customPet = useMemo(
    () => (!isBuiltinPetId(petId) ? pets.find((item) => item.id === petId && !item.builtin) : undefined),
    [petId, pets],
  );
  const customFrames = useMemo(() => {
    if (!customPet) {
      return [] as string[];
    }
    if (hovered && state === "idle" && customPet.frames.hover && customPet.frames.hover.length > 0) {
      return customPet.frames.hover;
    }
    const stateFrames = customPet.frames[state];
    if (stateFrames && stateFrames.length > 0) {
      return stateFrames;
    }
    return customPet.frames.idle ?? [];
  }, [customPet, state, hovered]);

  const [frameIndex, setFrameIndex] = useState(0);
  const [imgFailed, setImgFailed] = useState(false);

  useEffect(() => {
    setFrameIndex(0);
    setImgFailed(false);
  }, [petId, state, hovered, customFrames.length]);

  useEffect(() => {
    if (customFrames.length <= 1) {
      return;
    }
    const fps = Math.max(1, Math.min(30, customPet?.fps ?? DEFAULT_FPS));
    const timer = window.setInterval(() => {
      setFrameIndex((prev) => (prev + 1) % customFrames.length);
    }, Math.round(1000 / fps));
    return () => window.clearInterval(timer);
  }, [customFrames.length, customPet?.fps]);

  const builtinCells = useMemo(() => {
    const def = getBuiltinPet(petId);
    const grid = hovered && state === "idle" ? def.hover : (def.states[state] ?? def.states.idle);
    return buildCells(grid);
  }, [petId, state, hovered]);

  const activeSrc = customFrames[frameIndex];
  if (customPet && activeSrc && !imgFailed) {
    return (
      <img
        src={activeSrc}
        alt={customPet.name}
        width={size}
        height={size}
        draggable={false}
        onError={() => setImgFailed(true)}
        className={`pixel-art ${className}`.trim()}
        style={{ width: size, height: size, objectFit: "contain", display: "block" }}
      />
    );
  }

  return (
    <svg
      className={`pixel-art ${className}`.trim()}
      width={size}
      height={size}
      viewBox={`0 0 ${GRID_SIZE} ${GRID_SIZE}`}
      xmlns="http://www.w3.org/2000/svg"
      aria-hidden="true"
      style={{ display: "block", flexShrink: 0 }}
    >
      {builtinCells.map((cell) => (
        <rect key={cell.key} x={cell.x} y={cell.y} width="1" height="1" fill={cell.fill} />
      ))}
    </svg>
  );
}
