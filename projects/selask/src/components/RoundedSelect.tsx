/**
 * @brief Custom rounded dropdown control matching SelAsk's soft UI tokens.
 */

import { useEffect, useId, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";

export interface SelectOption {
  value: string;
  label: string;
}

interface RoundedSelectProps {
  value: string;
  options: readonly SelectOption[];
  onChange: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  mono?: boolean;
  className?: string;
  ariaLabel?: string;
}

/** @brief Smooth rounded select popover replacing native OS `<select>` menus. */
export function RoundedSelect({
  value,
  options,
  onChange,
  placeholder = "请选择...",
  disabled = false,
  mono = false,
  className = "",
  ariaLabel,
}: RoundedSelectProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const listId = useId();

  const selected = options.find((opt) => opt.value === value);

  useEffect(() => {
    if (!open) {
      return;
    }
    const onMouseDown = (event: MouseEvent): void => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        event.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", onMouseDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  return (
    <div ref={rootRef} className={`sa-rselect ${className}`.trim()}>
      <button
        type="button"
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        aria-label={ariaLabel}
        className={`sa-rselect-trigger ${open ? "is-open" : ""} ${mono ? "mono-text" : ""}`.trim()}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span className={`sa-rselect-value ${selected ? "" : "is-placeholder"}`.trim()}>
          {selected ? selected.label : placeholder}
        </span>
        <ChevronDown
          size={14}
          strokeWidth={1.85}
          className={`sa-rselect-chevron ${open ? "is-open" : ""}`.trim()}
        />
      </button>

      {open && (
        <div id={listId} role="listbox" className="sa-rselect-menu sa-scroll">
          {options.length === 0 ? (
            <div className="sa-rselect-empty">暂无可选项</div>
          ) : (
            options.map((opt) => {
              const isSelected = opt.value === value;
              return (
                <button
                  key={opt.value}
                  type="button"
                  role="option"
                  aria-selected={isSelected}
                  className={`sa-rselect-option ${isSelected ? "is-selected" : ""} ${mono ? "mono-text" : ""}`.trim()}
                  onClick={() => {
                    onChange(opt.value);
                    setOpen(false);
                  }}
                >
                  <span className="sa-rselect-opt-label">{opt.label}</span>
                  {isSelected && <Check size={13} strokeWidth={2.1} />}
                </button>
              );
            })
          )}
        </div>
      )}
    </div>
  );
}
