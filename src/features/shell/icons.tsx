const PATHS = {
  import: "M8 2.5v7M5 7l3 3 3-3M3 13h10",
  plus: "M8 3v10M3 8h10",
  terminal: "M3 4.5L6.5 8 3 11.5M8.5 12H13",
  warning: "M8 2.5L14.5 13.5h-13zM8 6.5v3.2M8 11.6v.1",
  close: "M4.5 4.5l7 7M11.5 4.5l-7 7",
  down: "M4 6l4 4 4-4",
  up: "M4 10l4-4 4 4",
  more: "M3.5 8h.01M8 8h.01M12.5 8h.01",
};

/** Iconos en línea: la CSP no permite cargarlos de fuera. Decorativos: el texto va en el botón. */
export function Icon({ name }: { name: keyof typeof PATHS }) {
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth={name === "more" ? 2.5 : 1.5}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={PATHS[name]} />
    </svg>
  );
}

export type Tone = "on" | "busy" | "error" | "off";

/** Estado: punto, anillo o triángulo, siempre junto a un texto. Nunca una insignia. */
export function Status({ tone }: { tone: Tone }) {
  if (tone === "error") return <Icon name="warning" />;
  return <span className={`status ${tone}`} aria-hidden="true" />;
}

export function IconButton({ name, label, onClick }: { name: keyof typeof PATHS; label: string; onClick: () => void }) {
  return (
    <button type="button" className="icon-btn" aria-label={label} title={label} onClick={onClick}>
      <Icon name={name} />
    </button>
  );
}
