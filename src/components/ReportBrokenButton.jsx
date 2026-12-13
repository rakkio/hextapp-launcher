import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { AlertTriangle, CheckCircle2, Flag, Loader2, X } from 'lucide-react';

const API_BASE = 'https://api.hextapp.com';

const REASONS = [
  { value: 'dead_link', label: 'Enlace caído / Archivo no encontrado (404)' },
  { value: 'corrupt_file', label: 'Archivo corrupto o descarga incompleta' },
  { value: 'wrong_version', label: 'Versión incorrecta o plataforma equivocada' },
  { value: 'malware', label: 'Instalador sospechoso o defectuoso' },
  { value: 'other', label: 'Otro problema (descríbelo abajo)' },
];

export function ReportBrokenModal({ itemId, itemName, onClose, onReported }) {
  const [reason, setReason] = useState('dead_link');
  const [description, setDescription] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [result, setResult] = useState(null);
  const [error, setError] = useState('');

  useEffect(() => {
    const onKeyDown = (e) => {
      if (e.key === 'Escape' && !submitting) onClose();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [onClose, submitting]);

  const handleSubmit = async (e) => {
    e.preventDefault();
    setSubmitting(true);
    setError('');
    setResult(null);
    try {
      const res = await fetch(`${API_BASE}/api/download/${encodeURIComponent(itemId)}/report-broken`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ reason, description: description.trim() }),
      });
      const data = await res.json().catch(() => null);
      if (!res.ok || !data?.success) {
        throw new Error(data?.error || `Error al enviar reporte (HTTP ${res.status})`);
      }
      const payload = data.data || {
        action: 'flagged_for_review',
        message: 'Reporte enviado y puesto en cola de verificación.',
      };
      setResult(payload);
      setDescription('');
      onReported?.(payload);
    } catch (err) {
      setError(err?.message || 'No se pudo verificar y enviar el reporte.');
    } finally {
      setSubmitting(false);
    }
  };

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="launcher-report-broken-title"
      onClick={(e) => {
        if (e.target === e.currentTarget && !submitting) onClose();
      }}
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 9999,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: 16,
        background: 'rgba(6, 9, 16, 0.78)',
        backdropFilter: 'blur(6px)',
      }}
    >
      <div
        style={{
          width: '100%',
          maxWidth: 460,
          borderRadius: 18,
          background: 'var(--bg-card, #121723)',
          border: '1px solid rgba(255,255,255,0.12)',
          boxShadow: '0 24px 60px rgba(0,0,0,0.55)',
          padding: 20,
          color: 'var(--text-primary, #f1f5f9)',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 14 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <div
              style={{
                width: 36,
                height: 36,
                borderRadius: 10,
                background: 'rgba(239, 68, 68, 0.14)',
                border: '1px solid rgba(239, 68, 68, 0.3)',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                color: '#f87171',
              }}
            >
              <Flag size={16} />
            </div>
            <div>
              <h3 id="launcher-report-broken-title" style={{ margin: 0, fontSize: 15, fontWeight: 700 }}>
                Reportar enlace o juego roto
              </h3>
              {itemName && (
                <p style={{ margin: '2px 0 0', fontSize: 12, color: 'var(--text-muted, #94a3b8)' }}>
                  {itemName}
                </p>
              )}
            </div>
          </div>
          <button
            type="button"
            className="btn lib-icon-btn"
            onClick={onClose}
            disabled={submitting}
            title="Cerrar"
          >
            <X size={15} />
          </button>
        </div>

        {result ? (
          <div style={{ textAlign: 'center', padding: '14px 6px 4px' }}>
            <div
              style={{
                width: 52,
                height: 52,
                borderRadius: '50%',
                margin: '0 auto 12px',
                background: 'rgba(34, 197, 94, 0.15)',
                border: '1px solid rgba(34, 197, 94, 0.35)',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                color: '#4ade80',
              }}
            >
              <CheckCircle2 size={26} />
            </div>
            <div style={{ fontSize: 15, fontWeight: 700, marginBottom: 6 }}>
              ¡OK! Reporte enviado correctamente
            </div>
            <p style={{ margin: '0 0 16px', fontSize: 12.5, color: 'var(--text-muted, #94a3b8)', lineHeight: 1.5 }}>
              {result.message || 'El servidor verificará automáticamente el archivo y lo marcará para reparación si hace falta.'}
            </p>
            <button type="button" className="btn btn-primary" onClick={onClose} style={{ width: '100%' }}>
              Cerrar
            </button>
          </div>
        ) : (
          <form onSubmit={handleSubmit} style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div>
              <label style={{ display: 'block', fontSize: 12, fontWeight: 600, marginBottom: 6, color: 'var(--text-muted, #94a3b8)' }}>
                Motivo del problema
              </label>
              <select
                value={reason}
                onChange={(e) => setReason(e.target.value)}
                disabled={submitting}
                style={{
                  width: '100%',
                  padding: '9px 11px',
                  borderRadius: 10,
                  background: 'rgba(255,255,255,0.05)',
                  border: '1px solid rgba(255,255,255,0.12)',
                  color: 'inherit',
                  fontSize: 13,
                }}
              >
                {REASONS.map((r) => (
                  <option key={r.value} value={r.value} style={{ background: '#121723', color: '#f1f5f9' }}>
                    {r.label}
                  </option>
                ))}
              </select>
            </div>

            <div>
              <label style={{ display: 'block', fontSize: 12, fontWeight: 600, marginBottom: 6, color: 'var(--text-muted, #94a3b8)' }}>
                Detalles adicionales (opcional)
              </label>
              <textarea
                rows={3}
                maxLength={500}
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                disabled={submitting}
                placeholder="Ej: Da 404 en GoFile, falta la parte 3, es de Xbox 360 en vez de PC..."
                style={{
                  width: '100%',
                  padding: '9px 11px',
                  borderRadius: 10,
                  background: 'rgba(255,255,255,0.05)',
                  border: '1px solid rgba(255,255,255,0.12)',
                  color: 'inherit',
                  fontSize: 13,
                  resize: 'vertical',
                  fontFamily: 'inherit',
                }}
              />
            </div>

            {error && (
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 8,
                  padding: '8px 10px',
                  borderRadius: 10,
                  background: 'rgba(239, 68, 68, 0.14)',
                  border: '1px solid rgba(239, 68, 68, 0.35)',
                  color: '#fca5a5',
                  fontSize: 12.5,
                }}
              >
                <AlertTriangle size={14} style={{ flexShrink: 0 }} />
                <span>{error}</span>
              </div>
            )}

            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 4 }}>
              <button type="button" className="btn" onClick={onClose} disabled={submitting}>
                Cancelar
              </button>
              <button
                type="submit"
                className="btn btn-danger"
                disabled={submitting}
                style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
              >
                {submitting ? <Loader2 size={14} className="spin" /> : <Flag size={14} />}
                {submitting ? 'Verificando...' : 'Verificar y Reportar'}
              </button>
            </div>
          </form>
        )}
      </div>
    </div>,
    document.body
  );
}

export default function ReportBrokenButton({ itemId, itemName, compact = false, onReported }) {
  const [open, setOpen] = useState(false);
  if (!itemId) return null;

  return (
    <>
      {compact ? (
        <button
          type="button"
          className="btn lib-icon-btn"
          title="Reportar enlace o juego roto"
          onClick={() => setOpen(true)}
          style={{ color: '#fbbf24' }}
        >
          <Flag size={14} />
        </button>
      ) : (
        <button
          type="button"
          className="btn"
          onClick={() => setOpen(true)}
          style={{
            padding: '11px 16px',
            fontSize: 13,
            background: 'rgba(239, 68, 68, 0.14)',
            borderColor: 'rgba(239, 68, 68, 0.35)',
            color: '#fca5a5',
          }}
        >
          <Flag size={14} /> Reportar roto
        </button>
      )}
      {open && (
        <ReportBrokenModal
          itemId={itemId}
          itemName={itemName}
          onClose={() => setOpen(false)}
          onReported={onReported}
        />
      )}
    </>
  );
}
