import React, { useState } from 'react';
import { Save } from 'lucide-react';
import { invokeCmd } from '../lib/tauriBridge.js';
import { LANGUAGES, useI18n } from '../lib/i18n.js';

export default function SettingsView({ settings, onSaved }) {
  const { lang, setLang, t } = useI18n();
  const [form, setForm] = useState(
    settings || {
      gamesDir: '',
      emulatorsDir: '',
      deleteArchiveAfterExtract: true,
    }
  );
  const [savedMsg, setSavedMsg] = useState('');

  const handleSave = async (e) => {
    e.preventDefault();
    await invokeCmd('save_settings', { settings: form });
    setSavedMsg(t('savedOk'));
    onSaved();
    setTimeout(() => setSavedMsg(''), 2500);
  };

  return (
    <div>
      <div className="header-row">
        <div>
          <h1 className="title">{t('settingsTitle')}</h1>
          <p className="subtitle">{t('settingsSub')}</p>
        </div>
      </div>

      <form className="card" style={{ padding: 22, maxWidth: 640, gap: 16 }} onSubmit={handleSave}>
        <div>
          <label className="subtitle" style={{ display: 'block', marginBottom: 6 }}>
            {t('languageLabel')}
          </label>
          <select
            className="select-pill"
            style={{ width: '100%' }}
            value={lang}
            onChange={(e) => setLang(e.target.value)}
          >
            {LANGUAGES.map((l) => (
              <option key={l.code} value={l.code}>
                {l.flag} {l.label}
              </option>
            ))}
          </select>
        </div>

        <div>
          <label className="subtitle" style={{ display: 'block', marginBottom: 6 }}>
            {t('gamesFolder')}
          </label>
          <input
            className="input"
            style={{ width: '100%' }}
            value={form.gamesDir}
            onChange={(e) => setForm({ ...form, gamesDir: e.target.value })}
          />
        </div>

        <div>
          <label className="subtitle" style={{ display: 'block', marginBottom: 6 }}>
            {t('emulatorsFolder')}
          </label>
          <input
            className="input"
            style={{ width: '100%' }}
            value={form.emulatorsDir}
            onChange={(e) => setForm({ ...form, emulatorsDir: e.target.value })}
          />
        </div>

        <label style={{ display: 'flex', alignItems: 'center', gap: 10, fontSize: 14 }}>
          <input
            type="checkbox"
            checked={form.deleteArchiveAfterExtract}
            onChange={(e) =>
              setForm({ ...form, deleteArchiveAfterExtract: e.target.checked })
            }
          />
          {t('deleteArchiveOpt')}
        </label>

        <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
          <button className="btn btn-primary" type="submit">
            <Save size={14} /> {t('saveSettings')}
          </button>
          {savedMsg && <span className="badge badge-ok">{savedMsg}</span>}
        </div>
      </form>
    </div>
  );
}
