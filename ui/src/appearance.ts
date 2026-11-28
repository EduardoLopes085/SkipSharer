export const themes = [
  { id: "system", label: "Sistema" },
  { id: "light", label: "Claro" },
  { id: "dark", label: "Escuro" },
  { id: "ocean", label: "Oceano" },
  { id: "forest", label: "Floresta" },
  { id: "plum", label: "Ameixa" },
] as const;

export type Theme = (typeof themes)[number]["id"];

const storageKey = "skipsharer.theme";

export function readTheme(): Theme {
  try {
    const saved = localStorage.getItem(storageKey);
    return themes.find(({ id }) => id === saved)?.id ?? "system";
  } catch {
    return "system";
  }
}

export function applyTheme(theme: Theme) {
  document.documentElement.dataset.theme = theme;
}

export function rememberTheme(theme: Theme) {
  applyTheme(theme);
  try {
    localStorage.setItem(storageKey, theme);
  } catch {
    // Keep the theme active in the current window if storage is unavailable.
  }
}
