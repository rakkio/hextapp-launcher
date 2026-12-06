import React, { useEffect, useState } from 'react';
import { Download, FolderOpen, Globe, HardDrive, RefreshCw, Save, Sparkles } from 'lucide-react';
import { invokeCmd, openFileDialog } from '../lib/tauriBridge.js';
import { LANGUAGES, useI18n } from '../lib/i18n.js';

export default function SettingsView({ settings, onSaved, onNotify }) {
  const { lang, setLang, t } = useI18n();
  const [form, setForm] = useState(
    settings || {
      gamesDir: '',
      emulatorsDir: '',
      deleteArchiveAfterExtract: true,
    }
  );
  const [saving, setSaving] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateResult, setUpdateResult] = useState(null);

  const checkUpdates = async () => {
    setCheckingUpdate(true);
    try {
      const info = await invokeCmd('check_app_update');
      setUpdateResult(info);
      if (info?.updateAvailable) {
        onNotify?.(`Nueva versión disponible: v${info.latestVersion}`, 'success');
      } else {
        onNotify?.('Ya tienes la última versión del launcher.', 'info');
      }
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    } finally {
      setCheckingUpdate(false);
    }
  };

  useEffect(() => {
    if (settings) setForm(settings);
  }, [settings]);

  const pickDirectory = async (field) => {
    try {
      const selected = await openFileDialog({ directory: true, multiple: false });
      if (selected && typeof selected === 'string') {
        setForm((prev) => ({ ...prev, [field]: selected }));
      }
    } catch {
      // ignore outside Tauri
    }
  };

  const handleSave = async (e) => {
    e.preventDefault();
    setSaving(true);
    try {
      await invokeCmd('save_settings', { settings: form });
      onSaved();
      onNotify?.(t('savedOk'), 'success', 3000);
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div>
      <div className="header-row">
        <div>
          <h1 className="title">{t('settingsTitle')}</h1>
          <p className="subtitle">{t('settingsSub')}</p>
        </div>
      </div>

      <form className="settings-layout" onSubmit={handleSave}>
        <section className="settings-section">
          <h2 className="settings-section-title">
            <Globe size={15} color="#a78bfa" /> Idioma e interfaz
          </h2>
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
        </section>

        <section className="settings-section">
          <h2 className="settings-section-title">
            <HardDrive size={15} color="#a78bfa" /> Rutas y almacenamiento
          </h2>

          <div>
            <label className="subtitle" style={{ display: 'block', marginBottom: 6 }}>
              {t('gamesFolder')}
            </label>
            <div style={{ display: 'flex', gap: 8 }}>
              <input
                className="input"
                style={{ flex: 1 }}
                value={form.gamesDir}
                onChange={(e) => setForm({ ...form, gamesDir: e.target.value })}
              />
              <button
                type="button"
                className="btn"
                title="Elegir carpeta"
                onClick={() => pickDirectory('gamesDir')}
              >
                <FolderOpen size={14} /> Elegir
              </button>
            </div>
          </div>

          <div>
            <label className="subtitle" style={{ display: 'block', marginBottom: 6 }}>
              {t('emulatorsFolder')}
            </label>
            <div style={{ display: 'flex', gap: 8 }}>
              <input
                className="input"
                style={{ flex: 1 }}
                value={form.emulatorsDir}
                onChange={(e) => setForm({ ...form, emulatorsDir: e.target.value })}
              />
              <button
                type="button"
                className="btn"
                title="Elegir carpeta"
                onClick={() => pickDirectory('emulatorsDir')}
              >
                <FolderOpen size={14} /> Elegir
              </button>
            </div>
          </div>

          <div
            className="toggle-row"
            role="switch"
            aria-checked={form.deleteArchiveAfterExtract}
            tabIndex={0}
            onClick={() =>
              setForm((prev) => ({
                ...prev,
                deleteArchiveAfterExtract: !prev.deleteArchiveAfterExtract,
              }))
            }
            onKeyDown={(e) => {
              if (e.key === ' ' || e.key === 'Enter') {
                e.preventDefault();
                setForm((prev) => ({
                  ...prev,
                  deleteArchiveAfterExtract: !prev.deleteArchiveAfterExtract,
                }));
              }
            }}
          >
            <div>
              <div style={{ fontSize: 13.5, fontWeight: 700 }}>{t('deleteArchiveOpt')}</div>
              <div className="subtitle" style={{ fontSize: 12 }}>
                Libera espacio en disco automáticamente tras descomprimir paquetes .nx6r.
              </div>
            </div>
            <div className={`toggle-switch ${form.deleteArchiveAfterExtract ? 'on' : ''}`}>
              <div className="toggle-knob" />
            </div>
          </div>
        </section>

        <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
          <button className="btn btn-primary" type="submit" disabled={saving}>
            <Save size={14} /> {saving ? 'Guardando...' : t('saveSettings')}
          </button>
        </div>

        <section className="settings-section" style={{ marginTop: 4 }}>
          <h2 className="settings-section-title">
            <Sparkles size={15} color="#a78bfa" /> Releases y actualizaciones
          </h2>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12, flexWrap: 'wrap' }}>
            <div>
              <div style={{ fontSize: 13.5, fontWeight: 700 }}>Hextapp Launcher v0.1.2</div>
              <div className="subtitle" style={{ fontSize: 12 }}>
                {updateResult?.updateAvailable
                  ? `Nueva release disponible: v${updateResult.latestVersion}`
                  : 'Comprueba nuevas versiones y mejoras del launcher.'}
              </div>
            </div>
            <div style={{ display: 'flex', gap: 8 }}>
              <button type="button" className="btn" disabled={checkingUpdate} onClick={checkUpdates}>
                <RefreshCw size={14} /> {checkingUpdate ? 'Comprobando...' : 'Buscar actualizaciones'}
              </button>
              {updateResult?.updateAvailable && updateResult.downloadUrl && (
                <button
                  type="button"
                  className="btn btn-success"
                  onClick={() => invokeCmd('install_app_update', { downloadUrl: updateResult.downloadUrl })}
                >
                  <Download size={14} /> Instalar v{updateResult.latestVersion}
                </button>
              )}
            </div>
          </div>
        </section>
      </form>
    </div>
  );
}
