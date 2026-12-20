/**
 * @brief Click-through semantic toast pill displayed above the desktop pet (no close button).
 */

import { AlertCircle, AlertTriangle, CheckCircle2, Info } from "lucide-react";
import type { ToastKind } from "@/types/contract";

interface ToastPillProps {
  message: string;
  kind?: ToastKind;
}

/** @brief Compact semantic pill matching the 4-state soft color palette. */
export function ToastPill({ message, kind = "ok" }: ToastPillProps) {
  return (
    <div className={`pet-toast pet-toast-${kind}`} role="status" aria-live="polite">
      <span className="pet-toast-icon" aria-hidden="true">
        {kind === "ok" && <CheckCircle2 size={13.5} strokeWidth={2.1} />}
        {kind === "err" && <AlertCircle size={13.5} strokeWidth={2.1} />}
        {kind === "warn" && <AlertTriangle size={13.5} strokeWidth={2.1} />}
        {kind === "info" && <Info size={13.5} strokeWidth={2.1} />}
      </span>
      <span>{message}</span>
    </div>
  );
}
