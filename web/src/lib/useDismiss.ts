// 点外面关闭：在 document 捕获阶段监听 pointerdown，data-popup-child 内的子浮层算内部。

import { useEffect, useRef } from "react";
import type { RefObject } from "react";

export type DismissTarget = RefObject<HTMLElement | null> | HTMLElement | string;

function resolveTarget(target: DismissTarget): HTMLElement | null {
  if (typeof target === "string") return document.querySelector<HTMLElement>(target);
  if (target instanceof HTMLElement) return target;
  return target.current;
}

export function useDismiss(inside: DismissTarget[], onClose: () => void, enabled = true): void {
  const insideRef = useRef(inside);
  insideRef.current = inside;
  const closeRef = useRef(onClose);
  closeRef.current = onClose;

  useEffect(() => {
    if (!enabled) return;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Node)) return;
      for (const item of insideRef.current) {
        const element = resolveTarget(item);
        if (element && element.contains(target)) return;
      }
      if (target instanceof Element && target.closest("[data-popup-child]")) return;
      closeRef.current();
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    return () => document.removeEventListener("pointerdown", onPointerDown, true);
  }, [enabled]);
}
