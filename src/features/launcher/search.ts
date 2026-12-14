// Búsqueda del launcher (ADR-014): decenas de elementos, sin índice.

const fold = (s: string) =>
  s
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .toLowerCase();

/**
 * Elementos cuyo texto contiene todas las palabras de `query`, sin distinguir
 * mayúsculas ni acentos. Primero los que empiezan antes; a igualdad, el orden original.
 */
export function search<T>(items: T[], query: string, text: (x: T) => string): T[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return items;
  const scored: { x: T; score: number; i: number }[] = [];
  items.forEach((x, i) => {
    const hay = fold(text(x));
    let score = 0;
    for (const w of words) {
      const at = hay.indexOf(w);
      if (at < 0) return;
      score += at;
    }
    scored.push({ x, score, i });
  });
  return scored.sort((a, b) => a.score - b.score || a.i - b.i).map((s) => s.x);
}

const KEYS: Record<string, string> = { super: "⌘", shift: "⇧", alt: "⌥", control: "⌃" };

/** `shift+super+KeyK` → `⇧⌘K`. */
export function formatShortcut(s: string): string {
  return s
    .split("+")
    .map((p) => KEYS[p.toLowerCase()] ?? p.replace(/^(Key|Digit)/, ""))
    .join("");
}
