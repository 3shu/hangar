import { useEffect, useState } from "react";
import { commands } from "../../bindings";
import { errorText, t } from "../../i18n";

/** Días que se guarda el historial de actividad (ADR-015). */
export function RetentionSetting() {
  const [days, setDays] = useState("");
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);

  const fail = (e: unknown) => setNotice({ text: t.error(errorText(e)), error: true });

  useEffect(() => {
    commands.activityRetention().then((d) => setDays(String(d)), fail);
  }, []);

  const save = async () => {
    try {
      setDays(String(await commands.activitySetRetention(Number(days))));
      setNotice({ text: t.saved, error: false });
    } catch (e) {
      fail(e);
    }
  };

  return (
    <section className="setting" aria-labelledby="retention-title">
      <h2 id="retention-title">{t.activityHistory}</h2>
      <form
        className="form inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <label className="w-otp">
          {t.activityRetention}
          <input
            type="number"
            min={1}
            max={3650}
            required
            value={days}
            onChange={(e) => {
              setDays(e.target.value);
              setNotice(null);
            }}
          />
        </label>
        <button type="submit" className="btn">
          {t.save}
        </button>
      </form>
      {notice && (
        <p role={notice.error ? "alert" : "status"} className={notice.error ? "error" : "hint"}>
          {notice.text}
        </p>
      )}
    </section>
  );
}
