import type { ReactNode } from "react";
import { t } from "../../i18n";
import type { Section } from "./nav";

const SECTIONS: Section[] = ["repos", "activity", "keys", "settings"];

interface Props {
  section: Section | null;
  onSection: (s: Section) => void;
  /** Lista de servidores y "En curso". */
  children: ReactNode;
}

export function Sidebar({ section, onSection, children }: Props) {
  const label: Record<Section, string> = {
    repos: t.repos,
    activity: t.activity,
    keys: t.keys,
    settings: t.settings,
  };
  return (
    <aside className="sidebar">
      {children}
      <nav className="sections" aria-label={t.sections}>
        {SECTIONS.map((s) => (
          <button key={s} type="button" aria-current={s === section ? "page" : undefined} onClick={() => onSection(s)}>
            {label[s]}
          </button>
        ))}
      </nav>
    </aside>
  );
}
