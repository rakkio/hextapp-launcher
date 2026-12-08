import React from 'react';
import { CheckCircle2, Compass, Download, Pause, Play, RotateCcw, Trash2, X, XCircle } from 'lucide-react';
import { invokeCmd } from '../lib/tauriBridge.js';
import { useI18n } from '../lib/i18n.js';

const STAGE_LABELS = {
  downloading: 'DESCARGANDO',
  paused: 'PAUSADO',
  extracting: 'EXTRAYENDO',
  done: 'COMPLETADO',
  cancelled: 'CANCELADO',
  error: 'ERROR',
};

function formatBytesMb(bytes) {
  if (!bytes || bytes <= 0) return '0 MB';
  const mb = bytes / (1024 * 1024);
  if (mb >= 1024) return `${(mb / 1024).toFixed(2)} GB`;
  return `${mb.toFixed(1)} MB`;
}

export default function DownloadsView({ tasks, onClearFinished, onRetryTask, onDismissTask, onNavigate, onNotify }) {
  const { t } = useI18n();
  const list = Object.values(tasks).sort((a, b) => (b.updatedAt || 0) - (a.updatedAt || 0));

  const cancelTask = async (taskId) => {
    try {
      await invokeCmd('cancel_download', { taskId });
      onNotify?.('Cancelando descarga...', 'info');
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const pauseTask = async (taskId) => {
    try {
      await invokeCmd('pause_download', { taskId });
      onNotify?.('Descarga en pausa.', 'info');
    } catch (err) {
      onNotify?.(err?.message || String(err), 'error');
    }
  };

  const resumeTask = async (taskId) => {
    try {
      await invokeCmd('resume_download', { taskId });
      onNotify?.('Descarga reanudada.', 'success');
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
            const isPaused = tk.stage === 'paused';
            const isActive = tk.stage === 'downloading' || tk.stage === 'extracting' || isPaused;
            const isError = tk.stage === 'error';
            const isDone = tk.stage === 'done';
            const isIndeterminate =
              tk.stage === 'downloading' && (!tk.totalBytes || tk.totalBytes <= 0) && (tk.progress || 0) <= 0;
            const pct = Math.min(100, Math.max(0, Math.round(tk.progress || 0)));
            const badgeText = STAGE_LABELS[tk.stage] || String(tk.stage || '').toUpperCase();

            return (
              <div
                className={`dl-card ${isActive ? 'dl-card-active' : isError ? 'dl-card-error' : ''}`}
                key={tk.taskId}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12, flexWrap: 'wrap' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0, flex: 1 }}>
                    <span
                      className={`badge ${
                        isDone || tk.stage === 'downloading' || tk.stage === 'extracting'
                          ? 'badge-ok'
                          : 'badge-warn'
                      }`}
                    >
                      {badgeText}
                    </span>
                    <strong style={{ fontSize: 14, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                      {tk.title || tk.itemId}
                    </strong>
                    {tk.stage === 'downloading' && typeof tk.speedMbps === 'number' && tk.speedMbps > 0 && (
                      <span className="badge" style={{ fontSize: 11 }}>
                        {tk.speedMbps.toFixed(1)} MB/s
                      </span>
                    )}
                  </div>

                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    {tk.canPause && tk.stage === 'downloading' && (
                      <button
                        className="btn"
                        style={{ padding: '6px 11px' }}
                        onClick={() => pauseTask(tk.taskId)}
                      >
                        <Pause size={14} /> Pausar
                      </button>
                    )}
                    {tk.canPause && isPaused && (
                      <button
                        className="btn btn-primary"
                        style={{ padding: '6px 11px' }}
                        onClick={() => resumeTask(tk.taskId)}
                      >
                        <Play size={14} /> Reanudar
                      </button>
                    )}
                    {isActive ? (
                      <button
                        className="btn btn-danger"
                        style={{ padding: '6px 11px' }}
                        onClick={() => cancelTask(tk.taskId)}
                      >
                        <XCircle size={14} /> Cancelar
                      </button>
                    ) : (
                      <>
                        {isDone ? (
                          <span className="badge badge-ok">
                            <CheckCircle2 size={13} /> Completado
                          </span>
                        ) : (
                          onRetryTask && (
                            <button
                              className="btn btn-primary"
                              style={{ padding: '6px 11px' }}
                              onClick={() => onRetryTask(tk.itemId)}
                            >
                              <RotateCcw size={14} /> Reintentar
                            </button>
                          )
                        )}
                        {onDismissTask && (
                          <button
                            className="btn"
                            style={{ padding: '6px 9px' }}
                            title="Quitar de la lista"
                            aria-label="Quitar de la lista"
                            onClick={() => onDismissTask(tk.taskId)}
                          >
                            <X size={14} />
                          </button>
                        )}
                      </>
                    )}
                  </div>
                </div>

                <p className="subtitle" style={{ margin: 0, color: isError ? 'var(--danger)' : 'var(--muted)' }}>
                  {tk.message}
                </p>

                <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                  <div className="progress-track">
                    <div
                      className="progress-fill"
                      style={{
                        width: isIndeterminate ? '100%' : `${isDone ? 100 : pct}%`,
                        opacity: isIndeterminate ? 0.65 : 1,
                        background: isError
                          ? 'var(--danger)'
                          : isPaused
                          ? '#f59e0b'
                          : isDone
                          ? 'var(--success)'
                          : undefined,
                      }}
                    />
                  </div>
                  <span className="badge" style={{ minWidth: 64, justifyContent: 'center' }}>
                    {isIndeterminate ? formatBytesMb(tk.downloadedBytes) : `${isDone ? 100 : pct}%`}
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
