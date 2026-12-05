import React from 'react';
import { CheckCircle2, Compass, Download, Trash2, XCircle } from 'lucide-react';
import { invokeCmd } from '../lib/tauriBridge.js';
import { useI18n } from '../lib/i18n.js';

export default function DownloadsView({ tasks, onClearFinished, onNavigate, onNotify }) {
  const { t } = useI18n();
  const list = Object.values(tasks).sort((a, b) => (b.updatedAt || 0) - (a.updatedAt || 0));

  const cancelTask = async (taskId) => {
    try {
      await invokeCmd('cancel_download', { taskId });
      onNotify?.('Descarga cancelada.', 'info');
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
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
        <div className="dl-empty">
          <div className="dl-empty-icon">
            <Download size={24} />
          </div>
          <strong style={{ fontSize: 15 }}>Sin descargas activas</strong>
          <p className="subtitle" style={{ maxWidth: 380, margin: 0 }}>{t('downloadsEmpty')}</p>
          {onNavigate && (
            <button className="btn btn-primary" style={{ marginTop: 8 }} onClick={() => onNavigate('explore')}>
              <Compass size={14} /> Explorar catálogo
            </button>
          )}
        </div>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          {list.map((tk) => {
            const isActive = tk.stage === 'downloading' || tk.stage === 'extracting';
            const isError = tk.stage === 'error';
            const isDone = tk.stage === 'done';
            return (
              <div
                className={`dl-card ${isActive ? 'dl-card-active' : isError ? 'dl-card-error' : ''}`}
                key={tk.taskId}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12 }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0 }}>
                    <span
                      className={`badge ${
                        isDone || isActive ? 'badge-ok' : 'badge-warn'
                      }`}
                    >
                      {tk.stage.toUpperCase()}
                    </span>
                    <strong style={{ fontSize: 14, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                      {tk.title || tk.itemId}
                    </strong>
                  </div>

                  {isActive ? (
                    <button className="btn btn-danger" style={{ padding: '6px 11px' }} onClick={() => cancelTask(tk.taskId)}>
                      <XCircle size={14} /> Cancelar
                    </button>
                  ) : isDone ? (
                    <span className="badge badge-ok">
                      <CheckCircle2 size={13} /> Completado
                    </span>
                  ) : null}
                </div>

                <p className="subtitle" style={{ margin: 0, color: isError ? 'var(--danger)' : 'var(--muted)' }}>
                  {tk.message}
                </p>

                <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                  <div className="progress-track">
                    <div
                      className="progress-fill"
                      style={{
                        width: `${tk.progress || 0}%`,
                        background: isError ? 'var(--danger)' : isDone ? 'var(--success)' : undefined,
                      }}
                    />
                  </div>
                  <span className="badge" style={{ minWidth: 44, justifyContent: 'center' }}>
                    {Math.round(tk.progress || 0)}%
                  </span>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
