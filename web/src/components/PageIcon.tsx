// 页面图标显示：Font Awesome 用本地 sprite，旧版 emoji 按文本显示。

import { useLayoutEffect, useRef } from "react";
import { DEFAULT_PAGE_ICON, parseIcon, spriteHref } from "../lib/icons";
import type { IconStyle } from "../lib/icons";

interface PageIconProps {
  icon: string | null | undefined;
  fallback?: string | null;
  gap?: boolean;
  tight?: boolean;
}

export function PageIcon({ icon, fallback, gap, tight }: PageIconProps) {
  const parsed = parseIcon(icon) ?? parseIcon(fallback);
  if (!parsed) return null;
  if (parsed.kind === "text") {
    return (
      <span className="pi pi-text" aria-hidden="true">
        {parsed.text}
        {gap ? " " : null}
      </span>
    );
  }
  return (
    <>
      {tight ? (
        <TightSvg style={parsed.style} name={parsed.name} />
      ) : (
        <svg
          className="pi fa-icon"
          data-icon={`${parsed.style}:${parsed.name}`}
          aria-hidden="true"
        >
          <use href={spriteHref(parsed.style, parsed.name)} />
        </svg>
      )}
      {gap ? " " : null}
    </>
  );
}

export function PageIconFallback({ icon }: { icon: string | null | undefined }) {
  return <PageIcon icon={icon} fallback={DEFAULT_PAGE_ICON} />;
}

function TightSvg({ style, name }: { style: IconStyle; name: string }) {
  const ref = useRef<SVGSVGElement>(null);
  const href = spriteHref(style, name);
  useLayoutEffect(() => {
    const svg = ref.current;
    if (!svg) return;
    let cancelled = false;
    let attempts = 0;
    let timer: number | undefined;
    const measure = () => {
      if (cancelled) return;
      const use = svg.querySelector("use");
      try {
        if (!use) throw new Error("missing use");
        svg.style.marginLeft = "";
        svg.style.marginRight = "";
        const box = use.getBBox();
        if (box.width === 0 && box.height === 0) throw new Error("not ready");
        const width = svg.getBoundingClientRect().width || svg.clientWidth || box.width;
        svg.style.marginLeft = `${-box.x}px`;
        svg.style.marginRight = `${-(width - box.x - box.width)}px`;
      } catch {
        attempts += 1;
        if (attempts <= 50) timer = window.setTimeout(measure, 100);
      }
    };
    measure();
    return () => {
      cancelled = true;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [href]);
  return (
    <svg
      ref={ref}
      className="pi fa-icon"
      data-icon={`${style}:${name}`}
      aria-hidden="true"
    >
      <use href={href} />
    </svg>
  );
}
