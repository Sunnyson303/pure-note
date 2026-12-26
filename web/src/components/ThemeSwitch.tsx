// 三选一主题切换：跟随系统 / 浅色 / 深色。

import { useSyncExternalStore } from "react";
import { chooseTheme, getTheme, subscribeTheme, THEME_LABEL } from "../lib/theme";
import type { Theme } from "../lib/theme";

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
