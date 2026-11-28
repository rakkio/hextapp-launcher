import React, { useEffect, useState } from 'react';
import {
  ArrowLeft,
  Circle,
  Cpu,
  HardDrive,
  Monitor,
  Play,
  RefreshCw,
  Smartphone,
  Square,
  Volume2,
  VolumeX,
  Zap,
} from 'lucide-react';
import { invokeCmd } from '../lib/tauriBridge.js';
import { useI18n } from '../lib/i18n.js';

export default function AndroidPlayerView() {
  const { t } = useI18n();
  const [status, setStatus] = useState(null);
  const [selectedAvd, setSelectedAvd] = useState('Hextapp_Gaming');
  const [busy, setBusy] = useState(false);

  const refresh = async () => {
    try {
      const s = await invokeCmd('get_android_container_status');
      setStatus(s);
      if (s.avds?.length) {
        if (s.avds.includes('Hextapp_Gaming')) {
          setSelectedAvd('Hextapp_Gaming');
        } else if (!selectedAvd) {
          setSelectedAvd(s.avds[0]);
        }
      }
    } catch {
      // ignore outside Tauri
    }
  };

  useEffect(() => {
    refresh();
    const timer = setInterval(refresh, 4000);
    return () => clearInterval(timer);
  }, []);

  const handleStart = async () => {
    setBusy(true);
    try {
      await invokeCmd('start_android_container', { avdName: selectedAvd || null });
      setTimeout(refresh, 2000);
    } catch (err) {
      alert(err.message);
    } finally {
      setBusy(false);
    }
  };

  const handleStop = async () => {
    setBusy(true);
    try {
      await invokeCmd('stop_android_container');
      setTimeout(refresh, 1200);
    } catch (err) {
      alert(err.message);
    } finally {
      setBusy(false);
    }
  };

  const sendKey = (keycode) => {
    invokeCmd('send_android_key', { keycode }).catch(() => {});
  };

  const isRunning = (status?.runningDevices?.length || 0) > 0;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div className="header-row" style={{ marginBottom: 4 }}>
        <div>
          <h1 className="title">{t('androidTitle')}</h1>
          <p className="subtitle">{t('androidSub')}</p>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          {status?.avds?.length > 0 && (
            <select
              className="select-pill"
              value={selectedAvd}
              onChange={(e) => setSelectedAvd(e.target.value)}
            >
              {status.avds.map((a) => (
                <option key={a} value={a}>
                  Perfil: {a}
                </option>
              ))}
            </select>
          )}

          <button className="btn" onClick={refresh} title="Actualizar estado">
            <RefreshCw size={14} />
          </button>

          {isRunning ? (
            <button className="btn btn-danger" disabled={busy} onClick={handleStop}>
              <Square size={14} /> {t('stopAndroid')}
            </button>
          ) : (
            <button className="btn btn-primary" disabled={busy || !status?.sdkFound} onClick={handleStart}>
              <Play size={14} /> {busy ? t('starting') : t('startAndroid')}
            </button>
          )}
        </div>
      </div>

      <div className="grid">
        <div className="card" style={{ padding: 16 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <Zap size={18} color="#10b981" />
            <strong>Estado del Motor</strong>
          </div>
          <p className="subtitle">
            {isRunning
              ? `Activo (${status.runningDevices.join(', ')}) — Listo para 1-Click Play`
              : 'Apagado — Se encenderá automáticamente al pulsar Jugar en cualquier APK'}
          </p>
        </div>

        <div className="card" style={{ padding: 16 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <Monitor size={18} color="#a78bfa" />
            <strong>Perfil Gaming (1280×720)</strong>
          </div>
          <p className="subtitle">Horizontal 16:9, sin animaciones de arranque ni sensores innecesarios.</p>
        </div>

        <div className="card" style={{ padding: 16 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <Cpu size={18} color="#a78bfa" />
            <strong>GPU Hardware + 4 Cores</strong>
          </div>
          <p className="subtitle">4 GB RAM, aceleración directa `gpu=host` + Quick Boot Snapshot.</p>
        </div>

        <div className="card" style={{ padding: 16 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <HardDrive size={18} color="#a78bfa" />
            <strong>Pipeline Nexus APK</strong>
          </div>
          <p className="subtitle">Descompresión `.nx6r` + `zipalign` + `apksigner` automático antes de instalar.</p>
        </div>
      </div>

      {isRunning && (
        <div className="card" style={{ padding: 16, flexDirection: 'row', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
          <Smartphone size={18} color="#10b981" />
          <strong style={{ marginRight: 'auto' }}>Controles rápidos del OS activo:</strong>
          <button className="btn" onClick={() => sendKey(4)}>
            <ArrowLeft size={14} /> Atrás
          </button>
          <button className="btn" onClick={() => sendKey(3)}>
            <Circle size={13} /> Home
          </button>
          <button className="btn" onClick={() => sendKey(24)}>
            <Volume2 size={14} /> Vol +
          </button>
          <button className="btn" onClick={() => sendKey(25)}>
            <VolumeX size={14} /> Vol -
          </button>
        </div>
      )}
    </div>
  );
}
