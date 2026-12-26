// 自绘下拉：替掉全部原生 <select>，列表渲染到 body，键盘可操作。

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { ReactNode } from "react";
import { useDismiss } from "../lib/useDismiss";

export interface SelectOption {
  value: string;
  label: string;
  render?: ReactNode;
}

export interface SelectProps {
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  label: string;
  testId?: string;
  className?: string;
  compact?: boolean;
}

interface PopPos {
  left: number;
  top: number;
  minWidth: number;
  maxHeight: number;
  up: boolean;
}

export function Select({ value, options, onChange, label, testId, className, compact }: SelectProps) {
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const [pos, setPos] = useState<PopPos | null>(null);
  const btnRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const selectedIndex = Math.max(
    0,
    options.findIndex((option) => option.value === value),
  );

  const close = useCallback(() => setOpen(false), []);

  const updatePos = useCallback(() => {
    const btn = btnRef.current;
    if (!btn) return;
    const rect = btn.getBoundingClientRect();
    const below = window.innerHeight - rect.bottom - 8;
    const above = rect.top - 8;
    const up = below < 200 && above > below;
    const width = Math.max(rect.width, 160);
    setPos({
      left: Math.max(8, Math.min(rect.left, window.innerWidth - width - 8)),
      top: up ? rect.top - 4 : rect.bottom + 4,
      minWidth: rect.width,
      maxHeight: Math.min(320, Math.max(40, up ? above : below)),
      up,
    });
  }, []);

  useLayoutEffect(() => {
    if (!open) {
      setPos(null);
      return;
    }
    setActive(selectedIndex);
    updatePos();
    window.addEventListener("resize", updatePos);
    window.addEventListener("scroll", updatePos, true);
    return () => {
      window.removeEventListener("resize", updatePos);
      window.removeEventListener("scroll", updatePos, true);
    };
  }, [open, selectedIndex, updatePos]);

  useDismiss([btnRef, listRef], close, open);

  useEffect(() => {
    if (!open) return;
    const activeEl = listRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`);
    activeEl?.scrollIntoView({ block: "nearest" });
  }, [active, open]);

  const choose = (index: number) => {
    const option = options[index];
    if (!option) return;
    setOpen(false);
    if (option.value !== value) onChange(option.value);
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>) => {
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    const count = options.length;
    switch (event.key) {
      case "ArrowDown":
        event.preventDefault();
        if (!open) setOpen(true);
        else setActive((i) => (i + 1) % Math.max(1, count));
        break;
      case "ArrowUp":
        event.preventDefault();
        if (!open) setOpen(true);
        else setActive((i) => (i - 1 + Math.max(1, count)) % Math.max(1, count));
        break;
      case "Home":
        if (open) {
          event.preventDefault();
          setActive(0);
        }
        break;
      case "End":
        if (open) {
          event.preventDefault();
          setActive(Math.max(0, count - 1));
        }
        break;
      case "Enter":
      case " ":
        event.preventDefault();
        if (!open) setOpen(true);
        else choose(active);
        break;
      case "Escape":
        if (open) {
          event.preventDefault();
          event.stopPropagation();
          setOpen(false);
        }
        break;
      case "Tab":
        if (open) setOpen(false);
        break;
      default:
        break;
    }
  };

  const selected = options.find((option) => option.value === value);

  return (
    <div className={`select ${compact ? "compact" : ""} ${className ?? ""}`}>
      <button
        ref={btnRef}
        type="button"
        className="select-btn"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={label}
        data-testid={testId}
        data-value={value}
        onClick={() => setOpen((v) => !v)}
        onKeyDown={onKeyDown}
      >
        <span className="select-label">{selected?.render ?? selected?.label ?? value}</span>
        <span className={`select-arrow ${open ? "open" : ""}`} aria-hidden="true">
          ▾
        </span>
      </button>
      {open && pos
        ? createPortal(
            <div
              ref={listRef}
              className={`select-pop ${pos.up ? "up" : ""}`}
              role="listbox"
              aria-label={label}
              data-popup-child
              data-testid={testId ? `${testId}-list` : undefined}
              style={{
                position: "fixed",
                left: pos.left,
                top: pos.top,
                minWidth: pos.minWidth,
                maxHeight: pos.maxHeight,
                zIndex: 90,
                transform: pos.up ? "translateY(-100%)" : undefined,
              }}
              onMouseDown={(event) => event.preventDefault()}
            >
              {options.map((option, index) => (
                <div
                  key={option.value}
                  role="option"
                  aria-selected={option.value === value}
                  data-index={index}
                  data-value={option.value}
                  className={`select-option ${index === active ? "active" : ""} ${
                    option.value === value ? "selected" : ""
                  }`}
                  onMouseEnter={() => setActive(index)}
                  onClick={() => choose(index)}
                >
                  <span className="select-option-label">{option.render ?? option.label}</span>
                  {option.value === value ? <span className="select-check">✓</span> : null}
                </div>
              ))}
            </div>,
            document.body,
          )
        : null}
    </div>
  );
}
