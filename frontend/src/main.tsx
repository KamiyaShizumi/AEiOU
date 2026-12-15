// SPDX-License-Identifier: GPL-3.0-or-later

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { DevAppRoot } from "./DevAppRoot.tsx";
import { DesktopAppRoot } from "./DesktopAppRoot.tsx";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/shell.css";
import "./styles/ui.css";
import "./styles/pages.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {import.meta.env.MODE === "desktop" ? <DesktopAppRoot /> : <DevAppRoot />}
  </StrictMode>,
);
