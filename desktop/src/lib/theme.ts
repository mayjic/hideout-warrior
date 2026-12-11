import { useCallback, useEffect, useState } from 'react';

export type ObsidianTheme = 'gold' | 'arcane';

export const THEME_STORAGE_KEY = 'hw_theme';

export function getInitialTheme(): ObsidianTheme {
  try {
    const param = new URLSearchParams(window.location.search).get('theme');
    if (param === 'gold' || param === 'arcane') return param;
    const saved = localStorage.getItem(THEME_STORAGE_KEY);
    if (saved === 'gold' || saved === 'arcane') return saved;
  } catch {
    // ignore storage/URL errors
  }
  return 'gold';
}

export function applyTheme(theme: ObsidianTheme): void {
  try {
    document.documentElement.dataset.theme = theme;
    if (document.body) {
      document.body.dataset.theme = theme;
    }
    localStorage.setItem(THEME_STORAGE_KEY, theme);
  } catch {
    // ignore storage errors
  }
}

export function useObsidianTheme(): [ObsidianTheme, (next: ObsidianTheme) => void] {
  const [theme, setThemeState] = useState<ObsidianTheme>(getInitialTheme);

  useEffect(() => {
    applyTheme(theme);
  }, [theme]);

  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === THEME_STORAGE_KEY && (e.newValue === 'gold' || e.newValue === 'arcane')) {
        setThemeState(e.newValue);
      }
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, []);

  const setTheme = useCallback((next: ObsidianTheme) => {
    setThemeState(next);
    applyTheme(next);
  }, []);

  return [theme, setTheme];
}
