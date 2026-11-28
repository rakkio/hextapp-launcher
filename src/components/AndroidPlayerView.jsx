import React, { useEffect, useState } from 'react';
import {
  ArrowLeft,
  Circle,
  Cpu,
  Download,
  HardDrive,
  Monitor,
  Play,
  Plus,
  RefreshCw,
  Save,
  Smartphone,
  Square,
  Volume2,
  VolumeX,
  Zap,
} from 'lucide-react';
import { invokeCmd } from '../lib/tauriBridge.js';
import { useI18n } from '../lib/i18n.js';

const ANDROID_PRESETS = [
  {
    id: 'Hextapp_Android11_32_64',
    title: 'Android 11 (32 + 64 bits)',
    desc: 'Compatible con APKs antiguos de 32 bits (armeabi-v7a) y apps modernas.',
    apiLevel: 'android-30',
    tag: 'google_apis',
    abi: 'x86_64',
  },
  {
    id: 'Hextapp_Android13_PlayStore',
    title: 'Android 13 + Play Store',
    desc: 'Incluye Google Play Store y Play Games para guardar progreso.',
    apiLevel: 'android-33',
    tag: 'google_apis_playstore',
    abi: 'x86_64',
  },
  {
    id: 'Hextapp_Gaming',
    title: 'Android 16 Gaming (64 bits)',
    desc: 'Máximo rendimiento 64-bit con Vulkan y GPU Host directa.',
    apiLevel: 'android-36',
    tag: 'google_apis',
    abi: 'x86_64',
  },
];

