import { useEffect, useState } from "react";
import { commands, type ShortcutSetting_Serialize } from "../../bindings";
import { errorText, t } from "../../i18n";
import { formatShortcut } from "./search";

/** Cambiar el atajo del launcher sin reiniciar (ADR-014). */
export function ShortcutSetting() {
  const [current, setCurrent] = useState<ShortcutSetting_Serialize | null>(null);
  const [text, setText] = useState("");
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    commands.settingsShortcut().then(setCurrent);
  }, []);

  const save = async () => {
    try {
      setCurrent(await commands.settingsSetShortcut(text));
      setText("");
      setNotice(null);
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  };

  return (
    <section className="setting" aria-labelledby="shortcut-title">
      <h2 id="shortcut-title">{t.shortcutLabel}</h2>
      <p>
        <kbd>{current?.shortcut ? formatShortcut(current.shortcut) : "—"}</kbd>
      </p>
      <form
        className="form inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (text.trim()) save();
        }}
      >
        <input
          className="short"
          aria-label={t.shortcutNew}
          placeholder="Cmd+Shift+K"
          value={text}
          spellCheck={false}
          onChange={(e) => setText(e.target.value)}
        />
        <button type="submit" className="btn" disabled={!text.trim()}>
          {t.shortcutSave}
        </button>
      </form>
      {current && !current.registered && (
        <p role="alert" className="error">
          {t.shortcutNotRegistered}
        </p>
      )}
      {notice && (
        <p role="alert" className="error">
          {notice}
        </p>
      )}
    </section>
  );
}
