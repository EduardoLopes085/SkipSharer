import { createRoot } from "react-dom/client";
import { App } from "./App";
import { applyTheme, readTheme } from "./appearance";
import "./themes.css";
import "./styles.css";

const root = document.getElementById("root");
if (root) {
  const initialTheme = readTheme();
  applyTheme(initialTheme);
  createRoot(root).render(<App initialTheme={initialTheme} />);
}
