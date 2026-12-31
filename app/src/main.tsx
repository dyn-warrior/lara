import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles.css";
import { isMac } from "./keys";
import { applyLook, loadLook } from "./Theme";

// The chosen theme and colours before the first paint, so Lara never flashes the default ones.
applyLook(loadLook());

// macOS corrects and capitalises what is typed in web fields; names, searches and keys must stay as typed.
if (isMac) document.addEventListener("focusin", ({ target: t }) => {
  if (!(t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement)) return;
  t.setAttribute("autocorrect", "off");
  t.setAttribute("autocapitalize", "off");
  if (t instanceof HTMLInputElement) t.spellcheck = false;
});

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
