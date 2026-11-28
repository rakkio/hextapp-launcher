import React, { useState } from 'react';
import { FolderCog, Play, Trash2 } from 'lucide-react';
import { invokeCmd } from '../lib/tauriBridge.js';
import { useI18n } from '../lib/i18n.js';

export default function LibraryView({ library, onLaunch, onRefresh }) {
  const { t } = useI18n();
  const [pickingFor, setPickingFor] = useState(null);
  const [candidates, setCandidates] = useState([]);

  const openExePicker = async (item) => {
    try {
      const list = await invokeCmd('scan_executables', { installPath: item.installPath });
      setCandidates(list);
      setPickingFor(item);
    } catch (err) {
      alert(err.message);
    }
  };

  const chooseExe = async (cand) => {
    await invokeCmd('set_item_executable', {
      itemId: pickingFor.id,
      executablePath: cand.path,
      isInstaller: cand.isInstaller,
    });
    setPickingFor(null);
    onRefresh();
  };

  const removeItem = async (item) => {
    await invokeCmd('remove_library_item', { itemId: item.id, deleteFiles: true });
    onRefresh();
  };

  return (
    <div>
      <div className="header-row">
        <div>
          <h1 className="title">{t('libraryTitle')}</h1>
          <p className="subtitle">{t('librarySub')}</p>
        </div>
      </div>

      {library.length === 0 ? (
        <div className="card" style={{ padding: 28, textAlign: 'center' }}>
          <p className="subtitle">{t('libraryEmpty')}</p>
        </div>
      ) : (
        <div className="grid">
          {library.map((item) => (
            <div className="card" key={item.id}>
              {item.coverUrl && <img className="card-cover" src={item.coverUrl} alt={item.title} />}
              <div className="card-body">
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  <span className="badge">
                    {item.itemType === 'retro'
                      ? `RETRO · ${item.consoleSlug}`
                      : item.itemType === 'android'
                      ? 'ANDROID'
                      : 'PC'}
                  </span>
                  {item.status === 'needs_exe_selection' && (
                    <span className="badge badge-warn">Verify .exe</span>
                  )}
                </div>
                <h3 className="card-title">{item.title}</h3>
                <p className="subtitle" style={{ fontSize: 12, wordBreak: 'break-all' }}>
                  {item.executablePath || t('noExeSelected')}
                </p>
                <div style={{ marginTop: 'auto', display: 'flex', gap: 8 }}>
                  <button
                    className="btn btn-success"
                    style={{ flex: 1 }}
                    onClick={() => onLaunch(item)}
                  >
                    <Play size={14} /> {item.isInstaller ? t('runSetup') : t('play')}
                  </button>
                  {item.itemType === 'pc' && (
                    <button
                      className="btn"
                      title="Change executable"
                      onClick={() => openExePicker(item)}
                    >
                      <FolderCog size={14} />
                    </button>
                  )}
                  <button
                    className="btn btn-danger"
                    title="Uninstall"
                    onClick={() => removeItem(item)}
                  >
                    <Trash2 size={14} />
                  </button>
                </div>
              </div>
            </div>
          ))}
        </div>
      )}

      {pickingFor && (
        <div className="modal-backdrop" onClick={() => setPickingFor(null)}>
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <h3 style={{ marginTop: 0 }}>Select Executable — {pickingFor.title}</h3>
            <p className="subtitle" style={{ marginBottom: 14 }}>
              Choose the main game binary or setup installer:
            </p>
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8, maxHeight: 300, overflowY: 'auto' }}>
              {candidates.length === 0 ? (
                <p className="subtitle">No .exe files found in {pickingFor.installPath}</p>
              ) : (
                candidates.map((c) => (
                  <button
                    key={c.path}
                    className="btn"
                    style={{ justifyContent: 'space-between' }}
                    onClick={() => chooseExe(c)}
                  >
                    <span>{c.name}</span>
                    <span className="badge">{c.isInstaller ? 'Installer' : 'Game'}</span>
                  </button>
                ))
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