export default function AndroidPlayerView() {
  const { t } = useI18n();
  const [status, setStatus] = useState(null);
  const [selectedAvd, setSelectedAvd] = useState('Hextapp_Gaming');
  const [avdCfg, setAvdCfg] = useState({
    avdName: 'Hextapp_Gaming',
    cores: 6,
    ramMb: 6144,
    heapMb: 576,
    width: 1280,
    height: 720,
    gpuMode: 'host',
  });
  const [busy, setBusy] = useState(false);
  const [creatingId, setCreatingId] = useState('');
  const [savedNotice, setSavedNotice] = useState('');

  const refresh = async () => {
    try {
      const s = await invokeCmd('get_android_container_status');
      setStatus(s);
      if (s.avds?.length) {
        setSelectedAvd((cur) => {
          if (cur && s.avds.includes(cur)) return cur;
          return s.avds.includes('Hextapp_Gaming') ? 'Hextapp_Gaming' : s.avds[0];
        });
      }
    } catch {
      // ignore outside Tauri
    }
  };

  useEffect(() => {
    refresh();
    const timer = setInterval(refresh, 5000);
    return () => clearInterval(timer);
  }, []);

  useEffect(() => {
    if (!selectedAvd) return;
    invokeCmd('get_android_avd_config', { avdName: selectedAvd })
      .then((cfg) => setAvdCfg(cfg))
      .catch(() => {});
  }, [selectedAvd]);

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

  const handleSaveCfg = async (e) => {
    e.preventDefault();
    try {
      await invokeCmd('save_android_avd_config', { config: { ...avdCfg, avdName: selectedAvd } });
      setSavedNotice('Configuración aplicada (reinicia el OS si está encendido).');
      setTimeout(() => setSavedNotice(''), 3500);
    } catch (err) {
      alert(err.message || String(err));
    }
  };

  const handleCreatePreset = async (preset) => {
    setCreatingId(preset.id);
    try {
      await invokeCmd('create_android_instance', {
        name: preset.id,
        apiLevel: preset.apiLevel,
        tag: preset.tag,
        abi: preset.abi,
        cores: avdCfg.cores || 4,
        ramMb: avdCfg.ramMb || 4096,
        width: avdCfg.width || 1280,
        height: avdCfg.height || 720,
      });
      setSelectedAvd(preset.id);
      await refresh();
    } catch (err) {
      alert(err.message || String(err));
    } finally {
      setCreatingId('');
    }
  };

  const sendKey = (keycode) => {
    invokeCmd('send_android_key', { keycode }).catch(() => {});
  };

  const isRunning = (status?.runningDevices?.length || 0) > 0;

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div className="header-row" style={{ marginBottom: 0 }}>
        <div>
          <h1 className="title">{t('androidTitle')}</h1>
          <p className="subtitle">{t('androidSub')}</p>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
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

      {/* Engine Status + Quick Controls */}
      <div className="grid">
        <div className="card" style={{ padding: 16 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
            <Zap size={18} color={isRunning ? '#10b981' : '#a78bfa'} />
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
            <HardDrive size={18} color="#a78bfa" />
            <strong>Compatibilidad APK</strong>
          </div>
          <p className="subtitle">
            {selectedAvd.includes('11')
              ? 'Android 11 (32 + 64 bits) — Compatible con juegos clásicos y modernos.'
              : 'Android 64-bit — Ideal para juegos modernos y emuladores (Azahar, etc.).'}
          </p>
        </div>
      </div>

      {/* BlueStacks-style Engine Config */}
      <form className="card" style={{ padding: 18, gap: 14 }} onSubmit={handleSaveCfg}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Cpu size={18} color="#a78bfa" />
            <strong style={{ fontSize: 15 }}>Ajustes del Motor ({selectedAvd})</strong>
          </div>
          {savedNotice && <span className="badge badge-ok">{savedNotice}</span>}
        </div>

        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(170px, 1fr))', gap: 12 }}>
          <div>
            <label className="subtitle" style={{ display: 'block', marginBottom: 6 }}>Núcleos CPU</label>
            <select
              className="select-pill"
              style={{ width: '100%' }}
              value={avdCfg.cores}
              onChange={(e) => setAvdCfg({ ...avdCfg, cores: Number(e.target.value) })}
            >
              <option value={2}>2 Cores (Bajo)</option>
              <option value={4}>4 Cores (Medio)</option>
              <option value={6}>6 Cores (Recomendado)</option>
              <option value={8}>8 Cores (Máximo)</option>
            </select>
          </div>

          <div>
            <label className="subtitle" style={{ display: 'block', marginBottom: 6 }}>Memoria RAM</label>
            <select
              className="select-pill"
              style={{ width: '100%' }}
              value={avdCfg.ramMb}
              onChange={(e) => setAvdCfg({ ...avdCfg, ramMb: Number(e.target.value) })}
            >
              <option value={2048}>2 GB (2048 MB)</option>
              <option value={4096}>4 GB (4096 MB)</option>
              <option value={6144}>6 GB (Recomendado)</option>
              <option value={8192}>8 GB (8192 MB)</option>
            </select>
          </div>

          <div>
            <label className="subtitle" style={{ display: 'block', marginBottom: 6 }}>Resolución</label>
            <select
              className="select-pill"
              style={{ width: '100%' }}
              value={`${avdCfg.width}x${avdCfg.height}`}
              onChange={(e) => {
                const [w, h] = e.target.value.split('x').map(Number);
                setAvdCfg({ ...avdCfg, width: w, height: h });
              }}
            >
              <option value="1280x720">1280 × 720 (HD)</option>
              <option value="1600x900">1600 × 900 (HD+)</option>
              <option value="1920x1080">1920 × 1080 (Full HD)</option>
            </select>
          </div>

          <div>
            <label className="subtitle" style={{ display: 'block', marginBottom: 6 }}>Renderizado GPU</label>
            <select
              className="select-pill"
              style={{ width: '100%' }}
              value={avdCfg.gpuMode}
              onChange={(e) => setAvdCfg({ ...avdCfg, gpuMode: e.target.value })}
            >
              <option value="host">Hardware Directo (GPU Host)</option>
              <option value="angle_indirect">ANGLE (DirectX 11)</option>
              <option value="swiftshader_indirect">Software (Compatibilidad)</option>
            </select>
          </div>
        </div>

        <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
          <button className="btn btn-primary" type="submit">
            <Save size={14} /> Guardar Ajustes del Motor
          </button>
        </div>
      </form>

      {/* Multi-Instance / Android Version Presets */}
      <div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 10 }}>
          <Monitor size={17} color="#a78bfa" />
          <strong style={{ fontSize: 15 }}>Versiones de Android disponibles (Multi-Instancia)</strong>
        </div>

        <div className="grid">
          {ANDROID_PRESETS.map((p) => {
            const exists = status?.avds?.includes(p.id);
            const isBusy = creatingId === p.id;
            return (
              <div className="card" key={p.id} style={{ padding: 16 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 6 }}>
                  <strong style={{ fontSize: 14 }}>{p.title}</strong>
                  <span className={`badge ${exists ? 'badge-ok' : ''}`}>
                    {exists ? 'Instalado' : p.apiLevel}
                  </span>
                </div>
                <p className="subtitle" style={{ fontSize: 12, marginBottom: 12 }}>{p.desc}</p>
                {exists ? (
                  <button
                    className="btn"
                    onClick={() => setSelectedAvd(p.id)}
                    style={{ marginTop: 'auto' }}
                  >
                    {selectedAvd === p.id ? '● Perfil Activo' : 'Usar este Perfil'}
                  </button>
                ) : (
                  <button
                    className="btn btn-primary"
                    disabled={Boolean(creatingId)}
                    onClick={() => handleCreatePreset(p)}
                    style={{ marginTop: 'auto' }}
                  >
                    {isBusy ? <Download size={14} /> : <Plus size={14} />}
                    {isBusy ? 'Descargando imagen...' : 'Instalar Perfil'}
                  </button>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {isRunning && (
        <div className="card" style={{ padding: 12, flexDirection: 'row', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 10 }}>
          <span className="subtitle" style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Smartphone size={15} /> Controles rápidos Android
          </span>
          <div style={{ display: 'flex', gap: 8 }}>
            <button className="btn" onClick={() => sendKey(4)} title="Atrás">
              <ArrowLeft size={14} /> Atrás
            </button>
            <button className="btn" onClick={() => sendKey(3)} title="Inicio">
              <Circle size={14} /> Home
            </button>
            <button className="btn" onClick={() => sendKey(24)} title="Subir volumen">
              <Volume2 size={14} />
            </button>
            <button className="btn" onClick={() => sendKey(25)} title="Bajar volumen">
              <VolumeX size={14} />
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
