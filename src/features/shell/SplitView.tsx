import type { ReactNode } from "react";

interface Props {
  title: string;
  actions: ReactNode;
  list: ReactNode;
  children: ReactNode;
}

/** Sección con lista a la izquierda y detalle a la derecha; cada columna hace su scroll. */
export function SplitView({ title, actions, list, children }: Props) {
  return (
    <section className="section" aria-label={title}>
      <header className="section-head">
        <h1>{title}</h1>
        {actions}
      </header>
      <div className="split">
        <div className="split-list">{list}</div>
        <div className="split-detail">{children}</div>
      </div>
    </section>
  );
}

interface Item {
  id: number;
  name: string;
  path: string;
  note?: string;
}

/** Lista seleccionable de una sección. */
export function PickList({
  items,
  selected,
  empty,
  onSelect,
}: {
  items: Item[];
  selected: number | null;
  empty: string;
  onSelect: (id: number) => void;
}) {
  return (
    <ul className="pick-list">
      {items.length === 0 && <li className="hint">{empty}</li>}
      {items.map((x) => (
        <li key={x.id}>
          <button
            type="button"
            aria-current={x.id === selected || undefined}
            title={x.path}
            onClick={() => onSelect(x.id)}
          >
            <span className="ellipsis">{x.name}</span>
            {x.note && <span className="hint">{x.note}</span>}
          </button>
        </li>
      ))}
    </ul>
  );
}
