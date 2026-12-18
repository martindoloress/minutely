import React from "react";
import ReactDOM from "react-dom/client";
import Dictations from "./Dictations";
import Notes from "./Notes";
import Pill from "./Pill";
import Scratchpad from "./Scratchpad";
import Settings, { Setup } from "./Settings";
import "./fonts.css";
import "./styles.css";

// Each window loads index.html#<label>; the hash picks the view.
const views: Record<string, () => React.JSX.Element> = {
  notes: Notes,
  settings: Settings,
  setup: Setup,
  scratchpad: Scratchpad,
  pill: Pill,
  dictations: Dictations,
};
const View = views[window.location.hash.slice(1)] ?? Notes;

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <View />
  </React.StrictMode>,
);
