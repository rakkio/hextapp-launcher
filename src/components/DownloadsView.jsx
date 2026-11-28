import React from 'react';
import { CheckCircle2, Trash2, XCircle } from 'lucide-react';
import { invokeCmd } from '../lib/tauriBridge.js';
import { useI18n } from '../lib/i18n.js';

export default function DownloadsView({ tasks, onClearFinished }) {
  const { t } = useI18n();
  const list = Object.values(tasks).sort((a, b) => (b.updatedAt || 0) - (a.updatedAt || 0));

  const cancelTask = async (taskId) => {
    try {
      await invokeCmd('cancel_download', { taskId });
    } catch (err) {
      alert(err.message);
    }
  };

  return (
    <div>
      <div className="header-row">
        <div>
          <h1 className="title">{t('downloadsTitle')}</h1>
          <p className="subtitle">{t('downloadsSub')}</p>
        </div>
        {list.some((tk) => ['done', 'error', 'cancelled'].includes(tk.stage)) && (
          <button className="btn" onClick={onClearFinished}>
            <Trash2 size={14} /> {t('clearHistory')}
          </button>
        )}
      </div>

      {list.length === 0 ? (
        <div className="card" style={{ padding: 28, textAlign: 'center' }}>
          <p className="subtitle">{t('downloadsEmpty')}</p>
        </div>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          {list.map((t) => {
            const isActive = t.stage === 'downloading' || t.stage === 'extracting';
            return (
              <div className="card" key={t.taskId} style={{ padding: 16 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12 }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0 }}>
                    <span
                      className={`badge ${
                        t.stage === 'done' || t.stage === 'downloading' || t.stage === 'extracting'
                          ? 'badge-ok'
                          : 'badge-warn'
                      }`}
                    >
                      {t.stage.toUpperCase()}
                    </span>
                    <strong style={{ fontSize: 14, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                      {t.title || t.itemId}
                    </strong>
                  </div>

                  {isActive ? (
                    <button className="btn btn-danger" onClick={() => cancelTask(t.taskId)}>
                      <XCircle size={14} /> Cancelar
                    </button>
                  ) : t.stage === 'done' ? (
                    <span className="badge badge-ok">
                      <CheckCircle2 size={13} /> Completado
                    </span>
                  ) : null}
                </div>

                <p className="subtitle" style={{ marginTop: 8, marginBottom: 10 }}>
                  {t.message}
                </p>

                <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                  <div className="progress-track">
                    <div className="progress-fill" style={{ width: `${t.progress || 0}%` }} />
                  </div>
                  <span className="badge">{Math.round(t.progress || 0)}%</span>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
