import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles.css";
import { applyLook, loadLook } from "./Theme";

// The chosen theme and colours before the first paint, so Lara never flashes the default ones.
applyLook(loadLook());

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
