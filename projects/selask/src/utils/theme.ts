/**
 * @brief Theme mode resolution and `data-theme` synchronization on `<html>`.
 */

import type { ThemeMode } from "@/types/contract";

const DARK_MEDIA_QUERY = "(prefers-color-scheme: dark)";

/** @brief Resolve a configured theme mode into concrete `"light"`, `"white"`, or `"dark"`. */
export function resolveTheme(mode: ThemeMode, prefersDark: boolean): "light" | "white" | "dark" {
  if (mode === "system") {
    return prefersDark ? "dark" : "light";
  }
  return mode;
}

/** @brief Apply `data-theme` attribute to the document root (safe no-op in non-DOM tests). */
export function applyTheme(mode: ThemeMode): void {
  if (typeof document === "undefined") {
    return;
  }
  const prefersDark =
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia(DARK_MEDIA_QUERY).matches;
  document.documentElement.setAttribute("data-theme", resolveTheme(mode, prefersDark));
}

/** @brief Subscribe to OS color-scheme changes so `"system"` theme updates live. */
export function subscribeSystemTheme(getMode: () => ThemeMode | undefined): () => void {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return () => {};
  }
  const media = window.matchMedia(DARK_MEDIA_QUERY);
  const handler = (): void => {
    const mode = getMode();
    if (mode === "system") {
      applyTheme(mode);
    }
  };
  media.addEventListener("change", handler);
  return () => media.removeEventListener("change", handler);
}
