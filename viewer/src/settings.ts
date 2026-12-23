// What the person chose, for the next time the page is open. A browser may refuse to keep it; then it is not kept.
type Name = 'language' | 'theme';

export function setting(name: Name): string | null {
  try {
    return localStorage.getItem(`taktsim.${name}`);
  } catch {
    return null;
  }
}

export function keep(name: Name, value: string): void {
  try {
    localStorage.setItem(`taktsim.${name}`, value);
  } catch {
    // Not kept.
  }
}

/** The language to start in: the one that was chosen, else that of the browser. Anything unknown counts as not chosen. */
export function firstLanguage(browser: string): 'de' | 'en' {
  const chosen = setting('language');
  if (chosen === 'de' || chosen === 'en') return chosen;
  return /^de\b/i.test(browser) ? 'de' : 'en';
}
