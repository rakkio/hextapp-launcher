import React, { useEffect, useState } from 'react';
import { CheckCircle2, Copy, ExternalLink, RefreshCw, ShieldAlert, ShieldCheck, Wrench } from 'lucide-react';
import { invokeCmd } from '../lib/tauriBridge.js';

const DEFAULT_API_BASE = 'https://api.hextapp.com';

export default function SecurityBadgeCard({ item, apiBase = DEFAULT_API_BASE, onNotify }) {
  const [secData, setSecData] = useState(null);
  const [loading, setLoading] = useState(false);
  const [verifying, setVerifying] = useState(false);
  const [repairing, setRepairing] = useState(false);
  const [verifyRes, setVerifyRes] = useState(null);
  const [copied, setCopied] = useState(false);

  const slug = item?.slug || item?.id || '';
  const installDir = item?.installDir || item?.installPath || '';
  const gqlSec = item?.securityVerification || null;

  useEffect(() => {
    if (!slug) return;
    let active = true;
    setLoading(true);
    invokeCmd('fetch_remote_security_badge', { apiBase, slug })
      .then((res) => {
        if (active && res?.success) setSecData(res);
      })
      .catch(() => {})
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [slug, apiBase]);

  const badge = secData?.security_badge;
  const integrity = secData?.integrity;
  const sha = gqlSec?.sha256 || badge?.sha256 || integrity?.archive_sha256 || '';
  const vtUrl = gqlSec?.virustotalUrl || badge?.vt_permalink || '';
  const scannerLabel = gqlSec?.scanner || (badge ? 'clamav+yara+vt' : '');
  const scannedFile = gqlSec?.scannedFile || '';

  const copyHash = () => {
    if (!sha) return;
    navigator.clipboard?.writeText(sha);
    setCopied(true);
    setTimeout(() => setCopied(false), 1800);
  };

  const runIntegrityVerify = async () => {
    if (!installDir || !slug) return;
    setVerifying(true);
    setVerifyRes(null);
    try {
      const mResp = await invokeCmd('fetch_remote_manifest', { apiBase, slug });
      const manifest = mResp?.manifest;
      if (!manifest) {
        onNotify?.('No hay manifest de integridad disponible aún para este título.');
        return;
      }
      const report = await invokeCmd('verify_install_manifest', {
        installDir,
        manifest,
      });
      setVerifyRes(report);
      if (report.ok) {
        onNotify?.(`Integridad verificada: ${report.verifiedFiles}/${report.totalFiles} archivos intactos.`);
      } else {
        onNotify?.(
          `Detectados ${report.missingFiles.length} faltantes y ${report.corruptedFiles.length} corruptos.`
        );
      }
    } catch (err) {
      onNotify?.(`Error verificando integridad: ${err}`);
    } finally {
      setVerifying(false);
    }
  };

  const runRepairNow = async () => {
    if (!installDir || !slug) return;
    setRepairing(true);
    try {
      const report = await invokeCmd('repair_install_from_manifest', {
        apiBase,
        slug,
        installDir,
      });
      setVerifyRes(report);
      if (report?.ok) {
        onNotify?.(`Reparación completada: ${report.verifiedFiles}/${report.totalFiles} archivos verificados.`);
      } else {
        onNotify?.(
          `Reparación parcial: quedan ${report?.missingFiles?.length || 0} faltantes y ${report?.corruptedFiles?.length || 0} corruptos.`
        );
      }
    } catch (err) {
      onNotify?.(`Error reparando archivos: ${err}`);
    } finally {
      setRepairing(false);
    }
  };

  const triggerSelfHeal = async () => {
    if (!slug) return;
    try {
      await invokeCmd('report_dead_http_mirror', { apiBase, slug });
      onNotify?.('Mirror reportado: se activó la regeneración automática P2P → GoFile.');
    } catch (err) {
      onNotify?.(`No se pudo reportar mirror: ${err}`);
    }
  };

  if (loading && !badge && !gqlSec) {
    return (
      <div className="detail-panel sec-card sec-card-loading">
        Cargando reporte de seguridad (ClamAV · YARA · VirusTotal · Sandbox)...
      </div>
    );
  }

  if (!badge && !gqlSec && !installDir) return null;

  const isBlocked = badge?.status === 'BLOCKED' || gqlSec?.verdict === 'BLOCKED';
  const isCrackFp =
    badge?.status === 'VERIFIED_CRACK_FP' ||
    (gqlSec?.verified && Number(gqlSec?.malicious || 0) > 0 && Number(gqlSec?.realMalwareHits || 0) === 0);

  return (
    <section className="detail-panel sec-card">
      <div className="sec-header">
        <div className={`sec-title ${isBlocked ? 'is-blocked' : isCrackFp ? 'is-warn' : 'is-ok'}`}>
          {isBlocked ? (
            <ShieldAlert size={16} />
          ) : (
            <ShieldCheck size={16} />
          )}
          <span>
            {isBlocked
              ? 'Bloqueado por Seguridad'
              : isCrackFp
                ? 'Verificado Seguro (Alerta genérica Crack/PUA)'
                : gqlSec?.verified || badge
                  ? 'Verificado (VT + ClamAV/YARA)'
                  : 'Integridad y Protección Local'}
          </span>
        </div>
        {vtUrl && (
          <a
            href={vtUrl}
            target="_blank"
            rel="noreferrer"
            className="sec-vt-link"
          >
            VirusTotal <ExternalLink size={12} />
          </a>
        )}
      </div>

      {gqlSec?.verified && (
        <div className="sec-chips">
          {scannerLabel && (
            <span className="badge badge-ok">{scannerLabel}</span>
          )}
          {scannedFile && (
            <span className="mini-chip sec-mono" title={scannedFile}>
              {scannedFile}
            </span>
          )}
          <span className="mini-chip">
            Malware real: <strong>{gqlSec.realMalwareHits ?? 0}</strong>
          </span>
        </div>
      )}

      {badge?.summary && <p className="sec-summary">{badge.summary}</p>}

      {badge?.checks && (
        <div className="sec-checks-grid">
          <div className="sec-check-box">
            <span>ClamAV</span>
            <strong>{badge.checks.clamav}</strong>
          </div>
          <div className="sec-check-box">
            <span>YARA</span>
            <strong>{badge.checks.yara}</strong>
          </div>
          <div className="sec-check-box">
            <span>VT Tier-1</span>
            <strong>
              {badge.checks.virustotal?.real_malware_hits ?? 0}
              {badge.checks.virustotal?.total_engines ? `/${badge.checks.virustotal.total_engines}` : ''}
            </strong>
          </div>
          <div className="sec-check-box">
            <span>Sandbox</span>
            <strong>{badge.checks.dynamic_sandbox}</strong>
          </div>
        </div>
      )}

      {sha && (
        <div className="sec-hash-row">
          <span className="sec-hash-text" title={`SHA-256: ${sha}`}>SHA-256: {sha}</span>
          <button
            type="button"
            onClick={copyHash}
            className="sec-copy-btn"
          >
            {copied ? <CheckCircle2 size={13} /> : <Copy size={13} />}
            {copied ? 'Copiado' : 'Copiar'}
          </button>
        </div>
      )}

      {installDir && (
        <div className="sec-actions">
          <button
            type="button"
            disabled={verifying}
            onClick={runIntegrityVerify}
            className="btn btn-primary"
            style={{ padding: '7px 12px', fontSize: 12 }}
          >
            <Wrench size={13} />
            {verifying ? 'Verificando SHA-256...' : 'Verificar / Reparar archivos'}
          </button>
          <button
            type="button"
            onClick={triggerSelfHeal}
            className="btn btn-ghost"
            style={{ padding: '7px 12px', fontSize: 12 }}
          >
            <RefreshCw size={13} />
            Reportar mirror caído
          </button>
        </div>
      )}

      {verifyRes && (
        <div className={`sec-verify-result ${verifyRes.ok ? 'is-ok' : 'is-warn'}`}>
          {verifyRes.ok ? (
            <span>
              ✔ Todos los archivos verificados ({verifyRes.verifiedFiles}/{verifyRes.totalFiles}).
            </span>
          ) : (
            <div className="sec-verify-repair">
              <div>
                ⚠ Faltantes: {verifyRes.missingFiles.length} · Corruptos: {verifyRes.corruptedFiles.length} (
                {(verifyRes.bytesToRepair / (1024 * 1024)).toFixed(1)} MB por reparar)
              </div>
              <div className="sec-actions">
                <button
                  type="button"
                  disabled={repairing}
                  onClick={runRepairNow}
                  className="btn btn-success"
                  style={{ padding: '6px 11px', fontSize: 11.5 }}
                >
                  <Wrench size={12} />
                  {repairing ? 'Descargando y reparando...' : 'Reparar ahora (Chunks)'}
                </button>
                {verifyRes.p2pMagnet && (
                  <a href={verifyRes.p2pMagnet} className="sec-vt-link">
                    Abrir fallback P2P (Magnet)
                  </a>
                )}
              </div>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
