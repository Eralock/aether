import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { HudOverlay } from "./components/HudOverlay";

// Coquille dédiée minimaliste : fond 100 % transparent, aucun module lourd de l'app principale.
document.documentElement.style.height = "100%";
document.documentElement.style.background = "transparent";
document.documentElement.style.overflow = "hidden";
document.body.style.height = "100%";
document.body.style.margin = "0";
document.body.style.padding = "2px";
document.body.style.boxSizing = "border-box";
document.body.style.background = "transparent";
document.body.style.overflow = "hidden";
document.body.style.pointerEvents = "none";

const rootEl = document.getElementById("root");
if (rootEl) {
  rootEl.style.height = "100%";
  rootEl.style.width = "100%";
  rootEl.style.background = "transparent";
  rootEl.style.pointerEvents = "none";
  createRoot(rootEl).render(
    <StrictMode>
      <HudOverlay />
    </StrictMode>,
  );
}
