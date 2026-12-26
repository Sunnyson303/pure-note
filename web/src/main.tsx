// 入口：先装关闭保护与命令桥，确定主题和侧边栏宽度，再渲染 <App/>。

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./styles.css";
import App from "./App";
import { installCloseGuard } from "./lib/closeGuard";
import { installCommandBridge } from "./lib/commands";
import { loadSidebarFromServer } from "./lib/store";
import { initTheme } from "./lib/theme";

const root = document.getElementById("root");
if (!root) throw new Error("缺少 #root 元素");

installCloseGuard();
installCommandBridge();

Promise.all([initTheme(), loadSidebarFromServer()]).finally(() => {
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
});
