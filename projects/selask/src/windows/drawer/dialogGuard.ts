/**
 * @brief Guard native OS file/folder pickers opened from the drawer against blur auto-hide.
 */

import { tauriIpc } from "@/services/ipc";

/** @brief Notify Rust while a native dialog is active so `Focused(false)` does not hide `drawer`. */
export async function withDrawerDialogGuard<T>(fn: () => Promise<T>): Promise<T> {
  await tauriIpc.drawerSetDialogOpen(true);
  try {
    return await fn();
  } finally {
    await tauriIpc.drawerSetDialogOpen(false);
  }
}
