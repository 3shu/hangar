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
    <form
      className="shortcut-setting"
      onSubmit={(e) => {
        e.preventDefault();
        if (text.trim()) save();
      }}
    >
      <label>
        {t.shortcutLabel}: <kbd>{current?.shortcut ? formatShortcut(current.shortcut) : "—"}</kbd>
      </label>
      <input placeholder="Cmd+Shift+K" value={text} onChange={(e) => setText(e.target.value)} />
      <button type="submit">{t.shortcutSave}</button>
      {current && !current.registered && <span className="error">{t.shortcutNotRegistered}</span>}
      {notice && <span className="error">{notice}</span>}
    </form>
  );
}
