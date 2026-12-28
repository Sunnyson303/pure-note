// 三选一主题切换：跟随系统 / 浅色 / 深色。

import { useSyncExternalStore } from "react";
import {
  ACCENTS,
  chooseAccent,
  chooseTheme,
  getAccent,
  getTheme,
  subscribeAccent,
  subscribeTheme,
  THEME_LABEL,
} from "../lib/theme";
import type { Accent, Theme } from "../lib/theme";

const OPTIONS: { theme: Theme; testId: string }[] = [
  { theme: "system", testId: "theme-system" },
  { theme: "light", testId: "theme-light" },
  { theme: "dark", testId: "theme-dark" },
];

export function ThemeSwitch({ onError }: { onError: (message: string) => void }) {
  const current = useSyncExternalStore(subscribeTheme, getTheme);
  const onClick = (theme: Theme) => {
    if (theme === current) return;
    chooseTheme(theme).catch((e: unknown) => {
      const message = e instanceof Error ? e.message : String(e);
      onError(`主题已切换，但没能保存到本机设置：${message}`);
    });
  };
  return (
    <div className="theme-switch" data-testid="theme-switch" role="radiogroup" aria-label="主题">
      {OPTIONS.map(({ theme, testId }) => (
        <button
          key={theme}
          type="button"
          role="radio"
          aria-checked={current === theme}
          className={current === theme ? "on" : ""}
          data-testid={testId}
          onClick={() => onClick(theme)}
        >
          {THEME_LABEL[theme]}
        </button>
      ))}
    </div>
  );
}

export function AccentSwitch({ onError }: { onError: (message: string) => void }) {
  const current = useSyncExternalStore(subscribeAccent, getAccent);
  const onClick = (accent: Accent) => {
    if (accent === current) return;
    chooseAccent(accent).catch((e: unknown) => {
      const message = e instanceof Error ? e.message : String(e);
      onError(`主题色已切换，但没能保存到本机设置：${message}`);
    });
  };
  return (
    <div className="accent-switch" data-testid="accent-switch" role="radiogroup" aria-label="主题色">
      {ACCENTS.map((accent) => (
        <button
          key={accent.id}
          type="button"
          role="radio"
          aria-checked={current === accent.id}
          className={`accent-dot ${current === accent.id ? "on" : ""}`}
          data-testid={`accent-${accent.id}`}
          data-accent={accent.id}
          aria-label={accent.label}
          title={accent.label}
          style={{ background: accent.color }}
          onClick={() => onClick(accent.id)}
        />
      ))}
    </div>
  );
}
