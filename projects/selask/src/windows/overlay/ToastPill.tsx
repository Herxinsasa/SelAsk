/**
 * @brief Click-through archive/copy confirmation toast pill.
 */

interface ToastPillProps {
  message: string;
}

/** @brief Compact rounded dark pill displayed above the desktop pet. */
export function ToastPill({ message }: ToastPillProps) {
  return (
    <div className="pet-toast" role="status" aria-live="polite">
      {message}
    </div>
  );
}
