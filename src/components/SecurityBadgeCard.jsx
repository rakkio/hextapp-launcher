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
      <div className="rounded-xl border border-white/10 bg-white/5 p-3 text-xs text-slate-400">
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
    <div className="rounded-xl border border-white/10 bg-slate-900/70 p-3.5 text-xs space-y-2.5">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 font-semibold">
          {isBlocked ? (
            <ShieldAlert className="w-4 h-4 text-red-400" />
          ) : (
            <ShieldCheck className={`w-4 h-4 ${isCrackFp ? 'text-amber-400' : 'text-emerald-400'}`} />
          )}
          <span className={isBlocked ? 'text-red-300' : isCrackFp ? 'text-amber-200' : 'text-emerald-300'}>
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
            className="inline-flex items-center gap-1 text-sky-400 hover:text-sky-300 underline"
          >
            VirusTotal <ExternalLink className="w-3 h-3" />
          </a>
        )}
      </div>

      {gqlSec?.verified && (
        <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-slate-300">
          {scannerLabel && (
            <span className="rounded bg-emerald-500/15 text-emerald-300 px-2 py-0.5 font-medium">
              {scannerLabel}
            </span>
          )}
          {scannedFile && (
            <span className="rounded bg-white/5 px-2 py-0.5 font-mono text-slate-300 truncate max-w-[200px]" title={scannedFile}>
              {scannedFile}
            </span>
          )}
          <span className="rounded bg-white/5 px-2 py-0.5">
            Malware real: <strong className="text-emerald-300">{gqlSec.realMalwareHits ?? 0}</strong>
          </span>
        </div>
      )}

      {badge?.summary && <p className="text-slate-300 leading-relaxed">{badge.summary}</p>}

      {badge?.checks && (
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-1.5 text-[11px]">
          <div className="rounded bg-white/5 px-2 py-1">
            <span className="text-slate-400">ClamAV: </span>
            <strong className="text-slate-100">{badge.checks.clamav}</strong>
          </div>
          <div className="rounded bg-white/5 px-2 py-1">
            <span className="text-slate-400">YARA: </span>
            <strong className="text-slate-100">{badge.checks.yara}</strong>
          </div>
          <div className="rounded bg-white/5 px-2 py-1">
            <span className="text-slate-400">VT Tier-1: </span>
            <strong className="text-slate-100">
              {badge.checks.virustotal?.real_malware_hits ?? 0}
              {badge.checks.virustotal?.total_engines ? `/${badge.checks.virustotal.total_engines}` : ''}
            </strong>
          </div>
          <div className="rounded bg-white/5 px-2 py-1">
            <span className="text-slate-400">Sandbox: </span>
            <strong className="text-slate-100">{badge.checks.dynamic_sandbox}</strong>
          </div>
        </div>
      )}

      {sha && (
        <div className="flex items-center justify-between gap-2 rounded bg-black/30 px-2.5 py-1.5 font-mono text-[11px] text-slate-300">
          <span className="truncate">SHA-256: {sha}</span>
          <button
            type="button"
            onClick={copyHash}
            className="shrink-0 inline-flex items-center gap-1 text-sky-400 hover:text-sky-300"
          >
            {copied ? <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400" /> : <Copy className="w-3.5 h-3.5" />}
            {copied ? 'Copiado' : 'Copiar'}
          </button>
        </div>
      )}

      {installDir && (
        <div className="flex flex-wrap items-center gap-2 pt-1">
          <button
            type="button"
            disabled={verifying}
            onClick={runIntegrityVerify}
            className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600/80 hover:bg-sky-500 px-2.5 py-1.5 font-medium text-white disabled:opacity-50"
          >
            <Wrench className="w-3.5 h-3.5" />
            {verifying ? 'Verificando SHA-256...' : 'Verificar / Reparar archivos'}
          </button>
          <button
            type="button"
            onClick={triggerSelfHeal}
            className="inline-flex items-center gap-1.5 rounded-lg bg-white/10 hover:bg-white/20 px-2.5 py-1.5 text-slate-200"
          >
            <RefreshCw className="w-3.5 h-3.5" />
            Reportar mirror caído (P2P Heal)
          </button>
        </div>
      )}

      {verifyRes && (
        <div
          className={`rounded-lg p-2 text-[11px] ${
            verifyRes.ok ? 'bg-emerald-500/15 text-emerald-200' : 'bg-amber-500/15 text-amber-200'
          }`}
        >
          {verifyRes.ok ? (
            <span>
              ✔ Todos los archivos verificados ({verifyRes.verifiedFiles}/{verifyRes.totalFiles}).
            </span>
          ) : (
            <div className="space-y-1">
              <div>
                ⚠ Faltantes: {verifyRes.missingFiles.length} · Corruptos: {verifyRes.corruptedFiles.length} (
                {(verifyRes.bytesToRepair / (1024 * 1024)).toFixed(1)} MB por reparar)
              </div>
              <div className="flex flex-wrap items-center gap-2 pt-1">
                <button
                  type="button"
                  disabled={repairing}
                  onClick={runRepairNow}
                  className="inline-flex items-center gap-1 rounded bg-emerald-600 hover:bg-emerald-500 px-2 py-1 text-white font-medium disabled:opacity-50"
                >
                  <Wrench className="w-3 h-3" />
                  {repairing ? 'Descargando y reparando...' : 'Reparar ahora (Chunks)'}
                </button>
                {verifyRes.p2pMagnet && (
                  <a href={verifyRes.p2pMagnet} className="underline text-sky-300">
                    Abrir fallback P2P (Magnet)
                  </a>
                )}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
